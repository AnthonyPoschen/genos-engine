//! The terrain stream replaces a patch only at the end of its transition.
//! Both levels fit in the ordinary 64-byte vertex. Each frame supplies one weight.
use crate::pack::{unorm16, GpuVertex};
use crate::pool::PackedVertices;
use std::hash::{DefaultHasher, Hash, Hasher};

#[derive(Clone, Copy, Debug)]
pub struct TerrainSample {
    pub height: f32,
    pub normal: [f32; 3],
    /// Linear RGB.
    pub color: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct TerrainVertex(GpuVertex);

impl TerrainVertex {
    #[must_use]
    pub fn new([x, z]: [f32; 2], fine: TerrainSample, coarse: TerrainSample) -> Self {
        let [nx, ny, nz] = coarse.normal.map(|n| unorm16(n * 0.5 + 0.5));
        let [red, green, blue] = coarse.color.map(unorm16);
        Self(GpuVertex {
            pos: [x, fine.height, z],
            albedo: fine.color,
            normal: fine.normal,
            shade: 1.0,
            uv: [0.0, coarse.height],
            joints: [nx, ny, nz, 0],
            weights: [red, green, blue, 0],
        })
    }
}

#[derive(Clone, Debug)]
pub struct TerrainPatch {
    pub(crate) key: u64,
    pub(crate) vertices: PackedVertices,
}

impl TerrainPatch {
    #[must_use]
    pub fn new(vertices: Vec<TerrainVertex>) -> Self {
        let mut hash = DefaultHasher::new();
        "terrain".hash(&mut hash);
        let vertices = vertices
            .into_iter()
            .map(|TerrainVertex(v)| {
                v.pos.map(f32::to_bits).hash(&mut hash);
                v.normal.map(f32::to_bits).hash(&mut hash);
                v.albedo.map(f32::to_bits).hash(&mut hash);
                v.uv[1].to_bits().hash(&mut hash);
                v.joints.hash(&mut hash);
                v.weights.hash(&mut hash);
                v
            })
            .collect();
        Self {
            key: hash.finish(),
            vertices: PackedVertices::new(vertices),
        }
    }

    #[must_use]
    pub fn storage_bytes(&self) -> u64 {
        u64::try_from(std::mem::size_of_val(self.vertices.records.as_slice())).unwrap_or(u64::MAX)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.vertices.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.vertices.records.is_empty()
    }
}
