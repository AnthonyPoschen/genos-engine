//! Sparse 9 m tiles, four 3 m samples on each axis. Duplicate edge
//! samples so a fragment only needs one tile for bilinear filtering.
use super::{index, BoneDualQuat, Grass};
use std::collections::BTreeMap;

pub(super) fn append(grass: &Grass, nodes: &mut Vec<BoneDualQuat>) {
    let mut tiles = BTreeMap::<[i32; 2], [u32; 4]>::new();
    for ([x, z], [leaf, stone]) in grass.deposits() {
        let byte = u32::from(leaf >> 4) | u32::from(stone & 0xf0);
        if byte == 0 {
            continue;
        }
        for i in x.saturating_sub(1).div_euclid(3)..=x.div_euclid(3) {
            for j in z.saturating_sub(1).div_euclid(3)..=z.div_euclid(3) {
                let col = x.saturating_sub(i.saturating_mul(3));
                let row = z.saturating_sub(j.saturating_mul(3));
                if let Some(word) = tiles
                    .entry([i, j])
                    .or_default()
                    .get_mut(usize::try_from(row).unwrap_or(4))
                {
                    *word |= byte << (col * 8);
                }
            }
        }
    }
    if tiles.is_empty() {
        return;
    }
    // The top bit marks an optional table after the BVH skip link.
    nodes[0].dual[0] = f32::from_bits(nodes[0].dual[0].to_bits() | 0x8000_0000);
    let count = f32::from_bits(index(tiles.len()));
    for ([x, z], cols) in tiles {
        nodes.push(BoneDualQuat {
            real: [
                f32::from_bits(x.cast_unsigned()),
                f32::from_bits(z.cast_unsigned()),
                count,
                0.,
            ],
            dual: cols.map(f32::from_bits),
        });
    }
}
