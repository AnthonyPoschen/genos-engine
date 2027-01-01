use super::{
    face_fronts, face_planes, mean_albedo, pack_half2, seat_word, voxel_size, written_area,
    CellSet, ConeField, FieldVoxels, Voxel, BRICK, FIELD_FINEST, PADDED, PLANE_COARSEST,
};

pub(crate) const COARSE_WORDS: usize = 26;
pub(crate) type PackedBrick = Vec<(usize, [u32; COARSE_WORDS])>;

// Word 14 keeps neighbourhood occupancy in bit zero. The next six bits
// identify exactly which *packed* face areas a cone can read. A negative
// area is a back blocker. Both signed zeros discard the face.
pub(crate) fn face_mask(words: &[u32; COARSE_WORDS]) -> u32 {
    let mut mask = 0;
    for face in 0..6 {
        if words[2 * face + 1] & 0x7fff_0000 != 0 {
            mask |= 2 << face;
        }
    }
    mask
}

fn coarse_record(voxel: &Voxel, cell: [i32; 3], size: f32) -> [u32; COARSE_WORDS] {
    let mut words = [0; COARSE_WORDS];
    for (d, &[r, g, b]) in voxel.light.iter().enumerate() {
        words[2 * d] = pack_half2(r, g);
        words[2 * d + 1] = pack_half2(b, written_area(voxel, d));
    }
    let [r, g, b] = voxel.lamp_light;
    words[12] = pack_half2(r, g);
    words[13] = pack_half2(b, voxel.lamp_area);
    words[15] = seat_word(voxel, cell, size);
    let [r, g, b] = mean_albedo(voxel);
    words[16] = pack_half2(r, g);
    words[17] = pack_half2(b, 0.);
    for (start, halves) in [
        (18, face_planes(voxel, cell, size)),
        (23, face_fronts(voxel, cell, size)),
    ] {
        for (i, pair) in halves.as_chunks::<2>().0.iter().enumerate() {
            words[start + i] = u32::from(pair[0]) | (u32::from(pair[1]) << 16);
        }
    }
    words
}

// A cell on a corner appears in its owner's interior and up to seven aprons.
// Halo cells can lie in a missing brick but still appear in a neighbour's apron.
fn copies(field: &ConeField, level: u8, cell: [i32; 3], mut visit: impl FnMut(usize, usize)) {
    let lo = cell.map(|c| (c - 1).div_euclid(BRICK));
    let hi = cell.map(|c| (c + 1).div_euclid(BRICK));
    for z in lo[2]..=hi[2] {
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                let base = [x, y, z].map(|b| b * BRICK);
                let Some(slot) = field.entry(level, base) else {
                    continue;
                };
                let [a, b, c] = [0, 1, 2].map(|axis| cell[axis] - base[axis] + 1);
                let index = (c * PADDED + b) * PADDED + a;
                visit(
                    usize::try_from(slot).unwrap_or(0),
                    usize::try_from(index).unwrap_or(0),
                );
            }
        }
    }
}

impl FieldVoxels {
    pub(super) fn pack_bricks(&self, field: &mut ConeField, near: &[CellSet]) -> Vec<PackedBrick> {
        let count = field.coarse_origins.len();
        let volume = usize::try_from(PADDED.pow(3)).unwrap_or(0);
        let mut occupancy = std::mem::take(&mut field.occupancy);
        for (index, cells) in near.iter().enumerate() {
            let level = FIELD_FINEST + u8::try_from(index).unwrap_or(0);
            for &cell in cells {
                copies(field, level, cell, |slot, i| {
                    occupancy[slot * volume + i] = u8::MAX;
                });
            }
        }
        let mut seats = std::mem::take(&mut field.coarse_seats);
        let mut bricks = vec![PackedBrick::new(); count];
        for (&(level, cell), voxel) in &self.cells {
            if level <= PLANE_COARSEST {
                continue;
            }
            let mut record = coarse_record(voxel, cell, voxel_size(level));
            let faces = face_mask(&record);
            copies(field, level, cell, |slot, i| {
                record[14] = faces | u32::from(occupancy[slot * volume + i] != 0);
                seats[slot * volume + i] = record[15];
                bricks[slot].push((i, record));
            });
        }
        for brick in &mut bricks {
            brick.sort_unstable_by_key(|&(i, _)| i);
        }
        field.coarse_seats = seats;
        field.occupancy = occupancy;
        bricks
    }
}
