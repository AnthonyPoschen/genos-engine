//! Terrain heights and optional sRGB albedo in 256 m world cells with shared borders.

pub mod climate;
pub mod collision;
pub mod decals;
pub mod grade;
mod header;
mod lod;
pub use lod::InsetLod;
mod pack;

pub use pack::{pack, pack_with_albedo};

use header::Header;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;

pub const CELL_M: u16 = 256;
pub const SPACING_M: u16 = 1;
pub const VERSION: u32 = 1;
pub const PAYLOAD_OFFSET: u32 = 64;
const EDGE: u16 = CELL_M / SPACING_M + 1;

/// World width of one terrain cell at this sample spacing.
#[must_use]
pub fn cell_m(spacing_m: f32) -> f32 {
    f32::from(CELL_M) * spacing_m
}

/// Cell that contains this world XZ. A point just west of 0 belongs to cell -1.
#[must_use]
pub fn cell_at(x: f32, z: f32, spacing_m: f32) -> [i32; 2] {
    let width = cell_m(spacing_m);
    [x, z].map(|m| genos_math::floor_i32(f64::from(m / width)))
}

/// World XZ of the west-south corner of this cell.
#[must_use]
pub fn cell_origin_m(cell: [i32; 2], spacing_m: f32) -> [f32; 2] {
    let width = f64::from(cell_m(spacing_m));
    cell.map(|index| genos_math::f32_from_f64(f64::from(index) * width))
}


#[derive(Debug)]
pub struct Terrain {
    file: Mutex<File>,
    header: Header,
}

impl Terrain {
    /// Read only the header and file length.
    ///
    /// # Errors
    /// Returns an error for an unreadable file, invalid header or wrong length.
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut file = File::open(path).map_err(|e| format!("{} ({e})", path.display()))?;
        let header = Header::read(&mut file).map_err(|e| format!("{} ({e})", path.display()))?;
        check_length(&file, path, header.file_bytes)?;
        Ok(Self {
            file: Mutex::new(file),
            header,
        })
    }

    #[must_use]
    pub fn origin(&self) -> [i32; 2] {
        self.header.origin
    }

    #[must_use]
    pub fn cells(&self) -> [u32; 2] {
        self.header.cells
    }

    #[must_use]
    pub fn height_m(&self) -> [f32; 2] {
        self.header.height_m
    }

    #[must_use]
    pub fn file_bytes(&self) -> u64 {
        self.header.file_bytes
    }

    #[must_use]
    pub fn cell_bytes(&self) -> u32 {
        self.header.cell_bytes()
    }

    #[must_use]
    pub fn has_albedo(&self) -> bool {
        self.header.has_albedo
    }

    #[must_use]
    pub fn contains(&self, cell: [i32; 2]) -> bool {
        self.offset(cell).is_some()
    }

    /// Byte offset of a world cell from the start of the file.
    #[must_use]
    pub fn offset(&self, cell: [i32; 2]) -> Option<u64> {
        self.header.offset(cell)
    }

    /// Seek directly to one world cell and read its heights and optional albedo.
    ///
    /// # Errors
    /// Returns an error if the cell is outside the terrain or the read fails.
    pub fn load_cell(&self, cell: [i32; 2]) -> Result<Tile, String> {
        let offset = self.offset(cell).ok_or_else(|| {
            format!(
                "cell {cell:?} outside terrain with origin {:?} and counts {:?}",
                self.origin(),
                self.cells()
            )
        })?;
        let mut bytes = vec![0; usize::try_from(self.cell_bytes()).map_err(|_| "cell too large")?];
        let mut file = self.file.lock().map_err(|_| "terrain file lock poisoned")?;
        file.seek(SeekFrom::Start(offset))
            .and_then(|_| file.read_exact(&mut bytes))
            .map_err(|e| format!("cannot read terrain cell {cell:?} at byte {offset} ({e})"))?;
        Ok(Tile {
            bytes,
            height_m: self.height_m(),
        })
    }
}

fn check_length(file: &File, path: &Path, expected: u64) -> Result<(), String> {
    let actual = file
        .metadata()
        .map_err(|e| format!("{} ({e})", path.display()))?
        .len();
    if actual != expected {
        return Err(format!(
            "{} has {actual} bytes, expected {expected}",
            path.display()
        ));
    }
    Ok(())
}

#[derive(Debug)]
pub struct Tile {
    bytes: Vec<u8>,
    height_m: [f32; 2],
}

impl Tile {
    /// Packed R16 heights followed by optional RGB8 albedo, each in row order, X first.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Height in metres at a grid vertex.
    ///
    /// # Panics
    /// Panics if either sample index is outside 0..=256.
    #[must_use]
    pub fn height(&self, x: u16, z: u16) -> f32 {
        assert!(x < EDGE && z < EDGE, "invalid terrain sample ({x}, {z})");
        let index = 2 * sample_index(x, z);
        let sample = u16::from_le_bytes([self.bytes[index], self.bytes[index + 1]]);
        let t = f32::from(sample) / f32::from(u16::MAX);
        interpolate(self.height_m[0], self.height_m[1], t)
    }

    /// RGB8 sRGB at a grid vertex, or None for no albedo or an invalid index.
    #[must_use]
    pub fn albedo(&self, x: u16, z: u16) -> Option<[u8; 3]> {
        if x >= EDGE || z >= EDGE {
            return None;
        }
        let start = usize::from(EDGE).pow(2) * 2 + 3 * sample_index(x, z);
        self.bytes.get(start..start + 3)?.try_into().ok()
    }

    /// Nearest RGB8 sRGB sample in local metres. Ties use the larger coordinate.
    #[must_use]
    pub fn albedo_at(&self, x: f32, z: f32) -> Option<[u8; 3]> {
        let nearest = |position| {
            let (lower, upper, weight) = interval(position)?;
            Some(if weight < 0.5 { lower } else { upper })
        };
        self.albedo(nearest(x)?, nearest(z)?)
    }

    /// Bilinear height in metres, or None outside the closed local square.
    #[must_use]
    pub fn height_at(&self, x: f32, z: f32) -> Option<f32> {
        let (x0, x1, tx) = interval(x)?;
        let (z0, z1, tz) = interval(z)?;
        let row = |z| interpolate(self.height(x0, z), self.height(x1, z), tx);
        Some(interpolate(row(z0), row(z1), tz))
    }
}

fn sample_index(x: u16, z: u16) -> usize {
    usize::from(z) * usize::from(EDGE) + usize::from(x)
}

fn interval(position_m: f32) -> Option<(u16, u16, f32)> {
    if !(0.0..=f32::from(CELL_M)).contains(&position_m) {
        return None;
    }
    let sample = position_m / f32::from(SPACING_M);
    let (mut lo, mut hi) = (0, EDGE - 1);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if f32::from(mid) <= sample {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    Some((lo, (lo + 1).min(EDGE - 1), sample - f32::from(lo)))
}

fn interpolate(a: f32, b: f32, t: f32) -> f32 {
    (1.0 - t).mul_add(a, t * b)
}

#[cfg(test)]
mod cell_tests {
    use super::{cell_at, cell_m, cell_origin_m, CELL_M};

    #[test]
    fn cells_start_on_the_boundary_and_extend_east_and_south() {
        let width = f32::from(CELL_M) * 0.5;
        assert_eq!(cell_m(0.5), width);
        assert_eq!(cell_at(-0.01, 0.0, 0.5), [-1, 0]);
        assert_eq!(cell_at(-width, width, 0.5), [-1, 1]);
        assert_eq!(cell_at(-width - 0.01, width - 0.01, 0.5), [-2, 0]);
        assert_eq!(cell_origin_m([-1, 1], 0.5), [-width, width]);
    }
}
