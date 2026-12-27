use crate::{Bounds, nanite_vis::GpuInstanceTransform};

impl GpuInstanceTransform {
    // Rigid terrain never uses the dynamic skin sphere slots. Pack positive
    // half extents and a bound on the mesh pivot offset as bfloat16 values.
    // Round up so quantization can only keep additional placements.
    pub(crate) fn with_terrain_bounds(mut self, bounds: Bounds) -> Self {
        fn upper(value: f32) -> u32 {
            value.to_bits().saturating_add(0xffff) >> 16
        }
        let offset = (0..3)
            .map(|i| (bounds.center[i] - self.col3[i]).abs())
            .sum::<f32>();
        let [x, y, z] = bounds.half.map(upper);
        self.meta[2] = x | (y << 16);
        self.meta[3] = z | (upper(offset) << 16);
        self.col1[3] = f32::from_bits(self.col1[3].to_bits() | (64 << 16));
        self
    }
}

use super::{
    DrawKind, NANITE_INST_FLAG_STAT_TRACKED, ShapeSubmission, World, push_slice_candidates,
};

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct FixedTerrainInstance {
    transform: GpuInstanceTransform,
    // Match distant_rigid's tracking threshold without loading Object.
    center_range: [f32; 4],
}

impl FixedTerrainInstance {
    pub(crate) fn new(world: &World, index: usize) -> Self {
        let object = &world.objects[index];
        let DrawKind::Mesh { pose, .. } = &object.kind else {
            return Self::default();
        };
        let Some(bounds) = world.fixed_scenery[index] else {
            return Self::default();
        };
        let transform =
            GpuInstanceTransform::from_matrix(*pose, 0, false).with_terrain_bounds(bounds);
        let [x, y, z] = object.bounds.center;
        let radius = object.bounds.half.iter().copied().fold(0.0_f32, f32::max);
        Self {
            transform,
            center_range: [x, y, z, (radius * 4.0).max(32.0)],
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Copies {
    pub start: usize,
    pub end: usize,
    pub track: bool,
}

impl ShapeSubmission {
    // Expand the selected spatial groups straight into the upload buffers.
    // No per-placement ShapeSubmission or object access in this loop.
    pub(super) fn append_copies(
        self,
        world: &World,
        indices: &[usize],
        eye: [f32; 3],
        relative_z: f32,
        instances: &mut Vec<GpuInstanceTransform>,
        candidates: &mut Vec<[u32; 2]>,
    ) -> usize {
        let placements = &world.scenery_index().instances;
        let mut tracked = 0;
        for &index in &indices[self.copies.start..self.copies.end] {
            let placement = &placements[index];
            let mut transform = placement.transform.with_material(self.mat_idx, 0);
            let mut flags = transform.col1[3].to_bits() | (u32::from(self.two_sided) << 16);
            if self.copies.track
                && (0..3)
                    .any(|i| (placement.center_range[i] - eye[i]).abs() > placement.center_range[3])
            {
                tracked += 1;
                flags |= NANITE_INST_FLAG_STAT_TRACKED << 16;
            }
            transform.col1[3] = f32::from_bits(flags);
            transform.col2[3] = f32::from_bits(self.object_id);
            if relative_z != 0.0 {
                for (axis, origin) in eye.iter().enumerate() {
                    transform.col3[axis] -= origin;
                }
            }
            let inst_idx = u32::try_from(instances.len()).unwrap_or(0);
            instances.push(transform);
            push_slice_candidates(candidates, inst_idx, self.slice);
        }
        tracked
    }
}

#[test]
fn moving_a_copy_or_changing_its_material_invalidates_depth_history() {
    let mut copies = [GpuInstanceTransform::default(); 4];
    let initial = super::compute_instances_hash(&copies, &[]);
    copies[2].col3[2] = -5.;
    let moved = super::compute_instances_hash(&copies, &[]);
    assert_ne!(initial, moved);
    copies[2].meta[0] = 3;
    assert_ne!(moved, super::compute_instances_hash(&copies, &[]));
    copies[2].meta[0] = 0;
    copies.swap(0, 2);
    assert_ne!(moved, super::compute_instances_hash(&copies, &[]));
}
