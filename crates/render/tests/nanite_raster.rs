//! Phase 5 & Phase 6 (`crates/render`) integration tests:
//! - SPIR-V validation for Tier 2 mesh/task shaders and Tier 3 SW/voxel compute shaders
//! - ADR 0050 hardware tier selection & parity-gate fallback
//! - SW compute rasterizer vs. HW Visibility Buffer parity
//! - Nanite Voxel brick porous foliage coverage & sky-gap preservation
//! - GPU-skinned cluster bounds expansion & border-weight certification
//! - Nanite Scope local pixels-per-degree magnification & narrow-frustum visibility pass

use genos_cook::build_cluster_dag;
use genos_load::{BoundingSphere, GltfMesh, Primitive, LIMITS_64_64};
use genos_math::{Mat4, Vec3};
use genos_render::nanite_raster::{
    rasterize_sw_cluster_cpu, rasterize_voxel_brick_cpu, select_raster_tier,
    select_raster_tier_diagnosed, voxelize_triangles, ActiveRasterTier, DeviceRasterCaps,
    CLUSTER_MESH_SPV, CLUSTER_SW_RASTER_SPV, CLUSTER_TASK_SPV, CLUSTER_VOXEL_RASTER_SPV,
    VOXEL_PRIM_FLAG,
};
use genos_render::nanite_skin::{
    local_proj_scale, verify_border_weights, NaniteScopeView, SharedBorderVertex,
    SkinnedClusterBounds, SkinnedClusterCertification,
};
use genos_render::nanite_vis::{
    projected_error_px, render_vis_cpu_reference, VisBuffer, VisCamera, VisCullOptions,
};
use genos_render::reversed_z::{perspective_reversed_z, DEFAULT_NEAR_PLANE_M};
use genos_scene::RasterPath;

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
    let proj = Mat4::from_cols(perspective_reversed_z(
        fov_y,
        aspect,
        DEFAULT_NEAR_PLANE_M,
    ));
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
        sw_raster_tri_px: 32.0,
        instance_scale: 1.0,
        scope_ppd: 1.0,
    }
}

fn assert_valid_spirv(name: &str, bytes: &[u8]) {
    assert!(
        bytes.len() >= 20,
        "{name} SPIR-V too short: {} bytes",
        bytes.len()
    );
    assert_eq!(
        bytes.len() % 4,
        0,
        "{name} SPIR-V size {} is not 4-byte aligned",
        bytes.len()
    );
    let magic = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    assert_eq!(
        magic, 0x0723_0203,
        "{name} SPIR-V magic mismatch: 0x{magic:08x}"
    );
}

#[test]
fn phase5_spirv_modules_have_valid_magic_and_alignment() {
    assert_valid_spirv("cluster_sw_raster.comp", CLUSTER_SW_RASTER_SPV);
    assert_valid_spirv("cluster_voxel_raster.comp", CLUSTER_VOXEL_RASTER_SPV);
    assert_valid_spirv("cluster_task.task", CLUSTER_TASK_SPV);
    assert_valid_spirv("cluster_mesh.mesh", CLUSTER_MESH_SPV);
}

#[test]
fn tier_selection_respects_device_caps_and_gate_fallbacks() {
    let all_pass = [true, true, true, true];

    // Hardware floor and CI lavapipe fall back cleanly to Tier 1 (or Tier 0 if Tier 1 fails).
    assert_eq!(
        select_raster_tier(RasterPath::Auto, DeviceRasterCaps::gtx_1060(), all_pass),
        ActiveRasterTier::Tier1ClusterIndirect
    );
    assert_eq!(
        select_raster_tier(RasterPath::Auto, DeviceRasterCaps::lavapipe(), all_pass),
        ActiveRasterTier::Tier1ClusterIndirect
    );
    assert_eq!(
        select_raster_tier(
            RasterPath::Auto,
            DeviceRasterCaps::gtx_1060(),
            [true, false, false, false]
        ),
        ActiveRasterTier::Tier0DiscreteIndirect
    );

    // Explicit Mesh or Software on GTX 1060 falls back with a diagnostic reason.
    let mesh_on_1060 =
        select_raster_tier_diagnosed(RasterPath::Mesh, DeviceRasterCaps::gtx_1060(), all_pass);
    assert_eq!(mesh_on_1060.tier, ActiveRasterTier::Tier1ClusterIndirect);
    assert!(mesh_on_1060.fallback_reason.is_some());

    let sw_on_lavapipe =
        select_raster_tier_diagnosed(RasterPath::Software, DeviceRasterCaps::lavapipe(), all_pass);
    assert_eq!(sw_on_lavapipe.tier, ActiveRasterTier::Tier1ClusterIndirect);
    assert!(sw_on_lavapipe.fallback_reason.is_some());

    // RTX 4070 selects Tier 3 under Auto and Software, Tier 2 under Mesh.
    assert_eq!(
        select_raster_tier(RasterPath::Auto, DeviceRasterCaps::rtx_4070(), all_pass),
        ActiveRasterTier::Tier3SwComputeAndVoxels
    );
    assert_eq!(
        select_raster_tier(RasterPath::Mesh, DeviceRasterCaps::rtx_4070(), all_pass),
        ActiveRasterTier::Tier2MeshShader
    );

    // Failed parity gate forces Auto to step down to the highest passing tier.
    assert_eq!(
        select_raster_tier(
            RasterPath::Auto,
            DeviceRasterCaps::rtx_4070(),
            [true, true, true, false]
        ),
        ActiveRasterTier::Tier2MeshShader
    );
    assert_eq!(
        select_raster_tier(
            RasterPath::Auto,
            DeviceRasterCaps::rtx_4070(),
            [true, true, false, false]
        ),
        ActiveRasterTier::Tier1ClusterIndirect
    );
    assert_eq!(
        select_raster_tier(
            RasterPath::Auto,
            DeviceRasterCaps::rtx_4070(),
            [true, false, false, false]
        ),
        ActiveRasterTier::Tier0DiscreteIndirect
    );
}

#[test]
fn sw_rasterizer_matches_hw_vis_buffer_depth_id_and_coverage() {
    // Build a single-cluster front-facing quad grid so both HW reference and SW rasterizer
    // render the exact same cluster and triangles.
    let positions = vec![
        [-0.8, -0.8, 0.0],
        [0.8, -0.8, 0.0],
        [0.8, 0.8, 0.0],
        [-0.8, 0.8, 0.0],
        [-0.4, -0.4, 0.5],
        [0.4, -0.4, 0.5],
        [0.4, 0.4, 0.5],
        [-0.4, 0.4, 0.5],
    ];
    let normals = vec![[0.0, 0.0, 1.0]; positions.len()];
    let texcoords = vec![[0.0, 0.0]; positions.len()];
    let indices = vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7];

    let mesh = GltfMesh {
        name: Some("sw_hw_parity".to_string()),
        primitives: vec![Primitive {
            positions,
            normals,
            texcoords,
            indices,
            material: Some(0),
            ..Primitive::default()
        }],
    };
    let dag = build_cluster_dag(&mesh, LIMITS_64_64);
    let cam = make_vis_camera(
        Vec3::new(0.0, 0.0, 3.0),
        Vec3::new(0.0, 0.0, 0.0),
        96,
        96,
        0.5,
    );
    let hw_out = render_vis_cpu_reference(&dag, &cam, &VisCullOptions::default());

    let mut sw_vis = VisBuffer::new(cam.width, cam.height);
    for (cluster_idx, cluster) in dag.clusters.iter().enumerate() {
        let Some(page) = dag.page(cluster.page_id) else {
            continue;
        };
        let vert_base = usize::try_from(cluster.vertex_offset).unwrap_or(0);
        let tri_base = usize::try_from(cluster.triangle_offset).unwrap_or(0);
        let tri_count = usize::from(cluster.triangle_count);
        let cluster_positions: Vec<[f32; 3]> = page.positions_q[vert_base..]
            .iter()
            .map(|&q| page.dequantize(q))
            .collect();
        let idx_slice = &page.indices[tri_base * 3..(tri_base + tri_count) * 3];
        let slot = u32::try_from(cluster_idx).unwrap_or(0);
        let _ = rasterize_sw_cluster_cpu(
            &cluster_positions,
            idx_slice,
            slot,
            &cam.view_proj,
            cam.instance_scale,
            false,
            &mut sw_vis,
        );
    }

    let hw_count = hw_out.vis_buffer.visible_pixel_count();
    let sw_count = sw_vis.visible_pixel_count();
    assert!(hw_count > 100, "expected substantial coverage, got {hw_count}");
    let count_diff = hw_count.abs_diff(sw_count);
    assert!(
        count_diff <= hw_count / 20 + 4,
        "SW coverage {sw_count} diverged from HW coverage {hw_count}"
    );

    let mut depth_and_cluster_matched = 0_usize;
    let mut exact_tri_matched = 0_usize;
    let mut compared = 0_usize;
    for y in 0..cam.height {
        for x in 0..cam.width {
            if let (Some((hw_z, hw_c, hw_t)), Some((sw_z, sw_c, sw_t))) =
                (hw_out.vis_buffer.decode(x, y), sw_vis.decode(x, y))
            {
                compared += 1;
                if (hw_z - sw_z).abs() < 1.0e-4 && hw_c == sw_c {
                    depth_and_cluster_matched += 1;
                    if hw_t == sw_t {
                        exact_tri_matched += 1;
                    }
                }
            }
        }
    }
    assert!(compared > 100);
    assert_eq!(
        depth_and_cluster_matched, compared,
        "SW vs HW depth/cluster mismatch on shared pixels ({depth_and_cluster_matched}/{compared})"
    );
    // Strict top-left fill rule only differs from epsilon fill on coplanar shared diagonal edges.
    assert!(
        exact_tri_matched * 100 >= compared * 98,
        "SW vs HW tri_id matched only {exact_tri_matched}/{compared}"
    );
}

#[test]
fn voxel_brick_preserves_porous_foliage_coverage_and_sky_gaps() {
    // Two separated leaf quads on the left and right sides of a 2m canopy volume,
    // leaving a clear central sky gap in X in [-0.35, 0.35].
    let positions = vec![
        // Left leaf cluster
        [-1.0, -0.8, 0.0],
        [-0.55, -0.8, 0.0],
        [-0.55, 0.8, 0.0],
        [-1.0, 0.8, 0.0],
        // Right leaf cluster
        [0.55, -0.8, 0.0],
        [1.0, -0.8, 0.0],
        [1.0, 0.8, 0.0],
        [0.55, 0.8, 0.0],
    ];
    let indices = vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7];

    let brick = voxelize_triangles(&positions, &indices, 7, 3);
    assert_eq!(brick.material_id, 7);
    assert_eq!(brick.bone_index, 3);
    assert!(brick.occupied_count() >= 4, "leaves must occupy voxel cells");
    assert!(
        brick.occupied_count() < 32,
        "sky gap must stay empty, got {} occupied",
        brick.occupied_count()
    );
    // Middle X columns (x=1, x=2) must be empty (sky gap).
    for y in 0..4 {
        for z in 0..4 {
            assert!(!brick.is_occupied(1, y, z), "center-left sky gap filled");
            assert!(!brick.is_occupied(2, y, z), "center-right sky gap filled");
        }
    }

    let n = brick.decoded_normal();
    assert!(n[2] > 0.9, "leaf normal should face +Z, got {n:?}");

    let cam = make_vis_camera(
        Vec3::new(0.0, 0.0, 4.0),
        Vec3::new(0.0, 0.0, 0.0),
        96,
        96,
        1.0,
    );
    let identity = Mat4::IDENTITY.cols;
    let mut vis = VisBuffer::new(cam.width, cam.height);
    let written = rasterize_voxel_brick_cpu(
        &brick,
        12,
        &identity,
        &cam.view_proj,
        cam.tan_half_fov_y,
        &mut vis,
    );
    assert!(written > 0, "voxel brick must rasterize visible pixels");

    // Center column of the viewport (x = 48) must remain empty sky gap.
    let center_hits = (0..cam.height)
        .filter(|&y| vis.decode(48, y).is_some())
        .count();
    assert_eq!(center_hits, 0, "central sky gap must remain uncovered");

    // Verify voxel visibility IDs carry cluster_slot=12 and VOXEL_PRIM_FLAG.
    let mut saw_voxel_flag = false;
    for y in 0..cam.height {
        for x in 0..cam.width {
            if let Some((_, slot, prim)) = vis.decode(x, y) {
                assert_eq!(slot, 12);
                assert_ne!(prim & VOXEL_PRIM_FLAG, 0);
                saw_voxel_flag = true;
            }
        }
    }
    assert!(saw_voxel_flag);
}

#[test]
fn offscreen_voxel_brick_does_not_smear_screen_border() {
    let positions = vec![
        [-0.5, -0.5, 0.0],
        [0.5, -0.5, 0.0],
        [0.5, 0.5, 0.0],
        [-0.5, 0.5, 0.0],
    ];
    let indices = vec![0, 1, 2, 0, 2, 3];
    let brick = voxelize_triangles(&positions, &indices, 1, 0);
    assert!(brick.occupied_count() > 0);

    let cam = make_vis_camera(
        Vec3::new(0.0, 0.0, 4.0),
        Vec3::new(0.0, 0.0, 0.0),
        96,
        96,
        1.0,
    );

    let offscreen_offsets = [
        ("left", [-50.0_f32, 0.0, 0.0]),
        ("right", [50.0, 0.0, 0.0]),
        ("top", [0.0, 50.0, 0.0]),
        ("bottom", [0.0, -50.0, 0.0]),
    ];

    for (label, offset) in offscreen_offsets {
        let mut bone = Mat4::IDENTITY.cols;
        bone[12] = offset[0];
        bone[13] = offset[1];
        bone[14] = offset[2];

        let mut vis = VisBuffer::new(cam.width, cam.height);
        let written = rasterize_voxel_brick_cpu(
            &brick,
            1,
            &bone,
            &cam.view_proj,
            cam.tan_half_fov_y,
            &mut vis,
        );
        assert_eq!(
            written, 0,
            "offscreen voxel brick ({label}) smeared {written} writes onto screen border"
        );
        assert_eq!(
            vis.visible_pixel_count(),
            0,
            "offscreen voxel brick ({label}) left visible pixels on screen border"
        );
    }
}

#[test]
fn skinned_cluster_bounds_expand_conservatively_and_verify_border_weights() {
    let positions = vec![
        [0.0, 0.0, 0.0],
        [0.2, 0.0, 0.0],
        [0.0, 0.2, 0.0],
        [0.2, 0.2, 0.0],
    ];
    let vertex_bones = vec![[0, 1, 0, 0]; 4];
    let vertex_weights = vec![
        [1.0, 0.0, 0.0, 0.0],
        [0.5, 0.5, 0.0, 0.0],
        [0.25, 0.75, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
    ];

    let bounds = SkinnedClusterBounds::from_cluster_vertices(
        &positions,
        &vertex_bones,
        &vertex_weights,
    );
    assert_eq!(bounds.bone_indices, vec![0, 1]);

    // Bone 0 stays at identity; Bone 1 translates by (+3.0, +1.0, 0.0).
    let bone0 = Mat4::IDENTITY.cols;
    let mut bone1 = Mat4::IDENTITY.cols;
    bone1[12] = 3.0;
    bone1[13] = 1.0;

    let expanded = bounds.expanded_sphere(&[bone0, bone1]);
    assert!(
        expanded.radius > bounds.rest_bounds.radius + 1.0,
        "expanded radius {} should grow significantly beyond rest {}",
        expanded.radius,
        bounds.rest_bounds.radius
    );

    // Every blended skinned vertex must lie inside the expanded bounding sphere.
    for (i, &p) in positions.iter().enumerate() {
        let w0 = vertex_weights[i][0];
        let w1 = vertex_weights[i][1];
        let skinned = [
            p[0] * w0 + (p[0] + 3.0) * w1,
            p[1] * w0 + (p[1] + 1.0) * w1,
            p[2],
        ];
        let dx = skinned[0] - expanded.center[0];
        let dy = skinned[1] - expanded.center[1];
        let dz = skinned[2] - expanded.center[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        assert!(
            dist <= expanded.radius + 1.0e-4,
            "skinned vertex {i} at dist {dist} escaped expanded sphere radius {}",
            expanded.radius
        );
    }

    // Certified rig: identical weights across adjacent clusters (even with reordered bone slots).
    let certified_borders = vec![SharedBorderVertex {
        vertex_id: 42,
        cluster_a: 0,
        cluster_b: 1,
        bones_a: [0, 1, 0, 0],
        weights_a: [0.6, 0.4, 0.0, 0.0],
        bones_b: [1, 0, 0, 0],
        weights_b: [0.4, 0.6, 0.0, 0.0],
    }];
    assert_eq!(
        verify_border_weights(&certified_borders, 1.0e-4),
        SkinnedClusterCertification::Certified
    );

    // Uncertified rig: diverging border weights trigger discrete skinned LOD fallback.
    let cracked_borders = vec![SharedBorderVertex {
        vertex_id: 99,
        cluster_a: 2,
        cluster_b: 3,
        bones_a: [0, 1, 0, 0],
        weights_a: [0.8, 0.2, 0.0, 0.0],
        bones_b: [0, 1, 0, 0],
        weights_b: [0.3, 0.7, 0.0, 0.0],
    }];
    let cert = verify_border_weights(&cracked_borders, 1.0e-3);
    assert_ne!(
        cert,
        SkinnedClusterCertification::Certified,
        "diverging border weights must trigger discrete fallback"
    );
    if let SkinnedClusterCertification::DiscreteFallback { mismatches } = cert {
        assert_eq!(mismatches.len(), 1);
        assert_eq!(mismatches[0].vertex_id, 99);
        assert!((mismatches[0].max_weight_delta - 0.5).abs() < 1.0e-5);
    }
}

#[test]
fn nanite_scope_scales_ppd_inside_cone_and_keeps_exterior_at_1x() {
    let scope = NaniteScopeView {
        center_uv: [0.5, 0.5],
        radius_uv: 0.15,
        magnification: 6.0,
        base_fov_y_rad: 60.0_f32.to_radians(),
        aspect: 16.0 / 9.0,
        near_plane: DEFAULT_NEAR_PLANE_M,
    };

    // Inside scope cone: magnified by 6x.
    let inside = scope.local_proj_scale([0.52, 0.48], 1.0);
    assert!((inside - 6.0).abs() < 1.0e-5);
    assert!(
        (local_proj_scale([0.5, 0.5], [0.5, 0.5], 0.15, 2.0, 6.0) - 12.0).abs() < 1.0e-5
    );

    // Outside scope cone (exterior mountain range): stays at 1x.
    let outside = scope.local_proj_scale([0.1, 0.1], 1.0);
    assert!((outside - 1.0).abs() < 1.0e-5);

    // Verify projected_error_px pulls finer clusters when scope_ppd is magnified.
    let sphere = BoundingSphere {
        center: [0.0, 0.0, -50.0],
        radius: 1.0,
    };
    let mut cam = make_vis_camera(
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, -50.0),
        1920,
        1080,
        1.0,
    );
    cam.scope_ppd = outside;
    let err_exterior = projected_error_px(sphere, 0.05, &cam);
    cam.scope_ppd = inside;
    let err_scoped = projected_error_px(sphere, 0.05, &cam);
    assert!((err_scoped / err_exterior - 6.0).abs() < 1.0e-4);

    // Narrow-frustum visibility pass descriptor covers only the scope cone.
    let view = look_at_rh(
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, -50.0),
        Vec3::new(0.0, 1.0, 0.0),
    );
    let pass = scope.build_scope_vis_pass(&view.cols, 1920, 1080, 1.0);
    assert!(pass.narrow_fov_y_rad < scope.base_fov_y_rad * 0.25);
    assert_eq!(pass.effective_ppd_scale, 6.0);
    assert!(pass.viewport_rect[2] < 1920);
    assert!(pass.viewport_rect[3] < 1080);
}
