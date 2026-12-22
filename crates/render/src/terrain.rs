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
    pub fn regional(pos: [f32; 3], normal: [f32; 3], albedo: [f32; 3], uv: [f32; 2]) -> Self {
        let pose = crate::world::identity_pose();
        Self(GpuVertex {
            pos: crate::world::transform_pose(&pose, pos),
            normal: crate::pack::mesh_normal(&pose, normal, [0.0, 1.0, 0.0]),
            albedo,
            uv,
            shade: 1.0,
            joints: [0; 4],
            weights: [0; 4],
        })
    }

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
    regional: bool,
    pub(crate) key: u64,
    pub(crate) vertices: std::sync::Arc<PackedVertices>,
}

impl TerrainPatch {
    #[must_use]
    pub fn new(vertices: Vec<TerrainVertex>) -> Self {
        let corners = vertices.into_iter().map(|v| v.0).collect();
        Self::packed(PackedVertices::new(corners), false)
    }

    #[must_use]
    pub fn regional(vertices: Vec<TerrainVertex>, indices: &[u32]) -> Option<Self> {
        let records = vertices.into_iter().map(|v| v.0).collect();
        Some(Self::packed(
            PackedVertices::from_indices(records, indices)?,
            true,
        ))
    }

    fn packed(vertices: PackedVertices, regional: bool) -> Self {
        let mut hash = DefaultHasher::new();
        "terrain".hash(&mut hash);
        regional.hash(&mut hash);
        vertices.hash_records(&mut hash);
        Self {
            key: hash.finish(),
            vertices: std::sync::Arc::new(vertices),
            regional,
        }
    }

    #[must_use]
    pub fn is_regional(&self) -> bool {
        self.regional
    }

    pub fn fine_corners(&self) -> impl Iterator<Item = ([f32; 3], [f32; 3])> + '_ {
        self.vertices.corners().map(|v| (v.pos, v.normal))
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

#[cfg(test)]
mod tests {
    use super::{TerrainPatch, TerrainVertex};
    use crate::{identity_pose, pack_frame, Bounds, DrawKind, FrameMemory, Object, Surface, World};
    use genos_scene::{Floor, Scene, Vec3};

    #[test]
    fn terrain_survives_a_full_view_of_scenery() {
        const PROPS: usize = 9000;
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 1.,
            half_z: 1.,
            color: [1.; 3],
        }));
        let floor = world.objects[0].clone();
        world.objects = vec![floor; PROPS];
        let slot = world.surfaces.len();
        world.surfaces.push(Surface::default());
        let corners = [[0., 0., 0.1], [0., 0., 0.9], [0.5, 0., 0.1]]
            .map(|p| TerrainVertex::regional(p, [0., 1., 0.], [1.; 3], [-1.; 2]));
        let terrain = Object {
            hidden: false,
            affects_light: false,
            bounds: Bounds { center: [0., 0., 0.5], half: [0.5; 3] },
            kind: DrawKind::Terrain {
                patch: TerrainPatch::new(corners.to_vec()),
                surface: slot,
                blend: 0.,
            },
        };
        world.objects.push(terrain.clone());
        world.objects.push(Object { hidden: true, ..terrain });
        let mut memory = FrameMemory::default();
        let frame = pack_frame(&world, &identity_pose(), [0.; 3], &mut memory);
        assert!(frame.draw_object.contains(&PROPS));
        assert!(!frame.draw_object.contains(&(PROPS + 1)));
        assert_eq!(frame.draw_object.len(), PROPS + 1);
    }
}
