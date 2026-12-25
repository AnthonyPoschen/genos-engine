//! Phase 3 integration tests: GPU Cluster DAG traversal, Visibility Buffer,
//! 1x1 compute shade binning, residency fallback, planted mutations, and
//! cluster size benchmark (`64v/64t` vs `64v/128t` vs `128v/128t`).

use std::collections::{HashMap, HashSet};

use genos_cook::build_cluster_dag;
use genos_load::{
    ClusterDag, GltfMesh, Primitive, LIMITS_128_128, LIMITS_64_128, LIMITS_64_64,
};
use genos_math::{floor_i32, Mat4, Vec3};
use genos_render::gpu_scene::{GpuInstanceRecord, PipelineBin, WORLD_CELL_SIZE_M};
use genos_render::nanite_raster::{
    CLUSTER_MESH_SPV, CLUSTER_SW_RASTER_SPV, CLUSTER_TASK_SPV,
};
use genos_render::nanite_vis::{
    pack_gbuffer_words, pack_vis, perspective_barycentrics, render_vis_cpu_reference, unpack_vis,
    ClusterSizeBenchmark, GbufferPixelWords, GpuClusterRecord, GpuInstanceTransform,
    GpuVisibleCluster, NaniteMaterialDesc, VisBuffer, VisCamera, VisCullOptions, VisViewMode,
    CLUSTER_CULL_SPV, INVALID_GPU_ID, NANITE_DEPTH_RESOLVE_FRAG_SPV, NANITE_DEPTH_RESOLVE_VERT_SPV,
    NANITE_VIS_TO_HIZ_SPV, SCENE_HIZ_SPV, VIS_CLASSIFY_SPV, VIS_HW_FRAG_SPV, VIS_HW_VERT_SPV,
    VIS_SHADE_SPV,
};
use genos_render::reversed_z::{perspective_reversed_z, DEFAULT_NEAR_PLANE_M};

fn look_at_rh(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
    let f = (target - eye).normalize();
    let s = f.cross(up).normalize();
    let u = s.cross(f);
    Mat4::from_cols([
        s.x,
        u.x,
        -f.x,
        0.0,
        s.y,
        u.y,
        -f.y,
        0.0,
        s.z,
        u.z,
        -f.z,
        0.0,
        -s.dot(eye),
        -u.dot(eye),
        f.dot(eye),
        1.0,
    ])
}

fn make_vis_camera(
    eye: Vec3,
    target: Vec3,
    width: u32,
    height: u32,
    lod_error_px: f32,
) -> VisCamera {
    let fov_y = 60.0_f32.to_radians();
    let aspect = f32::from(u16::try_from(width).unwrap_or(1))
        / f32::from(u16::try_from(height).unwrap_or(1));
    let proj = Mat4::from_cols(perspective_reversed_z(fov_y, aspect, DEFAULT_NEAR_PLANE_M));
    let view = look_at_rh(eye, target, Vec3::new(0.0, 1.0, 0.0));
    let vp = proj * view;
    VisCamera {
        view_proj: vp.cols,
        cam_pos: [eye.x, eye.y, eye.z],
        width,
        height,
        tan_half_fov_y: (fov_y * 0.5).tan(),
        near: DEFAULT_NEAR_PLANE_M,
        lod_error_px,
        sw_raster_tri_px: 16.0,
        instance_scale: 1.0,
        scope_ppd: 1.0,
    }
}

fn make_uv_sphere_prim(
    center: [f32; 3],
    radius: f32,
    rings: u16,
    sectors: u16,
    material: Option<usize>,
) -> Primitive {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut texcoords = Vec::new();
    let mut indices = Vec::new();

    for r in 0..=rings {
        let v = f32::from(r) / f32::from(rings);
        let theta = v * core::f32::consts::PI;
        let (sin_t, cos_t) = theta.sin_cos();
        for s in 0..=sectors {
            let u = f32::from(s) / f32::from(sectors);
            let phi = u * core::f32::consts::TAU;
            let (sin_p, cos_p) = phi.sin_cos();
            let nx = sin_t * cos_p;
            let ny = cos_t;
            let nz = sin_t * sin_p;
            positions.push([
                center[0] + radius * nx,
                center[1] + radius * ny,
                center[2] + radius * nz,
            ]);
            normals.push([nx, ny, nz]);
            texcoords.push([u, v]);
        }
    }

    let stride = u32::from(sectors) + 1;
    for r in 0..u32::from(rings) {
        for s in 0..u32::from(sectors) {
            let i0 = r * stride + s;
            let i1 = i0 + 1;
            let i2 = (r + 1) * stride + s;
            let i3 = i2 + 1;
            if r > 0 {
                indices.extend_from_slice(&[i0, i1, i2]);
            }
            if r + 1 < u32::from(rings) {
                indices.extend_from_slice(&[i1, i3, i2]);
            }
        }
    }

    Primitive {
        positions,
        normals,
        texcoords,
        indices,
        material,
        ..Primitive::default()
    }
}

fn make_sphere_mesh(rings: u16, sectors: u16) -> GltfMesh {
    GltfMesh {
        name: Some("uv_sphere".to_string()),
        primitives: vec![make_uv_sphere_prim([0.0, 0.0, 0.0], 1.5, rings, sectors, Some(0))],
    }
}

/// Interior silhouette mask: pixels that are covered AND whose 4-neighbors are covered
/// in the LOD0 reference visibility buffer.
fn interior_silhouette(lod0: &VisBuffer) -> Vec<(u32, u32)> {
    let mut interior = Vec::new();
    let w = lod0.width();
    let h = lod0.height();
    for y in 2..h.saturating_sub(2) {
        for x in 2..w.saturating_sub(2) {
            let covered = lod0.get(x, y) != 0
                && lod0.get(x - 1, y) != 0
                && lod0.get(x + 1, y) != 0
                && lod0.get(x, y - 1) != 0
                && lod0.get(x, y + 1) != 0
                && lod0.get(x - 2, y) != 0
                && lod0.get(x + 2, y) != 0
                && lod0.get(x, y - 2) != 0
                && lod0.get(x, y + 2) != 0;
            if covered {
                interior.push((x, y));
            }
        }
    }
    interior
}

fn count_holes(vis: &VisBuffer, interior: &[(u32, u32)]) -> usize {
    interior
        .iter()
        .filter(|&&(x, y)| vis.get(x, y) == 0)
        .count()
}

#[test]
fn all_five_phase3_shaders_compile_to_valid_spirv() {
    let magic = 0x0723_0203_u32.to_le_bytes();
    for (name, bytes) in [
        ("cluster_cull.comp", CLUSTER_CULL_SPV),
        ("vis_hw.vert", VIS_HW_VERT_SPV),
        ("vis_hw.frag", VIS_HW_FRAG_SPV),
        ("vis_classify.comp", VIS_CLASSIFY_SPV),
        ("vis_shade.comp", VIS_SHADE_SPV),
    ] {
        assert!(!bytes.is_empty(), "{name} SPIR-V must be non-empty");
        assert_eq!(bytes.len() % 4, 0, "{name} SPIR-V must be 4-byte aligned");
        assert_eq!(&bytes[..4], &magic, "{name} SPIR-V magic mismatch");
    }

    // Verify VisBuffer 64-bit packing and reversed-Z atomic-max depth resolve.
    assert!(unpack_vis(0).is_none());
    let packed = pack_vis(0.75, 42, 17);
    assert_eq!(unpack_vis(packed), Some((0.75, 42, 17)));

    let mut vb = VisBuffer::new(4, 4);
    assert!(vb.write_atomic_max(1, 2, 0.25, 10, 3));
    assert!(!vb.write_atomic_max(1, 2, 0.10, 11, 4));
    assert!(vb.write_atomic_max(1, 2, 0.80, 12, 5));
    assert_eq!(vb.decode(1, 2), Some((0.80, 12, 5)));
    assert_eq!(vb.overdraw_at(1, 2), 3);

    // Verify all VisViewMode labels.
    let modes = [
        VisViewMode::Lit,
        VisViewMode::Cluster,
        VisViewMode::DagLevel,
        VisViewMode::Overdraw,
        VisViewMode::HiZ,
        VisViewMode::VisBins,
    ];
    for mode in modes {
        assert_ne!(mode.label(), "");
    }
}

#[test]
fn silhouette_crack_test_mixed_dag_levels_zero_holes() {
    let mesh = make_sphere_mesh(24, 48);
    let dag = build_cluster_dag(&mesh, LIMITS_64_64);
    assert!(
        dag.clusters.iter().any(|c| c.mip_level > 0),
        "test sphere must produce multi-level DAG"
    );

    // Verify GpuClusterRecord packing on first cluster.
    assert_eq!(std::mem::size_of::<GpuClusterRecord>(), 112);
    if let Some(first) = dag.clusters.first() {
        let rec = GpuClusterRecord::from_header(first, 7, INVALID_GPU_ID);
        assert_eq!(rec.page_id, first.page_id);
        assert_eq!(rec.triangle_count(), u32::from(first.triangle_count));
        assert_eq!(rec.vertex_count(), u32::from(first.vertex_count));
        assert_eq!(
            rec.self_group_bounds_center_radius,
            [
                first.self_group_bounds.center[0],
                first.self_group_bounds.center[1],
                first.self_group_bounds.center[2],
                first.self_group_bounds.radius,
            ]
        );
    }

    let eye = Vec3::new(0.0, 0.2, 4.2);
    let target = Vec3::new(0.0, 0.0, 0.0);
    let cam_lod0 = make_vis_camera(eye, target, 160, 120, 0.0);
    let lod0 = render_vis_cpu_reference(&dag, &cam_lod0, &VisCullOptions::default());
    let interior = interior_silhouette(&lod0.vis_buffer);
    assert!(
        interior.len() > 500,
        "expected substantial LOD0 sphere silhouette, got {} pixels",
        interior.len()
    );

    // Test across realistic LOD error thresholds (up to 8 px) and verify mixed DAG levels
    // render with 0 background holes inside the LOD0 interior silhouette.
    let mut found_mixed = false;
    for err_px in [0.5_f32, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0] {
        let cam = make_vis_camera(eye, target, 160, 120, err_px);
        let out = render_vis_cpu_reference(&dag, &cam, &VisCullOptions::default());
        let holes = count_holes(&out.vis_buffer, &interior);
        assert_eq!(
            holes, 0,
            "mixed DAG level render at lod_error_px={err_px} had {holes} silhouette holes"
        );
        let mut mips = HashSet::new();
        for px in &out.shaded_pixels {
            if let Some(c) = dag.clusters.get(usize::try_from(px.cluster_id).unwrap_or(0)) {
                mips.insert(c.mip_level);
            }
        }
        if mips.len() >= 2 {
            found_mixed = true;
        }
    }
    assert!(
        found_mixed,
        "expected at least one lod_error_px threshold to render mixed DAG levels"
    );
}

struct DirectSample {
    depth: f32,
    cluster_slot: u32,
    tri_id: u32,
    world_pos: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
}

fn direct_rasterize(dag: &ClusterDag, cam: &VisCamera, visible_slots: &[u32]) -> HashMap<(u32, u32), DirectSample> {
    let mut map: HashMap<(u32, u32), DirectSample> = HashMap::new();
    let w_f = f32::from(u16::try_from(cam.width).unwrap_or(1));
    let h_f = f32::from(u16::try_from(cam.height).unwrap_or(1));
    let bound_x = i32::try_from(cam.width.saturating_sub(1)).unwrap_or(0);
    let bound_y = i32::try_from(cam.height.saturating_sub(1)).unwrap_or(0);

    for &slot in visible_slots {
        let Some(cluster) = dag.clusters.get(usize::try_from(slot).unwrap_or(0)) else {
            continue;
        };
        let Some(page) = dag.page(cluster.page_id) else {
            continue;
        };
        let vb = usize::try_from(cluster.vertex_offset).unwrap_or(0);
        let tb = usize::try_from(cluster.triangle_offset).unwrap_or(0);
        for tri in 0..usize::from(cluster.triangle_count) {
            let ib = (tb + tri) * 3;
            let i0 = vb + usize::try_from(page.indices[ib]).unwrap_or(0);
            let i1 = vb + usize::try_from(page.indices[ib + 1]).unwrap_or(0);
            let i2 = vb + usize::try_from(page.indices[ib + 2]).unwrap_or(0);
            let p0 = page.dequantize(page.positions_q[i0]);
            let p1 = page.dequantize(page.positions_q[i1]);
            let p2 = page.dequantize(page.positions_q[i2]);
            let n0 = page.normals[i0];
            let n1 = page.normals[i1];
            let n2 = page.normals[i2];
            let uv0 = page.uvs[i0];
            let uv1 = page.uvs[i1];
            let uv2 = page.uvs[i2];

            let c0 = mul_m4(&cam.view_proj, p0);
            let c1 = mul_m4(&cam.view_proj, p1);
            let c2 = mul_m4(&cam.view_proj, p2);
            if c0[3] <= 1.0e-6 || c1[3] <= 1.0e-6 || c2[3] <= 1.0e-6 {
                continue;
            }
            let s0 = [(c0[0] / c0[3] * 0.5 + 0.5) * w_f, (c0[1] / c0[3] * 0.5 + 0.5) * h_f];
            let s1 = [(c1[0] / c1[3] * 0.5 + 0.5) * w_f, (c1[1] / c1[3] * 0.5 + 0.5) * h_f];
            let s2 = [(c2[0] / c2[3] * 0.5 + 0.5) * w_f, (c2[1] / c2[3] * 0.5 + 0.5) * h_f];
            let area = (s1[0] - s0[0]) * (s2[1] - s0[1]) - (s2[0] - s0[0]) * (s1[1] - s0[1]);
            if area.abs() <= 1.0e-8 {
                continue;
            }
            let inv_area = 1.0 / area;
            let col_lo = floor_i32(f64::from(s0[0].min(s1[0]).min(s2[0]))).clamp(0, bound_x);
            let col_hi = floor_i32(f64::from(s0[0].max(s1[0]).max(s2[0]))).clamp(0, bound_x);
            let row_lo = floor_i32(f64::from(s0[1].min(s1[1]).min(s2[1]))).clamp(0, bound_y);
            let row_hi = floor_i32(f64::from(s0[1].max(s1[1]).max(s2[1]))).clamp(0, bound_y);
            let z0 = c0[2] / c0[3];
            let z1 = c1[2] / c1[3];
            let z2 = c2[2] / c2[3];
            let tri_id = u32::try_from(tri).unwrap_or(0);

            for py in row_lo..=row_hi {
                let fy = f32::from(i16::try_from(py).unwrap_or(0)) + 0.5;
                for px in col_lo..=col_hi {
                    let fx = f32::from(i16::try_from(px).unwrap_or(0)) + 0.5;
                    let w0 = ((s1[0] - fx) * (s2[1] - fy) - (s2[0] - fx) * (s1[1] - fy)) * inv_area;
                    let w1 = ((s2[0] - fx) * (s0[1] - fy) - (s0[0] - fx) * (s2[1] - fy)) * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 >= -1.0e-5 && w1 >= -1.0e-5 && w2 >= -1.0e-5 {
                        let depth = w0 * z0 + w1 * z1 + w2 * z2;
                        let ux = u32::try_from(px).unwrap_or(0);
                        let uy = u32::try_from(py).unwrap_or(0);
                        let better = map
                            .get(&(ux, uy))
                            .is_none_or(|prev| depth > prev.depth);
                        if better {
                            let ndc = [(fx / w_f) * 2.0 - 1.0, (fy / h_f) * 2.0 - 1.0];
                            if let Some(bary) = perspective_barycentrics(c0, c1, c2, ndc) {
                                let wp = [
                                    p0[0] * bary[0] + p1[0] * bary[1] + p2[0] * bary[2],
                                    p0[1] * bary[0] + p1[1] * bary[1] + p2[1] * bary[2],
                                    p0[2] * bary[0] + p1[2] * bary[1] + p2[2] * bary[2],
                                ];
                                let n = normalize3([
                                    n0[0] * bary[0] + n1[0] * bary[1] + n2[0] * bary[2],
                                    n0[1] * bary[0] + n1[1] * bary[1] + n2[1] * bary[2],
                                    n0[2] * bary[0] + n1[2] * bary[1] + n2[2] * bary[2],
                                ]);
                                let uv = [
                                    uv0[0] * bary[0] + uv1[0] * bary[1] + uv2[0] * bary[2],
                                    uv0[1] * bary[0] + uv1[1] * bary[1] + uv2[1] * bary[2],
                                ];
                                map.insert(
                                    (ux, uy),
                                    DirectSample {
                                        depth,
                                        cluster_slot: slot,
                                        tri_id,
                                        world_pos: wp,
                                        normal: n,
                                        uv,
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    map
}

fn mul_m4(m: &[f32; 16], p: [f32; 3]) -> [f32; 4] {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
        m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15],
    ]
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1.0e-8 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 1.0, 0.0]
    }
}

#[test]
fn visibility_buffer_parity_matches_direct_rasterization() {
    let mesh = make_sphere_mesh(12, 24);
    let dag = build_cluster_dag(&mesh, LIMITS_64_64);
    let cam = make_vis_camera(
        Vec3::new(0.0, 0.0, 3.6),
        Vec3::new(0.0, 0.0, 0.0),
        128,
        96,
        0.0,
    );
    let out = render_vis_cpu_reference(&dag, &cam, &VisCullOptions::default());

    let mut visible_slots = Vec::new();
    visible_slots.extend_from_slice(&out.queues.hw_clusters);
    visible_slots.extend_from_slice(&out.queues.sw_clusters);
    let direct = direct_rasterize(&dag, &cam, &visible_slots);

    let mut checked_attrs = 0usize;
    let mut checked_derivs = 0usize;
    for px in &out.shaded_pixels {
        let bary_sum = px.bary[0] + px.bary[1] + px.bary[2];
        assert!(
            (bary_sum - 1.0).abs() < 1.0e-3,
            "barycentric sum {bary_sum} drifted from 1.0"
        );
        if let Some(d) = direct.get(&(px.x, px.y)) {
            if d.cluster_slot == px.cluster_id && d.tri_id == px.tri_id {
                for axis in 0..3 {
                    assert!(
                        (px.world_pos[axis] - d.world_pos[axis]).abs() < 1.0e-3,
                        "world_pos mismatch at ({}, {})",
                        px.x,
                        px.y
                    );
                    assert!(
                        (px.normal[axis] - d.normal[axis]).abs() < 1.0e-3,
                        "normal mismatch at ({}, {})",
                        px.x,
                        px.y
                    );
                }
                for axis in 0..2 {
                    assert!(
                        (px.uv[axis] - d.uv[axis]).abs() < 1.0e-3,
                        "uv mismatch at ({}, {})",
                        px.x,
                        px.y
                    );
                }
                checked_attrs += 1;

                // Compare analytic ddx/ddy against direct rasterizer finite differences
                // on interior pixels where the right/down neighbor belongs to the same triangle.
                if let (Some(dx_s), Some(dy_s)) = (
                    direct.get(&(px.x + 1, px.y)),
                    direct.get(&(px.x, px.y + 1)),
                ) {
                    if dx_s.cluster_slot == d.cluster_slot
                        && dx_s.tri_id == d.tri_id
                        && dy_s.cluster_slot == d.cluster_slot
                        && dy_s.tri_id == d.tri_id
                    {
                        let ref_duv_right = [dx_s.uv[0] - d.uv[0], dx_s.uv[1] - d.uv[1]];
                        let ref_duv_down = [dy_s.uv[0] - d.uv[0], dy_s.uv[1] - d.uv[1]];
                        for axis in 0..2 {
                            assert!(
                                (px.ddx_uv[axis] - ref_duv_right[axis]).abs() < 1.0e-3,
                                "ddx_uv mismatch: {} vs {}",
                                px.ddx_uv[axis],
                                ref_duv_right[axis]
                            );
                            assert!(
                                (px.ddy_uv[axis] - ref_duv_down[axis]).abs() < 1.0e-3,
                                "ddy_uv mismatch: {} vs {}",
                                px.ddy_uv[axis],
                                ref_duv_down[axis]
                            );
                        }
                        checked_derivs += 1;
                    }
                }
            }
        }
    }
    assert!(checked_attrs > 500, "expected >500 checked attribute pixels, got {checked_attrs}");
    assert!(checked_derivs > 100, "expected >100 checked derivative pixels, got {checked_derivs}");
}

#[test]
fn material_shade_binning_1x1_zero_helper_lane_waste() {
    let mesh = GltfMesh {
        name: Some("multi_mat".to_string()),
        primitives: vec![
            make_uv_sphere_prim([-1.6, 0.0, 0.0], 0.8, 10, 20, Some(0)),
            make_uv_sphere_prim([0.0, 0.0, 0.0], 0.8, 10, 20, Some(1)),
            make_uv_sphere_prim([1.6, 0.0, 0.0], 0.8, 10, 20, Some(2)),
        ],
    };
    let dag = build_cluster_dag(&mesh, LIMITS_64_64);
    let cam = make_vis_camera(
        Vec3::new(0.0, 0.0, 4.5),
        Vec3::new(0.0, 0.0, 0.0),
        160,
        90,
        0.0,
    );
    let out = render_vis_cpu_reference(&dag, &cam, &VisCullOptions::default());

    assert_eq!(out.helper_lane_invocations, 0);
    assert_eq!(out.material_bins.len(), 3);

    let mut seen_pixels = HashSet::new();
    let mut binned_total = 0usize;
    for (&mat_id, coords) in &out.material_bins {
        assert!(!coords.is_empty(), "material bin {mat_id} should be non-empty");
        for &(x, y) in coords {
            assert!(seen_pixels.insert((x, y)), "pixel ({x}, {y}) appeared in multiple bins");
            let decoded = out.vis_buffer.decode(x, y);
            assert!(decoded.is_some());
            if let Some((_, cluster_slot, _)) = decoded {
                let c = &dag.clusters[usize::try_from(cluster_slot).unwrap_or(0)];
                assert_eq!(c.material_index, mat_id);
            }
            binned_total += 1;
        }
    }
    assert_eq!(binned_total, out.vis_buffer.visible_pixel_count());
    assert_eq!(out.shaded_pixels.len(), binned_total);
}

#[test]
fn residency_fallback_renders_parent_and_emits_deduplicated_request() {
    let mesh = make_sphere_mesh(32, 64);
    let dag = build_cluster_dag(&mesh, LIMITS_64_64);
    assert!(
        dag.stream_pages.len() >= 2,
        "expected >=2 streamable pages on high-poly sphere, got {}",
        dag.stream_pages.len()
    );

    let eye = Vec3::new(0.0, 0.2, 4.2);
    let target = Vec3::new(0.0, 0.0, 0.0);
    let cam = make_vis_camera(eye, target, 160, 120, 0.0);

    let lod0 = render_vis_cpu_reference(&dag, &cam, &VisCullOptions::default());
    let interior = interior_silhouette(&lod0.vis_buffer);
    assert!(interior.len() > 500);

    // Mark the finest leaf stream page as non-resident while keeping root and parent pages resident.
    let missing_page_id = dag
        .stream_pages
        .last()
        .map_or(1, |p| p.page_id);
    let mut resident = HashSet::new();
    resident.insert(dag.root_page.page_id);
    for page in &dag.stream_pages {
        if page.page_id != missing_page_id {
            resident.insert(page.page_id);
        }
    }
    let opts = VisCullOptions {
        asset_id: 99,
        resident_pages: Some(&resident),
        ..VisCullOptions::default()
    };
    let fallback = render_vis_cpu_reference(&dag, &cam, &opts);

    // 0 silhouette holes because the resident parent clusters rendered as fallback.
    let holes = count_holes(&fallback.vis_buffer, &interior);
    assert_eq!(holes, 0, "residency fallback left {holes} holes");

    // Deduplicated page request emitted for the missing leaf page.
    assert!(
        !fallback.page_requests.is_empty(),
        "expected page request feedback for missing child page"
    );
    let mut unique_pages = HashSet::new();
    for req in &fallback.page_requests {
        assert_eq!(req.asset_id, 99);
        assert_eq!(req.page_id, missing_page_id);
        assert!(req.priority > 0.0);
        assert!(
            unique_pages.insert(req.page_id),
            "duplicate page request for page_id={}",
            req.page_id
        );
    }
    assert_eq!(unique_pages.len(), 1);
}

#[test]
fn planted_mutations_fail_expected_gates() {
    let mesh = make_sphere_mesh(20, 40);
    let dag = build_cluster_dag(&mesh, LIMITS_64_64);
    let cam = make_vis_camera(
        Vec3::new(0.0, 0.1, 4.0),
        Vec3::new(0.0, 0.0, 0.0),
        140,
        105,
        0.0,
    );
    let clean = render_vis_cpu_reference(&dag, &cam, &VisCullOptions::default());
    let interior = interior_silhouette(&clean.vis_buffer);
    assert!(interior.len() > 400);

    // Mutation 1: reversed error comparison fails the silhouette coverage gate.
    let reversed_opts = VisCullOptions {
        reverse_error_mutation: true,
        ..VisCullOptions::default()
    };
    let reversed = render_vis_cpu_reference(&dag, &cam, &reversed_opts);
    assert!(
        count_holes(&reversed.vis_buffer, &interior) > 0,
        "reversed error comparison mutation must fail the silhouette gate"
    );

    // Mutation 2: unlocked border (pulling one front-facing cluster's vertices inward
    // along the cluster boundary) opens a crack inside the LOD0 silhouette.
    let mut mutated_dag = dag.clone();
    let center_px = (cam.width / 2, cam.height / 2);
    if let Some((_, cluster_slot, _)) = clean.vis_buffer.decode(center_px.0, center_px.1) {
        let cluster = mutated_dag.clusters[usize::try_from(cluster_slot).unwrap_or(0)];
        let page = if mutated_dag.root_page.page_id == cluster.page_id {
            &mut mutated_dag.root_page
        } else if let Some(sp) = mutated_dag
            .stream_pages
            .iter_mut()
            .find(|p| p.page_id == cluster.page_id)
        {
            sp
        } else {
            &mut mutated_dag.root_page
        };
        let vb = usize::try_from(cluster.vertex_offset).unwrap_or(0);
        let vc = usize::from(cluster.vertex_count);
        for q in &mut page.positions_q[vb..vb + vc] {
            // Pull unlocked border vertices far behind the camera / inward to tear a crack.
            q[2] = q[2].saturating_sub(10_000);
        }
    }
    let cracked = render_vis_cpu_reference(&mutated_dag, &cam, &VisCullOptions::default());
    assert!(
        count_holes(&cracked.vis_buffer, &interior) > 0,
        "unlocked border mutation must fail the silhouette crack gate"
    );
}

#[test]
fn cluster_size_comparison_64_64_vs_64_128_vs_128_128() {
    let mesh = make_sphere_mesh(24, 48);
    let dag_64_64 = build_cluster_dag(&mesh, LIMITS_64_64);
    let dag_64_128 = build_cluster_dag(&mesh, LIMITS_64_128);
    let dag_128_128 = build_cluster_dag(&mesh, LIMITS_128_128);

    let bench = ClusterSizeBenchmark::compare(&dag_64_64, &dag_64_128, &dag_128_128);
    for m in [bench.limits_64_64, bench.limits_64_128, bench.limits_128_128] {
        assert!(m.total_clusters > 0);
        assert!(m.leaf_clusters > 0);
        assert!(m.vertex_reuse_ratio > 1.0);
        assert!(m.bytes_per_triangle > 0.0);
        assert!(m.compact_bytes_per_triangle > 0.0);
        assert!(m.compact_bytes_per_triangle < m.bytes_per_triangle);
    }
    assert!(bench.limits_128_128.leaf_clusters <= bench.limits_64_64.leaf_clusters);

    // Verify all three DAGs render cleanly with 0 silhouette holes against LOD0.
    let cam = make_vis_camera(
        Vec3::new(0.0, 0.2, 4.2),
        Vec3::new(0.0, 0.0, 0.0),
        128,
        96,
        1.0,
    );
    let r_64_64 = render_vis_cpu_reference(&dag_64_64, &cam, &VisCullOptions::default());
    let r_64_128 = render_vis_cpu_reference(&dag_64_128, &cam, &VisCullOptions::default());
    let r_128_128 = render_vis_cpu_reference(&dag_128_128, &cam, &VisCullOptions::default());

    assert!(r_64_64.vis_buffer.visible_pixel_count() > 500);
    assert!(r_64_128.vis_buffer.visible_pixel_count() > 500);
    assert!(r_128_128.vis_buffer.visible_pixel_count() > 500);

    eprintln!(
        "ClusterSizeBenchmark: 64v/64t=(clusters={}, reuse={:.2}, B/tri={:.1}, compact_B/tri={:.1}) | \
         64v/128t=(clusters={}, reuse={:.2}, B/tri={:.1}, compact_B/tri={:.1}) | \
         128v/128t=(clusters={}, reuse={:.2}, B/tri={:.1}, compact_B/tri={:.1})",
        bench.limits_64_64.total_clusters,
        bench.limits_64_64.vertex_reuse_ratio,
        bench.limits_64_64.bytes_per_triangle,
        bench.limits_64_64.compact_bytes_per_triangle,
        bench.limits_64_128.total_clusters,
        bench.limits_64_128.vertex_reuse_ratio,
        bench.limits_64_128.bytes_per_triangle,
        bench.limits_64_128.compact_bytes_per_triangle,
        bench.limits_128_128.total_clusters,
        bench.limits_128_128.vertex_reuse_ratio,
        bench.limits_128_128.bytes_per_triangle,
        bench.limits_128_128.compact_bytes_per_triangle,
    );
}

#[test]
fn optimized_vis_shade_and_sw_raster_spirv_and_gbuffer_words_round_trip() {
    let magic = 0x0723_0203_u32.to_le_bytes();
    for (name, bytes) in [
        ("vis_shade.comp", VIS_SHADE_SPV),
        ("cluster_sw_raster.comp", CLUSTER_SW_RASTER_SPV),
    ] {
        assert!(bytes.len() >= 20, "{name} SPIR-V must be non-empty");
        assert_eq!(bytes.len() % 4, 0, "{name} SPIR-V must be 4-byte aligned");
        assert_eq!(&bytes[..4], &magic, "{name} SPIR-V magic mismatch");
    }

    let distance_m = 14.25_f32;
    let normal = normalize3([0.3, 0.85, -0.42]);
    let geo_normal = normalize3([0.1, 0.98, -0.15]);
    let albedo = [0.75_f32, 0.40, 0.20];
    let emission = [2.5_f32, 0.75, 0.125];
    let roughness = 0.62_f32;
    let metallic = 0.25_f32;
    let object_id = 42_u32;

    let packed: GbufferPixelWords = pack_gbuffer_words(
        distance_m,
        normal,
        geo_normal,
        albedo,
        emission,
        roughness,
        metallic,
        object_id,
    );

    assert_eq!(packed.distance_m().to_bits(), distance_m.to_bits());
    assert_eq!(packed.object_id(), object_id);
    assert_eq!((packed.0[4] >> 24) & 3, 3, "GBUF_FLAG_BASE | GBUF_FLAG_PBR must be set");

    let n_out = packed.normal();
    let gn_out = packed.surface_normal();
    let alb_out = packed.albedo();
    let emit_out = packed.emission();
    let (r_out, m_out) = packed.roughness_metallic();

    for axis in 0..3 {
        assert!(
            (n_out[axis] - normal[axis]).abs() < 1.0e-3,
            "normal[{axis}] drift: {} vs {}",
            n_out[axis],
            normal[axis]
        );
        assert!(
            (gn_out[axis] - geo_normal[axis]).abs() < 3.0e-2,
            "geo_normal[{axis}] drift: {} vs {}",
            gn_out[axis],
            geo_normal[axis]
        );
        assert!(
            (alb_out[axis] - albedo[axis]).abs() <= 1.0 / 255.0 + 1.0e-5,
            "albedo[{axis}] drift: {} vs {}",
            alb_out[axis],
            albedo[axis]
        );
        assert!(
            (emit_out[axis] - emission[axis]).abs() < 2.0e-2,
            "emission[{axis}] drift: {} vs {}",
            emit_out[axis],
            emission[axis]
        );
    }
    assert!((r_out - roughness).abs() <= 1.0 / 255.0 + 1.0e-5);
    assert!((m_out - metallic).abs() <= 1.0 / 255.0 + 1.0e-5);

    // Negative-Z normal exercises octahedral wrap branch.
    let back_normal = normalize3([-0.25, -0.35, -0.9]);
    let packed_back = pack_gbuffer_words(
        3.0,
        back_normal,
        back_normal,
        [0.1, 0.2, 0.3],
        [0.0, 0.0, 0.0],
        0.9,
        0.0,
        1,
    );
    assert_eq!(packed_back.0[3], 0, "zero emission must pack to 0");
    let bn_out = packed_back.normal();
    for axis in 0..3 {
        assert!((bn_out[axis] - back_normal[axis]).abs() < 1.0e-3);
    }
}

#[test]
fn cutover_shaders_compile_to_valid_spirv_and_structs_round_trip() {
    let magic = 0x0723_0203_u32.to_le_bytes();
    for (name, bytes) in [
        ("vis_hw.vert", VIS_HW_VERT_SPV),
        ("vis_hw.frag", VIS_HW_FRAG_SPV),
        ("cluster_sw_raster.comp", CLUSTER_SW_RASTER_SPV),
        ("cluster_mesh.mesh", CLUSTER_MESH_SPV),
        ("cluster_task.task", CLUSTER_TASK_SPV),
        ("vis_classify.comp", VIS_CLASSIFY_SPV),
        ("vis_shade.comp", VIS_SHADE_SPV),
        ("nanite_vis_to_hiz.comp", NANITE_VIS_TO_HIZ_SPV),
        ("nanite_depth_resolve.vert", NANITE_DEPTH_RESOLVE_VERT_SPV),
        ("nanite_depth_resolve.frag", NANITE_DEPTH_RESOLVE_FRAG_SPV),
        ("scene_hiz.comp", SCENE_HIZ_SPV),
    ] {
        assert!(bytes.len() >= 20, "{name} SPIR-V must be non-empty");
        assert_eq!(bytes.len() % 4, 0, "{name} SPIR-V must be 4-byte aligned");
        assert_eq!(&bytes[..4], &magic, "{name} SPIR-V magic mismatch");
    }

    // Verify 80-byte GpuInstanceTransform and 8-byte GpuVisibleCluster layouts.
    assert_eq!(std::mem::size_of::<GpuInstanceTransform>(), 80);
    assert_eq!(std::mem::size_of::<GpuVisibleCluster>(), 8);
    assert_eq!(std::mem::size_of::<genos_render::NaniteClusterVertex>(), 48);

    let angle = 0.7_f32;
    let half = angle * 0.5;
    let rot = [0.0_f32, half.sin(), 0.0, half.cos()];
    let rec = GpuInstanceRecord::new(
        [3, -2],
        [12.5, 4.25, -7.75],
        rot,
        2.5,
        PipelineBin::Opaque,
        true,
        true,
        1,
        2,
        5.0,
        4,
        0,
    );
    let tf = GpuInstanceTransform::from_instance_record(&rec);
    let expected_x = 3.0 * WORLD_CELL_SIZE_M + 12.5;
    let expected_y = 4.25;
    let expected_z = -2.0 * WORLD_CELL_SIZE_M - 7.75;
    assert!((tf.col3[0] - expected_x).abs() < 1.0e-3);
    assert!((tf.col3[1] - expected_y).abs() < 1.0e-5);
    assert!((tf.col3[2] - expected_z).abs() < 1.0e-3);
    assert!((tf.max_scale() - 2.5).abs() < 1.0e-2);
    // Rotating +X by angle around +Y yields (cos(angle), 0, -sin(angle)) * scale.
    let p_world = tf.transform_point([1.0, 0.0, 0.0]);
    assert!((p_world[0] - (expected_x + 2.5 * angle.cos())).abs() < 1.0e-2);
    assert!((p_world[1] - expected_y).abs() < 1.0e-4);
    assert!((p_world[2] - (expected_z - 2.5 * angle.sin())).abs() < 1.0e-2);
    assert_eq!(tf.object_id(9), 10);

    // Non-uniform scale normal transformation: diag(2, 1, 1) maps normal (1, 1, 0)/sqrt(2)
    // to normalize(M^{-T} * n) = normalize(0.5, 1.0, 0.0) = (1/sqrt(5), 2/sqrt(5), 0).
    let non_uniform_cols = [
        2.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 0.5, 0.0,
        1.0, 2.0, 3.0, 1.0,
    ];
    let nu_tf = GpuInstanceTransform::from_matrix(non_uniform_cols, 77, true).with_skin(12, 64);
    assert!((nu_tf.max_scale() - 2.0).abs() < 1.0e-5);
    assert_eq!(nu_tf.object_id(0), 77);
    assert!(nu_tf.is_two_sided());
    assert_eq!(nu_tf.skin_base(), 12);
    assert_eq!(nu_tf.skin_count(), 64);
    let nu_n = nu_tf.transform_normal(normalize3([1.0, 1.0, 0.0]));
    let expected_nu_n = normalize3([0.5, 1.0, 0.0]);
    for axis in 0..3 {
        assert!(
            (nu_n[axis] - expected_nu_n[axis]).abs() < 1.0e-5,
            "non-uniform normal[{axis}] mismatch: {} vs {}",
            nu_n[axis],
            expected_nu_n[axis]
        );
    }

    // Mirrored (negative determinant) transform: diag(-1, 2, 1) must flip X normal and keep Y normal.
    // Also verify literal object_id == 0 is preserved (static room geometry in Lighting v3),
    // while GpuInstanceTransform::default() falls back to inst_idx + 1.
    let mirrored_cols = [
        -1.0, 0.0, 0.0, 0.0,
        0.0, 2.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    let mir_tf = GpuInstanceTransform::from_matrix(mirrored_cols, 0, false);
    assert_eq!(mir_tf.object_id(5), 0);
    assert_eq!(GpuInstanceTransform::default().object_id(5), 6);
    let mir_nx = mir_tf.transform_normal([1.0, 0.0, 0.0]);
    assert!((mir_nx[0] + 1.0).abs() < 1.0e-5 && mir_nx[1].abs() < 1.0e-5 && mir_nx[2].abs() < 1.0e-5);
    let mir_ny = mir_tf.transform_normal([0.0, 1.0, 0.0]);
    assert!(mir_ny[0].abs() < 1.0e-5 && (mir_ny[1] - 1.0).abs() < 1.0e-5 && mir_ny[2].abs() < 1.0e-5);
    let mir_nxy = mir_tf.transform_normal(normalize3([1.0, 1.0, 0.0]));
    let expected_mir_nxy = normalize3([-1.0, 0.5, 0.0]);
    for axis in 0..3 {
        assert!(
            (mir_nxy[axis] - expected_mir_nxy[axis]).abs() < 1.0e-5,
            "mirrored normal[{axis}] mismatch: {} vs {}",
            mir_nxy[axis],
            expected_mir_nxy[axis]
        );
    }

    // Verify NaniteMaterialDesc layout and roughness/metallic/flags + atlas rect packing.
    assert_eq!(std::mem::size_of::<NaniteMaterialDesc>(), 96);
    let world_flags = genos_render::MAT_BASE
        | genos_render::MAT_ALPHA_METAL
        | genos_render::MAT_PBR
        | genos_render::MAT_TERRAIN
        | genos_render::MAT_DETAIL_HEIGHT;
    let mat = NaniteMaterialDesc {
        base_color_factor: [0.8, 0.4, 0.2, 0.5],
        emissive_rm: [
            1.5,
            0.25,
            0.0,
            NaniteMaterialDesc::pack_rm_flags(0.65, 0.2, world_flags, true),
        ],
        color_atlas_rect: [64.0, 128.0, 256.0, 256.0],
        normal_atlas_rect: [320.0, 128.0, 256.0, 256.0],
        occlusion_atlas_rect: [0.0; 4],
        extra_flags: [world_flags, 0, 0, 0],
    };
    let (rough, metal, flags, two_sided) = mat.unpack_rm_flags();
    assert!((rough - 0.65).abs() <= 1.0 / 255.0 + 1.0e-5);
    assert!((metal - 0.2).abs() <= 1.0 / 255.0 + 1.0e-5);
    assert_eq!(flags, world_flags);
    assert!(two_sided);
    assert_eq!(mat.color_atlas_rect, [64.0, 128.0, 256.0, 256.0]);
    assert_eq!(mat.normal_atlas_rect, [320.0, 128.0, 256.0, 256.0]);

    // Verify default material sets MAT_BASE | MAT_PBR and from_world_surface applies gbuffer.vert roughness rules.
    let (_, _, def_flags, def_two_sided) = NaniteMaterialDesc::default().unpack_rm_flags();
    assert_eq!(def_flags, genos_render::MAT_BASE | genos_render::MAT_PBR);
    assert!(!def_two_sided);

    let unset_rough = NaniteMaterialDesc::from_world_surface(
        [1.0, 1.0, 1.0],
        [0.0, 0.0, 0.0],
        [0.0; 4],
        [0.0; 4],
        0.0,
        0.0,
        genos_render::MAT_BASE | genos_render::MAT_PBR,
        false,
        0.0,
    );
    assert!((unset_rough.unpack_rm_flags().0 - 1.0).abs() < 1.0e-5);

    let mirror_rough = NaniteMaterialDesc::from_world_surface(
        [1.0, 1.0, 1.0],
        [0.0, 0.0, 0.0],
        [0.0; 4],
        [0.0; 4],
        -1.0,
        0.5,
        genos_render::MAT_BASE | genos_render::MAT_PBR,
        true,
        0.25,
    );
    assert!(mirror_rough.unpack_rm_flags().0.abs() < 1.0e-5);
    assert!(mirror_rough.unpack_rm_flags().3);
    assert!((mirror_rough.base_color_factor[3] - 0.25).abs() < 1.0e-5);
}
