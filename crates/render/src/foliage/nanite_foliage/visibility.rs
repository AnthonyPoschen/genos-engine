//! Plant visibility uses position and wind only. The full indices at the
//! start of each cluster still select the original corners for shading.
use super::{GpuClusterRecord, NaniteClusterVertex};

pub(crate) fn pack(
    clusters: &mut [GpuClusterRecord],
    vertices: &[NaniteClusterVertex],
    indices: &[u32],
) -> Vec<u32> {
    let words = indices.len() + indices.len() / 3 + vertices.len() * 4;
    if u32::try_from(words).is_err() {
        return indices.to_vec();
    }
    let mut out = Vec::with_capacity(words);
    let index = |word: u32| usize::try_from(word).unwrap_or(0);
    for rec in clusters {
        let start = index(rec.index_offset);
        let tris = &indices[start..start + index(rec.triangle_count()) * 3];
        let base = index(rec.vertex_offset);
        let verts = &vertices[base..base + index(rec.vertex_count())];
        rec.index_offset = u32::try_from(out.len()).unwrap_or(0);
        out.extend_from_slice(tris);

        // Keep the original stream for any mesh outside the 128v/128t
        // contract or with joints beyond the four-bone wind palette.
        if verts.len() > 128
            || rec.triangle_count() > 128
            || verts.iter().any(|v| v.color_skin[1] & !0x0003_0003 != 0)
        {
            continue;
        }
        let mut columns = [[0; 4]; 128];
        let mut slots = [u8::MAX; 256];
        let mut remap = [0u8; 128];
        let mut count = 0u8;
        for (i, v) in verts.iter().enumerate() {
            let [x, y, z, _] = v.pos_u.map(f32::to_bits);
            let [_, joints, _, weights] = v.color_skin;
            let skin = (weights & 0xffff) | ((joints & 3) << 16) | ((joints >> 16) << 18);
            let key = [x, y, z, skin];
            let hash = x ^ y.rotate_left(9) ^ z.rotate_left(18);
            let mut slot = usize::from(hash.wrapping_mul(0x9e37_79b9).to_be_bytes()[0]);
            while slots[slot] != u8::MAX && columns[usize::from(slots[slot])] != key {
                slot = (slot + 1) & 255;
            }
            if slots[slot] == u8::MAX {
                columns[usize::from(count)] = key;
                slots[slot] = count;
                count += 1;
            }
            remap[i] = slots[slot];
        }
        // A disabled two-sided cone has no axis. Mark this stream with
        // an out-of-range axis and store the compact vertex count beside it.
        rec.cone_axis_cutoff = [2., f32::from(count), 0., 1.];
        for &[a, b, c] in tris.as_chunks::<3>().0 {
            out.push(u32::from_le_bytes([
                remap[index(a)],
                remap[index(b)],
                remap[index(c)],
                0,
            ]));
        }
        for field in 0..4 {
            out.extend(columns[..usize::from(count)].iter().map(|v| v[field]));
        }
    }
    out
}
