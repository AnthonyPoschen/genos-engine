//! Read signed regional tiles and sample climate normals in absolute map meters.
mod fields;
mod profiles;

pub use fields::{ClimateCell, ClimateFields};
pub use profiles::ClimateProfile;

use genos_math::{f32_from_f64, floor_i32};
use profiles::Table;
use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::Mutex,
};

const TILE_BYTES: u32 = 20 * 20 * 64;
const MAX_TILES: u32 = 65_536;
const CACHE_SIZE: usize = 9;

#[derive(Debug)]
pub struct ClimateSample {
    pub sources: [([i32; 2], f32); 4],
    pub fields: ClimateFields,
}

#[derive(Debug)]
pub struct ClimatePack {
    origin: [i32; 2],
    tiles: [u32; 2],
    terrain_digest: [u8; 32],
    source_digest: [u8; 32],
    pack_digest: [u8; 32],
    table: Table,
    index: Vec<Tile>,
    cache: Mutex<Cache>,
}

#[derive(Debug)]
struct Cache {
    file: File,
    tiles: VecDeque<(usize, Vec<ClimateCell>)>,
}

#[derive(Debug)]
struct Tile {
    coords: [i32; 2],
    offset: u64,
    checksum: u32,
    summary: ClimateFields,
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0_u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

fn word(bytes: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]])
}
fn coords(bytes: &[u8]) -> [i32; 2] {
    [0, 4].map(|i| i32::from_le_bytes(word(bytes, i).to_le_bytes()))
}

impl Tile {
    fn read(
        &self,
        file: &mut File,
        table: &Table,
        digest: Option<&mut genos_load::Sha256>,
    ) -> Result<Vec<ClimateCell>, String> {
        let mut bytes = vec![0; 25_600];
        file.seek(SeekFrom::Start(self.offset))
            .map_err(|e| e.to_string())?;
        file.read_exact(&mut bytes).map_err(|e| e.to_string())?;
        if crc32(&bytes) != self.checksum {
            return Err(format!("climate tile {:?} checksum mismatch", self.coords));
        }
        if let Some(hash) = digest {
            hash.update(&bytes);
        }
        bytes
            .as_chunks::<64>()
            .0
            .iter()
            .enumerate()
            .map(|(i, b)| {
                ClimateCell::decode(b, &table.ids)
                    .map_err(|e| format!("climate tile {:?} cell {i}: {e}", self.coords))
            })
            .collect()
    }
}

impl ClimatePack {
    /// Validate the pack and retain regional means before serving queries.
    ///
    /// # Errors
    /// Reports missing files, incompatible grids, malformed metadata and damaged tiles.
    pub fn open(path: &Path) -> Result<Self, String> {
        File::open(path)
            .map_err(|e| e.to_string())
            .and_then(Self::read)
            .map_err(|e| format!("climate {}: {e}", path.display()))
    }

    fn read(mut file: File) -> Result<Self, String> {
        let mut header = [0; 112];
        file.read_exact(&mut header).map_err(|e| e.to_string())?;
        if &header[..8] != b"GCLIMATE" || word(&header, 8) != 1 {
            return Err("unsupported climate pack version".into());
        }
        if word(&header, 12) != 1 {
            return Err("incompatible climate profile revision".into());
        }
        let origin = coords(&header[16..]);
        let tiles = [word(&header, 24), word(&header, 28)];
        let count = tiles[0]
            .checked_mul(tiles[1])
            .filter(|n| (1..=MAX_TILES).contains(n))
            .ok_or("invalid climate tile count")?;
        for (start, n) in origin.into_iter().zip(tiles) {
            start.checked_mul(20).ok_or("invalid climate origin")?;
            start
                .checked_add_unsigned(n)
                .and_then(|v| v.checked_mul(20))
                .ok_or("invalid climate extent")?;
        }
        let json_len = word(&header, 44);
        if [32, 36, 40].map(|i| word(&header, i)) != [256, 20, 64] || json_len > 1_048_576 {
            return Err("invalid climate grid or profile size".into());
        }
        let data = 112 + json_len + count * 24;
        let length = u64::from(data) + u64::from(count) * u64::from(TILE_BYTES) + 4;
        if file.metadata().map_err(|e| e.to_string())?.len() != length {
            return Err("climate pack length mismatch".into());
        }
        let mut meta = vec![0; usize::try_from(data).map_err(|e| e.to_string())?];
        meta[..112].copy_from_slice(&header);
        file.read_exact(&mut meta[112..])
            .map_err(|e| e.to_string())?;
        let mut trailer = [0; 4];
        file.seek(SeekFrom::End(-4)).map_err(|e| e.to_string())?;
        file.read_exact(&mut trailer).map_err(|e| e.to_string())?;
        if crc32(&meta) != u32::from_le_bytes(trailer) {
            return Err("climate metadata checksum mismatch".into());
        }
        let (json, entries) =
            meta[112..].split_at(usize::try_from(json_len).map_err(|e| e.to_string())?);
        let table = Table::parse(json)?;
        let mut index = Vec::new();
        for (i, row) in (0..count).zip(entries.as_chunks::<24>().0) {
            let expected = [
                origin[0].wrapping_add_unsigned(i % tiles[0]),
                origin[1].wrapping_add_unsigned(i / tiles[0]),
            ];
            let offset = u64::from(data) + u64::from(i) * u64::from(TILE_BYTES);
            if coords(row) != expected
                || row[8..16] != offset.to_le_bytes()
                || word(row, 16) != TILE_BYTES
            {
                return Err(format!("invalid climate tile index at {expected:?}"));
            }
            index.push(Tile {
                coords: expected,
                offset,
                checksum: word(row, 20),
                summary: ClimateFields::default(),
            });
        }
        let mut hash = genos_load::Sha256::new();
        hash.update(&meta);
        for tile in &mut index {
            for cell in tile.read(&mut file, &table, Some(&mut hash))? {
                tile.summary.accumulate(&cell.fields, 1.0 / 400.0);
            }
        }
        hash.update(&trailer);
        Ok(Self {
            pack_digest: hash.finish(),
            origin,
            tiles,
            terrain_digest: std::array::from_fn(|i| header[48 + i]),
            source_digest: std::array::from_fn(|i| header[80 + i]),
            table,
            index,
            cache: Mutex::new(Cache {
                file,
                tiles: VecDeque::new(),
            }),
        })
    }

    #[must_use]
    pub fn profiles(&self) -> &[ClimateProfile] {
        &self.table.profiles
    }
    #[must_use]
    pub fn overrides(&self) -> &[genos_json::Value] {
        &self.table.overrides
    }
    #[must_use]
    pub fn tiles(&self) -> [u32; 2] {
        self.tiles
    }
    #[must_use]
    pub fn origin(&self) -> [i32; 2] {
        self.origin
    }
    #[must_use]
    pub fn terrain_digest(&self) -> [u8; 32] {
        self.terrain_digest
    }
    #[must_use]
    pub fn source_digest(&self) -> [u8; 32] {
        self.source_digest
    }

    /// SHA-256 of the complete file as validated at open, including baked cells.
    #[must_use]
    pub fn pack_digest(&self) -> [u8; 32] {
        self.pack_digest
    }

    /// # Errors
    /// Rejects a regional terrain file with different bounds or content.
    pub fn verify_terrain(&self, path: &Path) -> Result<(), String> {
        let terrain = crate::Terrain::open(path)?;
        if terrain.origin() != self.origin || terrain.cells() != self.tiles {
            return Err("climate terrain bounds mismatch".into());
        }
        let mut file = terrain.file.into_inner().map_err(|e| e.to_string())?;
        file.rewind().map_err(|e| e.to_string())?;
        let mut hash = genos_load::Sha256::new();
        let mut buf = vec![0; 262_144];
        loop {
            let n = file.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        if hash.finish() != self.terrain_digest {
            return Err(format!(
                "climate terrain digest mismatch for {}",
                path.display()
            ));
        }
        Ok(())
    }

    fn tile_index(&self, [x, z]: [i32; 2]) -> Option<usize> {
        let dx = x.abs_diff(self.origin[0]);
        let dz = z.abs_diff(self.origin[1]);
        if x < self.origin[0] || z < self.origin[1] || dx >= self.tiles[0] || dz >= self.tiles[1] {
            return None;
        }
        usize::try_from(dz * self.tiles[0] + dx).ok()
    }

    #[must_use]
    pub fn summary(&self, regional: [i32; 2]) -> Option<&ClimateFields> {
        self.tile_index(regional).map(|i| &self.index[i].summary)
    }

    /// # Errors
    /// Reports out-of-bounds detail cells or a failed tile read.
    pub fn cell(&self, detail: [i32; 2]) -> Result<ClimateCell, String> {
        let key = self
            .tile_index(detail.map(|v| v.div_euclid(20)))
            .ok_or_else(|| format!("outside climate grid: {detail:?}"))?;
        let local = usize::try_from(detail[1].rem_euclid(20) * 20 + detail[0].rem_euclid(20))
            .map_err(|e| e.to_string())?;
        let mut cache = self.cache.lock().map_err(|e| e.to_string())?;
        if let Some(pos) = cache.tiles.iter().position(|(i, _)| *i == key) {
            cache.tiles.swap(0, pos);
        } else {
            let cells = self.index[key].read(&mut cache.file, &self.table, None)?;
            cache.tiles.push_front((key, cells));
            cache.tiles.truncate(CACHE_SIZE);
        }
        Ok(cache.tiles[0].1[local])
    }

    /// Bilinear interpolation between detail cell centers, clamped at the map edges.
    ///
    /// # Errors
    /// Reports non-finite or off-map coordinates and failed tile reads.
    pub fn sample(&self, x_m: f32, z_m: f32) -> Result<ClimateSample, String> {
        let axis = |i: usize, m: f32| -> Result<_, String> {
            let value = f64::from(m) / 256.0;
            let start = self.origin[i] * 20;
            let end = start.wrapping_add_unsigned(self.tiles[i] * 20);
            if !(f64::from(start)..f64::from(end)).contains(&value) {
                return Err(format!("outside climate grid: {x_m}, {z_m}"));
            }
            let centered = (value - 0.5).clamp(f64::from(start), f64::from(end - 1));
            let lo = floor_i32(centered);
            let weight = f32_from_f64(centered - f64::from(lo));
            Ok((lo, (lo + 1).min(end - 1), weight))
        };
        let (x, x1, u) = axis(0, x_m)?;
        let (z, z1, v) = axis(1, z_m)?;
        let sources = [
            ([x, z], (1.0 - u) * (1.0 - v)),
            ([x1, z], u * (1.0 - v)),
            ([x, z1], (1.0 - u) * v),
            ([x1, z1], u * v),
        ];
        let mut fields = ClimateFields::default();
        for (detail, weight) in sources {
            if weight > 0.0 {
                fields.accumulate(&self.cell(detail)?.fields, weight);
            }
        }
        Ok(ClimateSample { sources, fields })
    }
}

#[cfg(test)]
mod tests;
