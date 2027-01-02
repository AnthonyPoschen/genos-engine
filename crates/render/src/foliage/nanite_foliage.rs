//! Nanite Foliage Assemblies (`128v/128t` triangle clusters), 4-bone rigid-body
//! Skeletal Dynamic Wind (zero WPO), and distant 4x4x4 Nanite Voxel bricks.

pub(crate) mod impostor;
pub(crate) mod reduced;
pub(crate) mod visibility;
use genos_math::floor_i32;

use crate::foliage::plants::PlantWind;
use crate::nanite_raster::{voxelize_with_samples, VoxelBrick};
use crate::nanite_scene::build_runtime_clusters;
use crate::nanite_vis::{GpuClusterRecord, INVALID_GPU_ID};
use crate::world::identity_pose;
use crate::NaniteClusterVertex;

/// Number of phase-bucketed skeletal wind chains in the shared wind bone table.
pub const WIND_PHASE_BUCKETS: usize = 16;

/// Number of bottom-up rigid-body bones per skeletal wind chain (root -> tip).
pub const WIND_BONES_PER_CHAIN: usize = 4;

/// Total bone matrices in the shared wind table (`16 * 4 = 64` matrices = 4 KB).
pub const WIND_BONE_TABLE_LEN: usize = WIND_PHASE_BUCKETS * WIND_BONES_PER_CHAIN;

/// Instance transform flag bit 0: disable backface culling / enable two-sided foliage shading.
pub const NANITE_INST_FLAG_TWO_SIDED: u32 = 1;

/// Instance transform flag bit 1: apply 2-bone mat4 skeletal wind blend from `BoneMatrices[]`.
pub const NANITE_INST_FLAG_WIND_MAT4: u32 = 2;

/// Cached per-species Nanite foliage representation: skeletal-weighted `128v/128t`
/// triangle clusters for near/mid distances plus a 4x4x4 [`VoxelBrick`] for distant crowns.
#[derive(Clone, Debug)]
pub struct CachedFoliageMesh {
    pub clusters: Vec<GpuClusterRecord>,
    pub vertices: Vec<NaniteClusterVertex>,
    pub indices: Vec<u32>,
    pub voxel_brick: VoxelBrick,
    pub voxel_cluster: GpuClusterRecord,
    /// Linear reflectance and sky visibility, in voxel mask order.
    pub voxel_surface: Box<[u32; 64]>,
    pub avg_color: [f32; 3],
}

impl CachedFoliageMesh {
    pub(crate) fn with_visibility(mut self) -> Self {
        self.indices = visibility::pack(&mut self.clusters, &self.vertices, &self.indices);
        self
    }
}

/// Build `128v/128t` Nanite foliage clusters with 4-bone bottom-up skeletal wind weights
/// packed into `NaniteClusterVertex.color_skin`, plus a distant 4x4x4 [`VoxelBrick`].
#[must_use]
pub fn build_foliage_clusters(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    colors: &[[f32; 3]],
    material_id: u32,
) -> CachedFoliageMesh {
    let uv = super::blade::coordinates(positions, colors);
    with_coordinates(positions, positions, normals, colors, &uv, material_id)
}

// A broad leaf and a tessellated twig should contribute by area, independent
// of the number of triangles used to model them.
fn accumulate_tint(
    volume: &mut [[f32; 4]; 64],
    colors: &[[f32; 3]],
    tri: [u32; 3],
    mut cells: u64,
    area: f32,
) {
    if cells == 0 || area <= 0. {
        return;
    }
    let weight = area / f32::from(u8::try_from(cells.count_ones()).unwrap_or(1));
    let mut sample = [0.; 3];
    for index in tri {
        let Some(color) = colors.get(usize::try_from(index).unwrap_or(usize::MAX)) else { return };
        for k in 0..3 {
            sample[k] += color[k] * (weight / 3.);
        }
    }
    while cells != 0 {
        let cell = &mut volume[usize::try_from(cells.trailing_zeros()).unwrap_or(0)];
        for k in 0..3 {
            cell[k] += sample[k];
        }
        cell[3] += weight;
        cells &= cells - 1;
    }
}

fn mean_albedo(colors: &[[f32; 3]]) -> [f32; 3] {
    if colors.is_empty() {
        [0.25, 0.45, 0.15]
    } else {
        let mut sum = [0.0_f64; 3];
        for c in colors {
            sum[0] += f64::from(c[0]);
            sum[1] += f64::from(c[1]);
            sum[2] += f64::from(c[2]);
        }
        let inv = 1.0 / f64::from(u32::try_from(colors.len()).unwrap_or(1).max(1));
        [
            genos_math::f32_from_f64(sum[0] * inv).clamp(0.0, 1.0),
            genos_math::f32_from_f64(sum[1] * inv).clamp(0.0, 1.0),
            genos_math::f32_from_f64(sum[2] * inv).clamp(0.0, 1.0),
        ]
    }
}

fn with_coordinates(
    source_positions: &[[f32; 3]],
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    colors: &[[f32; 3]],
    uv: &[[f32; 2]],
    material_id: u32,
) -> CachedFoliageMesh {
    if positions.is_empty() {
        return CachedFoliageMesh {
            clusters: Vec::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
            voxel_brick: VoxelBrick {
                mask: 0,
                min: [0.0; 3],
                extent: 0.0,
                normal_packed: [0, 127, 0],
                flags: 0,
                material_id,
                bone_index: 0,
                cluster_slot: 0,
                reserved: 0,
            },
            voxel_cluster: empty_voxel_cluster(material_id),
            voxel_surface: Box::new([0; 64]),
            avg_color: [0.25, 0.45, 0.15],
        };
    }

    let (mut clusters, mut vertices, indices) =
        build_runtime_clusters(positions, normals, uv, colors, &[], material_id, 0);

    // Foliage is two-sided: disable cluster backface cone culling.
    for rec in &mut clusters {
        rec.cone_axis_cutoff[3] = 1.0;
    }

    let cover = super::blade::Cover::new(source_positions);
    prepare_blades(source_positions, &mut vertices, &cover);

    // Build distant 4x4x4 voxel brick & average canopy albedo.
    let seq_indices: Vec<u32> = (0..positions.len())
        .map(|i| u32::try_from(i).unwrap_or(0))
        .collect();
    let mut volume = [[0_f32; 4]; 64];
    let voxel_brick = voxelize_with_samples(positions, &seq_indices, material_id, 0, |tri, cells, area| {
        accumulate_tint(&mut volume, colors, tri, cells, area);
    });

    let avg_color = mean_albedo(colors);
    let voxel_surface = std::array::from_fn(|i| {
        let id = u32::try_from(i).unwrap_or(0);
        let (x, y, z) = (id & 3, (id >> 2) & 3, id >> 4);
        if !voxel_brick.is_occupied(x, y, z) {
            return 0;
        }
        let [x, y, z] = voxel_brick.cell_center(x, y, z);
        let ceiling = y + voxel_brick.extent * 0.125;
        let sky = cover.visibility(genos_math::Vec3::new(x, ceiling, z));
        let [red, green, blue, weight] = volume[i];
        let [red, green, blue] = if weight > 0. {
            [red / weight, green / weight, blue / weight]
        } else {
            avg_color
        };
        pack_unorm4x8([red, green, blue, sky])
    });
    let half_ext = voxel_brick.extent * 0.5;
    let center = [
        voxel_brick.min[0] + half_ext,
        voxel_brick.min[1] + half_ext,
        voxel_brick.min[2] + half_ext,
    ];
    let radius = (half_ext * 1.732_050_8).max(1.0e-4);
    let n = voxel_brick.decoded_normal();
    let sphere = [center[0], center[1], center[2], radius];
    let voxel_cluster = GpuClusterRecord {
        bounds_center_radius: sphere,
        self_group_bounds_center_radius: sphere,
        parent_bounds_center_radius: sphere,
        cone_apex_self_error: [center[0], center[1], center[2], 0.0],
        cone_axis_cutoff: [n[0], n[1], n[2], 1.0],
        parent_error: 1.0e32,
        page_id: 0,
        child_group_id: INVALID_GPU_ID,
        material_id,
        vertex_offset: 0,
        index_offset: 0,
        tri_and_vert_count: 0,
        asset_and_mip: 0,
    };

    CachedFoliageMesh {
        clusters,
        vertices,
        indices,
        voxel_brick,
        voxel_cluster,
        voxel_surface: Box::new(voxel_surface),
        avg_color,
    }
}

/// Build the 64-matrix (`16` phase buckets × `4` bones) rigid-body skeletal wind table.
///
/// Bone 0 is always the rigid root anchor (`identity_pose`). Bones 1..=3 form a
/// bottom-up hierarchical rigid-body rotation chain around vertical joint pivots
/// (`y = 0.25, 0.55, 0.80`). When `wind.strength <= 0.0`, every bone is identity.
#[must_use]
pub(crate) fn build_wind_bone_palettes(wind: PlantWind) -> Vec<[f32; 16]> {
    let mut out = Vec::with_capacity(WIND_BONE_TABLE_LEN);
    if wind.strength <= 0.0 || !wind.strength.is_finite() {
        out.resize(WIND_BONE_TABLE_LEN, identity_pose());
        return out;
    }

    let pivots = [0.25_f32, 0.55, 0.80];
    // Stiffen the lower stem while retaining the total tip rotation.
    let weights = [0.14_f32, 0.63, 0.78];

    for bucket in 0..WIND_PHASE_BUCKETS {
        let bucket_f = f32::from(u8::try_from(bucket).unwrap_or(0));
        let phi = bucket_f * (core::f32::consts::TAU / 16.0);
        let (phase_sin, phase_cos) = phi.sin_cos();
        let wave = phase_sin * wind.wave.1 - phase_cos * wind.wave.0;
        let ripple = phase_sin * wind.ripple.1 + phase_cos * wind.ripple.0;
        let [x, z] = wind.direction;
        let along = 0.07 + 0.09 * wave + 0.02 * ripple;
        let across = 0.04 * ripple;
        let ang_x = wind.strength * (along * z + across * x);
        let ang_z = -wind.strength * (along * x - across * z);

        // Bone 0: rigid root.
        let mut chain = identity_pose();
        out.push(chain);

        // Bones 1..=3: bottom-up rigid-body joint rotations around each local pivot.
        for k in 0..3 {
            let delta = pivot_rotation_xz(pivots[k], ang_x * weights[k], ang_z * weights[k]);
            chain = mul_mat4(chain, delta);
            out.push(chain);
        }
    }

    out
}

/// Append one transform per phase, adjacent bone pair and UNORM8 weight.
/// The first 64 matrices remain the source for voxel motion and culling.
pub(crate) fn append_wind_blends(bones: &mut Vec<[f32; 16]>) {
    debug_assert_eq!(bones.len(), WIND_BONE_TABLE_LEN);
    bones.reserve(WIND_PHASE_BUCKETS * (WIND_BONES_PER_CHAIN - 1) * 256);
    for phase in 0..WIND_PHASE_BUCKETS {
        for segment in 0..WIND_BONES_PER_CHAIN - 1 {
            let base = phase * WIND_BONES_PER_CHAIN + segment;
            let (lower, upper) = (bones[base], bones[base + 1]);
            for weight in 0..=u8::MAX {
                let a = f32::from(u8::MAX - weight) / 255.;
                let b = f32::from(weight) / 255.;
                bones.push(std::array::from_fn(|i| lower[i] * a + upper[i] * b));
            }
        }
    }
}

/// Map a plant root position and yaw to its starting bone index (`0, 4, 8, ..., 60`)
/// in the shared [`build_wind_bone_palettes`] table.
#[must_use]
pub fn wind_bucket_base(root: [f32; 3], cos_yaw: f32, sin_yaw: f32) -> u32 {
    let yaw = sin_yaw.atan2(cos_yaw);
    let phase = (0.21 * root[0] + 0.12 * root[2] + 0.35 * yaw).rem_euclid(core::f32::consts::TAU);
    let bucket_f = phase * (16.0 / core::f32::consts::TAU);
    let bucket = floor_i32(f64::from(bucket_f)).rem_euclid(16);
    u32::try_from(bucket).unwrap_or(0).saturating_mul(4)
}

/// Column-major 4x4 placement matrix matching `strands.glsl`'s `(cos, sin)` yaw and height scale.
#[must_use]
pub fn plant_model_matrix(root: [f32; 3], height: f32, cos_yaw: f32, sin_yaw: f32) -> [f32; 16] {
    [
        cos_yaw * height,
        0.0,
        sin_yaw * height,
        0.0,
        0.0,
        height,
        0.0,
        0.0,
        -sin_yaw * height,
        0.0,
        cos_yaw * height,
        0.0,
        root[0],
        root[1],
        root[2],
        1.0,
    ]
}

/// Multiply two column-major 4x4 matrices (`a * b`).
#[must_use]
pub fn mul_mat4(a: [f32; 16], b: [f32; 16]) -> [f32; 16] {
    let mut out = [0.0_f32; 16];
    for col in 0..4 {
        let cb = col * 4;
        for row in 0..4 {
            out[cb + row] = a[row] * b[cb]
                + a[4 + row] * b[cb + 1]
                + a[8 + row] * b[cb + 2]
                + a[12 + row] * b[cb + 3];
        }
    }
    out
}

fn pivot_rotation_xz(pivot_y: f32, ang_x: f32, ang_z: f32) -> [f32; 16] {
    let (sx, cx) = ang_x.sin_cos();
    let (sz, cz) = ang_z.sin_cos();
    // R = Rz(ang_z) * Rx(ang_x)
    let r00 = cz;
    let r01 = -sz * cx;
    let r02 = sz * sx;
    let r10 = sz;
    let r11 = cz * cx;
    let r12 = -cz * sx;
    let r20 = 0.0;
    let r21 = sx;
    let r22 = cx;
    // T(0, pivot_y, 0) * R * T(0, -pivot_y, 0) => translation = (0, pivot_y, 0) - R * (0, pivot_y, 0)
    let tx = -r01 * pivot_y;
    let ty = pivot_y - r11 * pivot_y;
    let tz = -r21 * pivot_y;
    [
        r00, r10, r20, 0.0,
        r01, r11, r21, 0.0,
        r02, r12, r22, 0.0,
        tx, ty, tz, 1.0,
    ]
}

fn pack_unorm4x8(v: [f32; 4]) -> u32 {
    let q = |x: f32| -> u32 {
        let i = floor_i32(f64::from(x.clamp(0.0, 1.0) * 255.0 + 0.5)).clamp(0, 255);
        u32::try_from(i).unwrap_or(0)
    };
    q(v[0]) | (q(v[1]) << 8) | (q(v[2]) << 16) | (q(v[3]) << 24)
}

fn empty_voxel_cluster(material_id: u32) -> GpuClusterRecord {
    GpuClusterRecord {
        bounds_center_radius: [0.0, 0.5, 0.0, 0.5],
        self_group_bounds_center_radius: [0.0, 0.5, 0.0, 0.5],
        parent_bounds_center_radius: [0.0, 0.5, 0.0, 0.5],
        cone_apex_self_error: [0.0; 4],
        cone_axis_cutoff: [0.0, 1.0, 0.0, 1.0],
        parent_error: 1.0e32,
        page_id: 0,
        child_group_id: INVALID_GPU_ID,
        material_id,
        vertex_offset: 0,
        index_offset: 0,
        tri_and_vert_count: 0,
        asset_and_mip: 0,
    }
}

fn prepare_blades(
    positions: &[[f32; 3]],
    vertices: &mut [NaniteClusterVertex],
    cover: &super::blade::Cover,
) {
    // Determine local vertical bounds for bottom-up 4-bone skeletal wind weights.
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for p in positions {
        min_y = min_y.min(p[1]);
        max_y = max_y.max(p[1]);
    }
    let inv_span = 1.0 / (max_y - min_y).max(1.0e-4);

    for v in vertices {
        let pos = genos_math::Vec3::new(v.pos_u[0], v.pos_u[1], v.pos_u[2]);
        let sky = pack_unorm4x8([0., 0., 0., cover.visibility(pos)]);
        v.color_skin[0] = (v.color_skin[0] & 0x00ff_ffff) | sky;
        let h = ((v.pos_u[1] - min_y) * inv_span).clamp(0.0, 1.0);
        let scaled = h * 3.0;
        let seg = floor_i32(f64::from(scaled)).clamp(0, 2);
        let seg_u32 = u32::try_from(seg).unwrap_or(0);
        let seg_f = f32::from(u8::try_from(seg_u32).unwrap_or(0));
        let frac = (scaled - seg_f).clamp(0.0, 1.0);
        let j0 = seg_u32;
        let j1 = seg_u32 + 1;
        let w0 = 1.0 - frac;
        let w1 = frac;
        v.color_skin[1] = j0 | (j1 << 16);
        v.color_skin[2] = 0;
        v.color_skin[3] = pack_unorm4x8([w0, w1, 0.0, 0.0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distant_crown_keeps_colour_variation_within_a_row() {
        let leaves = [
            [0., 0., 0.], [0.1, 0., 0.], [0., 0., 0.1],
            [1., 0., 0.], [0.9, 0., 0.], [1., 0., 0.1],
        ];
        let colors = [[0.8, 0.1, 0.]; 3].into_iter().chain([[0., 0.6, 0.2]; 3]).collect::<Vec<_>>();
        let mesh = super::build_foliage_clusters(&leaves, &[[0., 1., 0.]; 6], &colors, 0);
        let left = mesh.voxel_surface[0].to_le_bytes();
        let right = mesh.voxel_surface[3].to_le_bytes();
        assert!(left[0] > 200 && left[1] < 30);
        assert!(right[1] > 150 && right[0] == 0);
        assert_eq!(&mesh.voxel_surface[1..3], &[0, 0]);
    }

    #[test]
    fn grass_reuses_three_templates_and_keeps_each_surviving_tip() {
        let Some(mesh) = crate::foliage::bundle_preview("grass:dense:2") else {
            panic!("missing dense grass fixture");
        };
        let points = &mesh.vertices;
        let full = build_foliage_clusters(points, &mesh.normals, &mesh.colors, 0);
        let tips = |mesh: &CachedFoliageMesh| {
            mesh.vertices
                .iter()
                .filter(|v| v.pos_u[1] > 0.)
                .map(|v| (v.pos_u.map(f32::to_bits), (v.normal_v[3].to_bits(), v.color_skin)))
                .collect::<std::collections::HashMap<_, _>>()
        };
        let source = tips(&full);
        assert_eq!(source.len() * 3, points.len());
        for crown in points.chunks_exact(21) {
            let bands = crown.chunks_exact(3).map(|tri| {
                let [x, y, z] = tri[2];
                source[&[x, y, z, 0.].map(f32::to_bits)].0
            });
            assert_eq!(bands.collect::<std::collections::HashSet<_>>().len(), 3);
        }
        for (far, retained) in [(false, 3), (true, 1)] {
            let lower = reduced::infill(points, &mesh.normals, &mesh.colors, far);
            let visible = tips(&lower);
            assert_eq!(visible.len(), retained * points.len() / 21);
            for (point, detail) in visible {
                assert_eq!(source.get(&point), Some(&detail));
            }
        }
    }

    #[test]
    fn foliage_clusters_assign_bottom_up_skeletal_wind_weights_and_voxel_brick() {
        let pos = vec![
            [-0.2, 0.0, 0.0],
            [0.2, 0.0, 0.0],
            [0.0, 1.0, 0.0],
        ];
        let nrm = vec![[0.0, 0.0, 1.0]; 3];
        let col = vec![[0.1, 0.6, 0.15]; 3];
        let cached = build_foliage_clusters(&pos, &nrm, &col, 0);
        assert_eq!(cached.clusters.len(), 1);
        assert_eq!(cached.vertices.len(), 3);
        assert!(cached.voxel_brick.occupied_count() > 0);
        // Root vertices have bone 0 weight 255, tip vertex has bone 3 weight 255.
        for v in &cached.vertices {
            let j0 = v.color_skin[1] & 0xFFFF;
            let j1 = v.color_skin[1] >> 16;
            let w0 = v.color_skin[3] & 0xFF;
            let w1 = (v.color_skin[3] >> 8) & 0xFF;
            if v.pos_u[1] < 0.01 {
                assert_eq!((j0, j1), (0, 1));
                assert_eq!(w0, 255);
                assert_eq!(w1, 0);
            } else {
                assert_eq!((j0, j1), (2, 3));
                assert_eq!(w0, 0);
                assert_eq!(w1, 255);
            }
        }
    }

    #[test]
    fn shared_wind_keeps_two_bone_positions_and_normals() {
        use genos_math::{Mat4, Vec3};

        let chain = build_wind_bone_palettes(PlantWind {
            strength: 1.,
            direction: [0.6, -0.8],
            wave: (0.6, 0.8),
            ripple: (0.8, -0.6),
        });
        let mut palette = chain.clone();
        append_wind_blends(&mut palette);
        assert_eq!(&palette[..WIND_BONE_TABLE_LEN], chain);
        let p = Vec3::new(0.31, 0.94, -0.17);
        let n = Vec3::new(-0.48, 0.6, 0.64);
        for (phase, bones) in chain.chunks_exact(WIND_BONES_PER_CHAIN).enumerate() {
            for (joint, pair) in bones.windows(2).enumerate() {
                let lo = Mat4::from_cols(pair[0]);
                let hi = Mat4::from_cols(pair[1]);
                for weight in 0..=u8::MAX {
                    let t = f32::from(weight) / 255.;
                    let position = lo.transform_point(p).lerp(hi.transform_point(p), t);
                    let normal = lo.transform_vector(n).lerp(hi.transform_vector(n), t);
                    let slot = 64 + (phase * 3 + joint) * 256 + usize::from(weight);
                    let sway = Mat4::from_cols(palette[slot]);
                    assert!((sway.transform_point(p) - position).length() < 1e-6, "position {slot}");
                    assert!((sway.transform_vector(n) - normal).length() < 1e-6, "normal {slot}");
                }
            }
        }
    }

    #[test]
    fn wind_bone_palettes_are_identity_at_zero_and_sway_at_nonzero() {
        let calm = build_wind_bone_palettes(PlantWind::default());
        assert_eq!(calm.len(), WIND_BONE_TABLE_LEN);
        for m in &calm {
            assert_eq!(*m, identity_pose());
        }
        let breezy = build_wind_bone_palettes(PlantWind {
            strength: 0.8,
            direction: [1., 0.],
            wave: (0.6, 0.8),
            ripple: (0.3, 0.95),
        });
        assert_eq!(breezy.len(), WIND_BONE_TABLE_LEN);
        // Root bone (index 0 of every chain) stays rigid identity.
        for b in 0..WIND_PHASE_BUCKETS {
            assert_eq!(breezy[b * 4], identity_pose());
        }
        // Tip bones deviate from identity.
        assert!(breezy.iter().skip(3).step_by(4).any(|m| *m != identity_pose()));
    }
}
