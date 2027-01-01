//! Sparse 9 m tiles, four 3 m samples on each axis. Duplicate edge
//! samples so a fragment only needs one tile for bilinear filtering.
use super::{BoneDualQuat, Grass, index};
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
    let first = nodes.len();
    let count = index(tiles.len());
    nodes.push(BoneDualQuat {
        real: [0., 0., f32::from_bits(count + 1), 0.],
        dual: [0.; 4],
    });
    nodes.resize(
        first + 1 + tiles.len(),
        BoneDualQuat {
            real: [0.; 4],
            dual: [0.; 4],
        },
    );
    let records = &mut nodes[first + 1..];
    for (i, ([x, z], cols)) in tiles.into_iter().enumerate() {
        let key = [x, z].map(i32::cast_unsigned);
        let hash = key[0].wrapping_mul(0x9e37_79b1) ^ key[1].wrapping_mul(0x85eb_ca77);
        let bucket = usize::try_from(hash % count).unwrap_or_default();
        // Each tile stores its successor in z and a separate bucket head in w.
        let next = std::mem::replace(&mut records[bucket].real[3], f32::from_bits(index(i + 1)));
        records[i].real[..3].copy_from_slice(&[
            f32::from_bits(key[0]),
            f32::from_bits(key[1]),
            next,
        ]);
        records[i].dual = cols.map(f32::from_bits);
    }
}
