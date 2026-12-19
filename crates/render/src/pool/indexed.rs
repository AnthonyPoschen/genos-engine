//! Convert packed corners to local indices once, on a shape cache miss.
use super::{Block, GpuVertex, HashMap, MeshPool};

pub(crate) const WORDS: u32 = 16;
type Record = [u32; 16];

fn bits(vertex: GpuVertex) -> Record {
    // SAFETY: repr(C) GpuVertex contains 12 f32 and 8 u16 (64 bytes,
    // no padding). Every bit pattern is valid in the destination u32s.
    unsafe { std::mem::transmute(vertex) }
}

fn index_record(words: Record) -> GpuVertex {
    // SAFETY: The reverse layout above. f32 and u16 accept all bit patterns.
    // The GPU reads this suffix only as VK_INDEX_TYPE_UINT32.
    unsafe { std::mem::transmute(words) }
}

impl MeshPool {
    /// Store vertices and their index stream in the same pool allocation.
    /// Local indices survive relocation and keep hidden face numbers stable.
    pub fn insert_skinned(&mut self, key: u64, corners: &[GpuVertex]) -> Option<Block> {
        let count = u32::try_from(corners.len()).ok()?;
        let records = count.div_ceil(WORDS);
        let mut unique = Vec::new();
        let mut ids = HashMap::with_capacity(corners.len() / 2);
        let mut indices = Vec::with_capacity(corners.len().div_ceil(16));
        for chunk in corners.chunks(16) {
            let mut words = [0; 16];
            for (word, &corner) in words.iter_mut().zip(chunk) {
                let next = u32::try_from(unique.len()).ok()?;
                *word = *ids.entry(bits(corner)).or_insert_with(|| {
                    unique.push(corner);
                    next
                });
            }
            indices.push(index_record(words));
        }
        let vertex_count = u32::try_from(unique.len()).ok()?;
        if vertex_count >= count - records {
            return self.use_mesh(key, corners);
        }
        unique.extend(indices);
        self.insert(key, &unique, Some(count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::blank_vertex;

    #[test]
    fn indexed_skin_preserves_corner_bytes_after_sharing_and_relocation() {
        let a = blank_vertex();
        let mut seams = [a; 7];
        seams[1].normal[0] = -0.0;
        seams[2].uv[0] = 0.25;
        seams[3].joints[3] = u16::MAX;
        seams[4].weights[2] = 11;
        seams[5].albedo[2] = 0.75;
        seams[6].pos[2] = 0.25;
        let corners = seams.repeat(3);
        let mut pool = MeshPool::default();
        pool.begin_frame();
        pool.use_mesh(1, &[a; 3]);
        let block = pool.insert_skinned(2, &corners).expect("indexed draw");
        assert_eq!(block.count, 21);
        assert_eq!(block.vertices, Some(7));
        assert_eq!(pool.vertices().len(), 3 + 7 + 2);
        assert_eq!(pool.indexed_counts(), (21, 7));
        pool.finish_frame();
        pool.begin_frame();
        assert_eq!(pool.use_mesh(2, &[]), Some(block));
        assert_eq!(pool.dirty(), []);
        pool.finish_frame();
        assert_eq!(pool.compact()(block.offset), 0);
        let relocated = pool.use_mesh(2, &[]).expect("cached draw");
        assert_eq!(relocated.offset, 0);
        assert_eq!(relocated.vertices, Some(7));
        let verts = pool.vertices();
        let indices = verts[7..].iter().copied().flat_map(bits);
        for (corner, index) in corners.iter().zip(indices) {
            assert_eq!(
                bits(*corner),
                bits(verts[usize::try_from(index).expect("index")])
            );
        }
    }

    #[test]
    fn triangles_without_reuse_keep_the_direct_path() {
        let mut pool = MeshPool::default();
        let mut tri = [blank_vertex(); 3];
        tri[1].pos[0] = 1.0;
        tri[2].pos[1] = 1.0;
        assert_eq!(
            pool.insert_skinned(1, &tri).expect("direct draw").vertices,
            None
        );
        assert_eq!(pool.vertices().len(), 3);
    }
}
