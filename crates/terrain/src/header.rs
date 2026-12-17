use crate::{CELL_M, EDGE, PAYLOAD_OFFSET, SPACING_M, VERSION};
use std::io::{Read, Write};

const MAGIC: [u32; 2] = [u32::from_le_bytes(*b"GENT"), u32::from_le_bytes(*b"ERR\0")];
const UNORM16: u32 = 1;
const RGB8_SRGB: u32 = 1;

fn stride(has_albedo: bool) -> u32 {
    u32::from(EDGE).pow(2) * if has_albedo { 5 } else { 2 }
}

#[derive(Debug)]
pub(crate) struct Header {
    pub origin: [i32; 2],
    pub cells: [u32; 2],
    pub height_m: [f32; 2],
    pub file_bytes: u64,
    pub has_albedo: bool,
}

impl Header {
    pub fn new(
        origin: [i32; 2],
        cells: [u32; 2],
        height_m: [f32; 2],
        has_albedo: bool,
    ) -> Result<Self, String> {
        for (start, count) in origin.into_iter().zip(cells) {
            if count == 0 {
                return Err("cell counts must be positive".into());
            }
            if start.checked_add_unsigned(count - 1).is_none() {
                return Err(format!(
                    "cell coordinates overflow i32 at {start} with {count} cells"
                ));
            }
        }
        let span = height_m[1] - height_m[0];
        if !span.is_finite() || span <= 0.0 {
            return Err("height range must have a finite, positive span in metres".into());
        }
        let count = u64::from(cells[0]) * u64::from(cells[1]);
        let file_bytes = count
            .checked_mul(u64::from(stride(has_albedo)))
            .and_then(|bytes| bytes.checked_add(u64::from(PAYLOAD_OFFSET)))
            .ok_or("terrain byte length overflows u64")?;
        Ok(Self {
            origin,
            cells,
            height_m,
            file_bytes,
            has_albedo,
        })
    }

    pub fn cell_bytes(&self) -> u32 {
        stride(self.has_albedo)
    }

    pub fn write(&self, writer: &mut impl Write) -> std::io::Result<()> {
        let words = [
            MAGIC[0],
            MAGIC[1],
            VERSION,
            PAYLOAD_OFFSET,
            self.origin[0].cast_unsigned(),
            self.origin[1].cast_unsigned(),
            self.cells[0],
            self.cells[1],
            u32::from(CELL_M),
            u32::from(SPACING_M),
            self.height_m[0].to_bits(),
            self.height_m[1].to_bits(),
            UNORM16,
            self.cell_bytes(),
            if self.has_albedo { RGB8_SRGB } else { 0 },
            0,
        ];
        writer.write_all(words.map(u32::to_le_bytes).as_flattened())
    }

    pub fn read(reader: &mut impl Read) -> Result<Self, String> {
        let mut bytes = [[0; 4]; 16];
        reader
            .read_exact(bytes.as_flattened_mut())
            .map_err(|error| format!("cannot read terrain header ({error})"))?;
        let words = bytes.map(u32::from_le_bytes);
        if words[..2] != MAGIC {
            return Err("invalid terrain magic".into());
        }
        let has_albedo = match words[14] {
            0 => false,
            RGB8_SRGB => true,
            code => return Err(format!("unknown terrain albedo encoding {code}")),
        };
        for (field, actual, expected) in [
            ("version", words[2], VERSION),
            ("payload offset", words[3], PAYLOAD_OFFSET),
            ("cell size", words[8], u32::from(CELL_M)),
            ("sample spacing", words[9], u32::from(SPACING_M)),
            ("encoding", words[12], UNORM16),
            ("cell stride", words[13], stride(has_albedo)),
            ("reserved field", words[15], 0),
        ] {
            if actual != expected {
                return Err(format!(
                    "invalid terrain {field} {actual}, expected {expected}"
                ));
            }
        }
        Self::new(
            [words[4].cast_signed(), words[5].cast_signed()],
            [words[6], words[7]],
            [f32::from_bits(words[10]), f32::from_bits(words[11])],
            has_albedo,
        )
    }

    pub fn offset(&self, [x, z]: [i32; 2]) -> Option<u64> {
        let [ox, oz] = self.origin;
        let [nx, nz] = self.cells;
        let dx = x.abs_diff(ox);
        let dz = z.abs_diff(oz);
        if x < ox || z < oz || dx >= nx || dz >= nz {
            return None;
        }
        let index = u64::from(dz) * u64::from(nx) + u64::from(dx);
        Some(u64::from(PAYLOAD_OFFSET) + index * u64::from(self.cell_bytes()))
    }
}
