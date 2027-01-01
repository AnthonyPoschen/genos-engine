//! Static material selection for the walking area. The terrain shader still
//! evaluates procedural layers, texture footprints, rainfall and deposits.
//! Zero selects the exact tree walk at mixed cells or overlapping litter.
use super::{index, BoneDualQuat};

const SIDE: usize = 64;
const PITCH: f32 = 4.;
pub(super) const RECORDS: usize = SIDE * SIDE / 8;
// The widest shader transition is 6 m. Allow another metre for rounding
// at the outer limits of the map, including the shader's cell conversion.
const PAD: f32 = 7.;

/// Cache edge candidates in the unused half of the polygon records. Each
/// strip stores one bit per edge, including every possible ray crossing and
/// every segment close enough to contribute to the material fade.
pub(super) fn index_edges(edges: &mut [BoneDualQuat]) {
    if edges.len() < 16 {
        return;
    }
    let bottom = edges.iter().map(|e| e.real[1]).fold(f32::MAX, f32::min);
    let top = edges.iter().map(|e| e.real[1]).fold(f32::MIN, f32::max);
    let scale = 32. / (top - bottom).max(1.);
    edges[0].dual = [bottom, scale, 0., 0.];
    let groups = edges.len().div_ceil(32);
    for i in 0..edges.len() {
        let [_, a, _, b] = edges[i].real;
        let strip = |z: f32| {
            (0_u16..31)
                .take_while(|&s| (z - bottom) * scale >= f32::from(s + 1))
                .count()
        };
        for row in strip(a.min(b) - PAD)..=strip(a.max(b) + PAD) {
            let word = row * groups + i / 32;
            let mask = &mut edges[1 + word / 4].dual[word % 4];
            *mask = f32::from_bits(mask.to_bits() | (1 << (i % 32)));
        }
    }
}

fn coordinate(i: usize) -> f32 {
    f32::from(u16::try_from(i).unwrap_or_default()) * PITCH
}

// A horizontal scanline supplies the inside parity. Reject the whole cell
// when a segment can touch its padded rectangle, including concave notches
// and narrow holes that all four corners would miss.
fn classify(edges: &[BoneDualQuat], x: f32, z: f32) -> (u64, u64) {
    let mut inside = 0;
    let mut boundary = 0;
    let left = |end: f32| {
        let n = ((end - x) / PITCH).ceil();
        let count = genos_math::floor_i32(f64::from(n)).clamp(0, 64);
        (1_u64
            .checked_shl(u32::try_from(count).unwrap_or_default())
            .unwrap_or(0))
        .wrapping_sub(1)
    };
    for edge in edges {
        let [mut start_x, mut low_z, mut end_x, mut high_z] = edge.real;
        if low_z > high_z {
            std::mem::swap(&mut start_x, &mut end_x);
            std::mem::swap(&mut low_z, &mut high_z);
        }
        if high_z < z - PAD || low_z > z + PITCH + PAD {
            continue;
        }
        let at =
            |y: f32| start_x + (end_x - start_x) * ((y - low_z) / (high_z - low_z)).clamp(0., 1.);
        let (lo, hi) = if high_z <= low_z {
            (start_x, end_x)
        } else {
            (at(z - PAD), at(z + PITCH + PAD))
        };
        boundary |= left(lo.max(hi) + PAD) & !left(lo.min(hi) - PAD - PITCH);
        if low_z <= z && high_z > z {
            inside ^= left(at(z));
        }
    }
    (inside, boundary)
}

fn tiles(nodes: &[BoneDualQuat], origin: [f32; 2]) -> Vec<u32> {
    let [x, z] = origin;
    let width = coordinate(SIDE);
    let mut result = vec![0; SIDE * SIDE];
    let mut ranks = vec![0; SIDE * SIDE];
    let mut i = 0;
    let end = nodes[0].dual[0].to_bits() & 0x3fff_ffff;
    while index(i) < end {
        let node = &nodes[i];
        let [left, back, right, front] = node.real;
        let [next, rank, material, flags] = node.dual.map(f32::to_bits);
        let next = usize::try_from(next & 0x3fff_ffff).unwrap_or_default();
        if next > i + 1 && flags.trailing_zeros() >= 2 {
            i = if left > x + width + PAD
                || back > z + width + PAD
                || right < x - PAD
                || front < z - PAD
            {
                next
            } else {
                i + 1
            };
            continue;
        }
        let [center_x, center_z, radius_squared, _] = node.real;
        let radius = radius_squared.sqrt();
        if center_x + radius >= x - PAD
            && center_x - radius <= x + width + PAD
            && center_z + radius >= z - PAD
            && center_z - radius <= z + width + PAD
        {
            let layers = if flags & 2 != 0 { material } else { 0 };
            let extra = usize::try_from(2 * layers + ((flags >> 2) & 63)).unwrap_or_default();
            for row in 0..SIDE {
                let row_z = z + coordinate(row);
                if row_z > center_z + radius + PAD || row_z + PITCH < center_z - radius - PAD {
                    continue;
                }
                let (interior, boundary) = if flags & 1 != 0 {
                    classify(&nodes[i + 1..next - extra], x, row_z)
                } else {
                    // Conservative rejection for circular paint and erasures.
                    (0, u64::MAX)
                };
                let mut mask = interior | boundary;
                while mask != 0 {
                    let col = usize::try_from(mask.trailing_zeros()).unwrap_or_default();
                    mask &= mask - 1;
                    let tile = row * SIDE + col;
                    if rank <= ranks[tile] {
                        continue;
                    }
                    let col_x = x + coordinate(col);
                    if col_x > center_x + radius + PAD || col_x + PITCH < center_x - radius - PAD {
                        continue;
                    }
                    ranks[tile] = rank;
                    result[tile] = if boundary & (1 << col) == 0 && layers > 0 {
                        index(i + 1)
                    } else {
                        0
                    };
                }
            }
        }
        i = next;
    }
    result
}

pub(super) fn append(nodes: &mut Vec<BoneDualQuat>, origin: [f32; 2]) {
    for group in tiles(nodes, origin).as_chunks::<8>().0 {
        nodes.push(BoneDualQuat {
            real: std::array::from_fn(|i| f32::from_bits(group[i])),
            dual: std::array::from_fn(|i| f32::from_bits(group[i + 4])),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::grass_cover::{Grass, GrassCover};
    use genos_math::Vec3;

    #[test]
    fn interior_tiles_follow_paint_order_and_leave_blends_and_erasures_live() -> Result<(), String>
    {
        let history = genos_json::parse(
            r#"{
            "terrains":{"soil":{"ground":"dirt","mix":[{"mesh":"fern","weight":1}]}},
            "templates":{"Bank":[{"terrain":"soil","weight":1,"clump":[3,8]}]},
            "strokes":[
                {"template":"Bank","polygon":[[-128,-128],[128,-128],[128,128],[-128,128]],"density":100,"length":[1,1],"width":0.01,"seed":123},
                {"template":"Bank","polygon":[[-64,-64],[64,-64],[64,64],[2,64],[2,-8],[1,-8],[1,64],[-64,64]],"density":100,"length":[1,1],"width":0.01,"seed":124},
                {"center":[32,32],"radius":1,"density":0,"length":[1,1],"width":0.01,"seed":125}
            ]}"#,
        )?;
        let field = Grass::terrain_from_json(&history, Vec3::ZERO, |_, _| None)?;
        let cover = GrassCover::new(field.strokes(), Some(&field));
        let cells = tiles(&cover.nodes, [-128.; 2]);
        let rank = |x: usize, z: usize| {
            let slot = cells[z * SIDE + x];
            slot.checked_sub(1)
                .map(|i| cover.nodes[usize::try_from(i).unwrap()].dual[1].to_bits())
        };
        assert_eq!(rank(8, 32), Some(1));
        assert_eq!(rank(24, 32), Some(2));
        assert_eq!(rank(16, 32), None, "shared material edge");
        assert_eq!(rank(32, 32), None, "notch narrower than one cell");
        assert_eq!(rank(40, 40), None, "eraser inside the newer paint");
        Ok(())
    }

    #[test]
    fn strips_include_every_crossing_and_both_sides_of_the_fade() {
        for count in [16, 31, 32, 33, 230, 256] {
            let mut edges: Vec<_> = (0..count)
                .map(|i| {
                    let z = coordinate(i);
                    BoneDualQuat {
                        real: [0., z, 8., z + 4.],
                        dual: [0.; 4],
                    }
                })
                .collect();
            index_edges(&mut edges);
            let scale = edges[0].dual[1];
            for (i, edge) in edges.iter().enumerate() {
                for z in [edge.real[1] - 6., edge.real[1] + 2., edge.real[3] + 6.] {
                    let row =
                        usize::try_from(genos_math::floor_i32(f64::from(z * scale)).clamp(0, 31))
                            .unwrap();
                    let word = row * count.div_ceil(32) + i / 32;
                    assert_ne!(
                        edges[1 + word / 4].dual[word % 4].to_bits() & (1 << (i % 32)),
                        0
                    );
                }
            }
        }
    }
}
