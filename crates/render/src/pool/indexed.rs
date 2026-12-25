//! Convert packed corners to local indices once, on a shape cache miss.
use super::{Block, GpuVertex, MeshPool};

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

#[derive(Clone, Debug)]
pub(crate) struct PackedVertices {
    pub records: Vec<GpuVertex>,
    indexed_corners: Option<u32>,
}

impl PackedVertices {
    pub fn new(corners: Vec<GpuVertex>) -> Self {
        if let Some(packed) = Self::indexed(&corners) {
            return packed;
        }
        Self {
            records: corners,
            indexed_corners: None,
        }
    }

    // A collision only costs a missed reuse. Always compare all 64 bytes,
    // including the coarse surface samples at a terrain seam.
    fn indexed(corners: &[GpuVertex]) -> Option<Self> {
        if corners.is_empty() {
            return None;
        }
        let count = u32::try_from(corners.len()).ok()?;
        let suffix = corners.len().div_ceil(16);
        let slots = corners.len().clamp(1, 16384).next_power_of_two();
        let mut recent = vec![u32::MAX; slots];
        let mut records = Vec::with_capacity(corners.len() / 4);
        let mut indices = Vec::with_capacity(suffix);
        for chunk in corners.chunks(16) {
            let mut words = [0; 16];
            for (word, &corner) in words.iter_mut().zip(chunk) {
                let [x, y, z] = corner.pos.map(f32::to_bits);
                let hash = (x ^ y.rotate_left(11) ^ z.rotate_left(21)).wrapping_mul(0x9e37_79b9);
                let slot = usize::try_from(hash >> 18).ok()? & (slots - 1);
                let id = &mut recent[slot];
                if records.get(usize::try_from(*id).ok()?).copied().map(bits) != Some(bits(corner))
                {
                    *id = u32::try_from(records.len()).ok()?;
                    records.push(corner);
                    if records.len() + suffix >= corners.len() {
                        return None;
                    }
                }
                *word = *id;
            }
            indices.push(index_record(words));
        }
        records.extend(indices);
        records.shrink_to_fit();
        Some(Self {
            records,
            indexed_corners: Some(count),
        })
    }

    pub fn hash_records(&self, hash: &mut impl std::hash::Hasher) {
        use std::hash::Hash;
        self.indexed_corners.hash(hash);
        for &vertex in &self.records {
            bits(vertex).hash(hash);
        }
    }

    pub fn from_indices(mut records: Vec<GpuVertex>, indices: &[u32]) -> Option<Self> {
        let count = u32::try_from(indices.len()).ok()?;
        let unique = u32::try_from(records.len()).ok()?;
        if count == 0 || indices.iter().any(|&i| i >= unique) {
            return None;
        }
        records.reserve_exact(indices.len().div_ceil(16));
        for chunk in indices.chunks(16) {
            let mut words = [0; 16];
            words[..chunk.len()].copy_from_slice(chunk);
            records.push(index_record(words));
        }
        records.shrink_to_fit();
        Some(Self { records, indexed_corners: Some(count) })
    }

    pub fn len(&self) -> usize {
        self.indexed_corners
            .map_or(self.records.len(), |n| n as usize)
    }

    pub fn corner(&self, index: usize) -> GpuVertex {
        let Some(count) = self.indexed_corners else {
            return self.records[index];
        };
        let base = self.records.len() - count.div_ceil(WORDS) as usize;
        let word = bits(self.records[base + index / 16])[index % 16];
        self.records[word as usize]
    }

    pub fn corners(&self) -> impl Iterator<Item = GpuVertex> + '_ {
        (0..self.len()).map(|i| self.corner(i))
    }

    /// Borrow the unique vertex slice and unpacked corner indices when this patch is already indexed.
    pub(crate) fn unpacked_indexed(&self) -> Option<(&[GpuVertex], Vec<u32>)> {
        let count = usize::try_from(self.indexed_corners?).ok()?;
        let suffix = count.div_ceil(WORDS as usize);
        let vert_end = self.records.len().checked_sub(suffix)?;
        let mut indices = Vec::with_capacity(count);
        for &record in &self.records[vert_end..] {
            let words = bits(record);
            let take = (count - indices.len()).min(WORDS as usize);
            indices.extend_from_slice(&words[..take]);
        }
        Some((&self.records[..vert_end], indices))
    }
}

impl MeshPool {
    pub fn insert_terrain(&mut self, key: u64, packed: &PackedVertices) -> Option<Block> {
        self.insert(key, &packed.records, packed.indexed_corners, true)
    }

    pub fn insert_packed_static(&mut self, key: u64, packed: &PackedVertices) -> Option<Block> {
        self.insert(key, &packed.records, packed.indexed_corners, false)
    }

    pub fn insert_static(&mut self, key: u64, corners: &[GpuVertex]) -> Option<Block> {
        if let Some(packed) = PackedVertices::indexed(corners) {
            return self.insert(key, &packed.records, packed.indexed_corners, false);
        }
        self.use_mesh(key, corners)
    }

    /// Store vertices and their index stream in the same pool allocation.
    /// Local indices keep hidden face numbers stable.
    pub fn insert_skinned(&mut self, key: u64, corners: &[GpuVertex]) -> Option<Block> {
        let count = u32::try_from(corners.len()).ok()?;
        let records = count.div_ceil(WORDS);
        let mut unique = Vec::new();
        // A full corner weighs 64 bytes. Keep one compact index per slot
        // instead of copying each unique corner into the lookup table too.
        use std::hash::{BuildHasher, RandomState};
        let hash = RandomState::new();
        let slots = corners.len().checked_mul(2)?.checked_next_power_of_two()?;
        let mut ids = vec![u32::MAX; slots];
        let mut indices = Vec::with_capacity(corners.len().div_ceil(16));
        for chunk in corners.chunks(16) {
            let mut words = [0; 16];
            for (word, &corner) in words.iter_mut().zip(chunk) {
                let value = bits(corner);
                let mut slot = usize::try_from(hash.hash_one(value) & u64::try_from(slots - 1).ok()?).ok()?;
                loop {
                    let id = ids[slot];
                    if id == u32::MAX {
                        if unique.len() >= (count - records) as usize {
                            return self.use_mesh(key, corners);
                        }
                        *word = u32::try_from(unique.len()).ok()?;
                        ids[slot] = *word;
                        unique.push(corner);
                        break;
                    }
                    if bits(unique[id as usize]) == value {
                        *word = id;
                        break;
                    }
                    slot = (slot + 1) & (slots - 1);
                }
            }
            indices.push(index_record(words));
        }
        let vertex_count = u32::try_from(unique.len()).ok()?;
        if vertex_count >= count - records {
            return self.use_mesh(key, corners);
        }
        unique.extend(indices);
        self.insert(key, &unique, Some(count), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pool::blank_vertex;

    #[test]
    fn indexed_skin_preserves_corner_bytes_after_sharing_and_page_growth() {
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
        assert_eq!(pool.span(), 3 + 7 + 2);
        assert_eq!(pool.indexed_counts(), (21, 7));
        let uploaded = pool.pending().to_vec();
        pool.finish_frame();
        pool.begin_frame();
        assert_eq!(pool.use_mesh(2, &[]), Some(block));
        assert_eq!(pool.dirty(), []);
        pool.finish_frame();
        pool.begin_frame();
        let next = pool.use_mesh(3, &vec![a; 1024]).expect("next page");
        assert_eq!(pool.location(next.offset), (1, 0));
        assert_eq!(pool.use_mesh(2, &[]), Some(block));
        let verts = &uploaded[block.offset as usize..];
        let indices = verts[7..].iter().copied().flat_map(bits);
        for (corner, index) in corners.iter().zip(indices) {
            assert_eq!(
                bits(*corner),
                bits(verts[usize::try_from(index).expect("index")])
            );
        }
    }

    #[test]
    fn retiring_a_terrain_patch_releases_just_its_buffer() {
        let mut pool = MeshPool::default();
        let patch = PackedVertices::new(vec![blank_vertex(); 6]);
        pool.begin_frame();
        let left = pool.insert_terrain(1, &patch).expect("left");
        let right = pool.insert_terrain(2, &patch).expect("right");
        pool.finish_frame();
        pool.begin_frame();
        assert_eq!(pool.use_mesh(2, &[]), Some(right));
        pool.finish_frame();
        assert!(!pool.pages()[pool.location(left.offset).0].active);
        assert!(pool.pages()[pool.location(right.offset).0].active);
        assert!(pool.pending().is_empty());
    }

    #[test]
    fn terrain_turn_and_revisit_preserve_both_surfaces_in_triangle_order() {
        use crate::{TerrainPatch, TerrainSample, TerrainVertex};
        let fine = TerrainSample {
            height: 23.0,
            normal: [0.0, 1.0, 0.0],
            color: [0.1, 0.4, 0.2],
        };
        let mut corners = Vec::new();
        let mut expected = Vec::new();
        for z in 0..64_u16 {
            for x in 0..64_u16 {
                for (i, j) in [(0, 0), (0, 1), (1, 0), (1, 0), (0, 1), (1, 1)] {
                    let pos = [f32::from(x + i), f32::from(z + j)];
                    let coarse = TerrainSample {
                        height: if x < 32 { 22.0 } else { 21.0 },
                        ..fine
                    };
                    expected.push(([pos[0], fine.height, pos[1]], coarse.height));
                    corners.push(TerrainVertex::new(pos, fine, coarse));
                }
            }
        }
        let patch = TerrainPatch::new(corners);
        assert_eq!(patch.len(), 64 * 64 * 6);
        assert!(patch.storage_bytes() < 64 * 64 * 6 * 32);
        let mut pool = MeshPool::default();
        for _ in 0..2 {
            pool.begin_frame();
            let block = pool
                .insert_terrain(patch.key, &patch.vertices)
                .expect("terrain");
            assert_eq!(pool.dirty(), &[(block.offset, u32::try_from(patch.vertices.records.len()).expect("patch size"))]);
            let suffix = block.vertices.expect("shared samples") as usize;
            let verts = pool.pending();
            let indices = verts[suffix..].iter().copied().flat_map(bits);
            let drawn: Vec<_> = indices
                .take(block.count as usize)
                .map(|index| {
                    let v = verts[index as usize];
                    (v.pos, v.uv[1])
                })
                .collect();
            assert_eq!(drawn, expected);
            pool.finish_frame();
            pool.begin_frame();
            pool.keep_nearby([(patch.key, 8000.0)], [4000.0; 3], 64000.0, u64::MAX);
            pool.finish_frame();
            assert!(!pool.contains(patch.key));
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
        assert_eq!(pool.span(), 3);
    }
}
