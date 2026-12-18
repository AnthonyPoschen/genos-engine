//! One immutable mesh per species variant. Compact the placements for the current
//! frustum into binding 8, which already carries other foliage data.
use super::{identity_pose, BoneDualQuat, Bounds, DrawKind, Object, Surface, Vec3, World};
use crate::world::in_view;

#[derive(Clone, Copy, Debug)]
pub struct Plant {
    pub root: Vec3,
    pub height: f32,
    pub yaw: f32,
}

#[derive(Clone, Debug)]
pub(crate) struct Placement {
    pub(crate) bounds: Bounds,
    pub(super) record: BoneDualQuat,
}

impl World {
    /// Add one static, upright, vertex-coloured mesh in unit-height local space.
    /// Each variant owns its surface slot. Restore the surface mark when removing it.
    /// Main raster passes only, like grass this does not supply GI casters.
    ///
    /// # Errors
    /// Rejects incomplete triangle streams, invalid scales or transforms and batches
    /// outside the 16-bit placement range.
    pub fn add_plants(
        &mut self,
        vertices: Vec<[f32; 3]>,
        normals: Vec<[f32; 3]>,
        colors: Vec<[f32; 3]>,
        plants: &[Plant],
    ) -> Result<usize, String> {
        if vertices.is_empty()
            || !vertices.len().is_multiple_of(3)
            || vertices.len() != normals.len()
            || vertices.len() != colors.len()
            || plants.is_empty()
            || plants.len() > usize::from(u16::MAX)
        {
            return Err("expected coloured plant triangles and 1..65535 placements".into());
        }
        let mut radius = 0.0_f32;
        let mut bottom = f32::MAX;
        let mut top = f32::MIN;
        for &[x, y, z] in &vertices {
            radius = radius.max(x.hypot(z));
            bottom = bottom.min(y);
            top = top.max(y);
        }
        let mut low = [f32::MAX; 3];
        let mut high = [f32::MIN; 3];
        let mut placements = Vec::with_capacity(plants.len());
        for &Plant { root, height, yaw } in plants {
            if height <= 0.
                || ![root.x, root.y, root.z, height, yaw]
                    .into_iter()
                    .all(f32::is_finite)
            {
                return Err("expected finite plant transform with positive height".into());
            }
            let (sin, cos) = yaw.sin_cos();
            let bounds = Bounds {
                center: [root.x, root.y + height * f32::midpoint(bottom, top), root.z],
                half: [
                    radius * height,
                    height * (top - bottom) * 0.5,
                    radius * height,
                ],
            };
            for k in 0..3 {
                low[k] = low[k].min(bounds.center[k] - bounds.half[k]);
                high[k] = high[k].max(bounds.center[k] + bounds.half[k]);
            }
            placements.push(Placement {
                bounds,
                record: BoneDualQuat {
                    real: [root.x, root.y, root.z, height],
                    dual: [cos, sin, 0., 0.],
                },
            });
        }
        let slot = self.surfaces.len();
        self.surfaces.push(Surface {
            two_sided: true,
            roughness: 0.9,
            ..Surface::default()
        });
        self.plants.insert(slot, placements);
        let index = self.objects.len();
        self.objects.push(Object {
            hidden: false,
            affects_light: false,
            bounds: Bounds {
                center: std::array::from_fn(|i| f32::midpoint(low[i], high[i])),
                half: std::array::from_fn(|i| (high[i] - low[i]) * 0.5),
            },
            kind: DrawKind::Mesh {
                vertices,
                normals,
                colors,
                texcoords: Vec::new(),
                pose: identity_pose(),
                color: [1.; 3],
                emission: [0.; 3],
                surface: Some(slot),
            },
        });
        Ok(index)
    }
}

pub(crate) fn append_visible(
    placements: &[Placement],
    vp: Option<&[f32; 16]>,
    records: &mut Vec<BoneDualQuat>,
) -> (u32, u32) {
    let first = records.len();
    records.extend(
        placements
            .iter()
            .filter(|p| vp.is_none_or(|matrix| in_view(matrix, p.bounds)))
            .map(|p| p.record),
    );
    (
        u32::try_from(first).unwrap_or_default(),
        u32::try_from(records.len() - first).unwrap_or_default(),
    )
}
