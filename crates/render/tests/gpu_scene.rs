//! Integration tests for Phase 1 GPU Scene, Reversed-Z, and Tier 0 indirect culling (ADR 0050).

use std::collections::HashSet;

use genos_math::{Mat4, Vec3};
use genos_render::gpu_scene::{
    cull_cpu_reference, f16_to_f32, f32_to_f16, instance_relative_pos, pack_quat, select_lod,
    sphere_in_frustum, unpack_quat, CullCamera, CullState, GpuInstanceRecord, GpuScene, HiZPyramid,
    MeshLodEntry, PipelineBin, MAX_GPU_INSTANCES, SCENE_CULL_SPV, SCENE_HIZ_SPV,
};
use genos_render::reversed_z::{
    depth_at_distance, perspective_reversed_z, project_view_point, DEFAULT_NEAR_PLANE_M,
    DEFAULT_VIEW_DISTANCE_M, REVERSED_Z_CLEAR,
};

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

fn make_camera(cell: [i32; 2], eye: Vec3, target: Vec3) -> CullCamera {
    let fov_y = 60.0_f32.to_radians();
    let aspect = 16.0_f32 / 9.0_f32;
    let proj = Mat4::from_cols(perspective_reversed_z(fov_y, aspect, DEFAULT_NEAR_PLANE_M));
    let view = look_at_rh(eye, target, Vec3::new(0.0, 1.0, 0.0));
    let vp = proj * view;
    CullCamera {
        cell,
        offset: [eye.x, eye.y, eye.z],
        view_proj: vp.cols,
        viewport_height: 1080.0,
        tan_half_fov_y: (fov_y * 0.5).tan(),
        near: DEFAULT_NEAR_PLANE_M,
        view_distance_m: DEFAULT_VIEW_DISTANCE_M,
        lod_error_px: 1.5,
    }
}

#[test]
fn hundred_thousand_instances_delta_cull_and_zero_false_negatives() {
    let mut scene = GpuScene::with_default_capacity();
    assert_eq!(scene.capacity(), MAX_GPU_INSTANCES);

    let mut handles = Vec::with_capacity(100_000);
    for i in 0_u32..100_000 {
        let bin = PipelineBin::ALL[usize::try_from(i % 4).unwrap_or(0)];
        let mesh_id = i % 50;
        let gx = i32::try_from(i % 200).unwrap_or(0) - 100;
        let gz = i32::try_from(i / 200).unwrap_or(0) - 250;
        let cell = [gx.div_euclid(16), gz.div_euclid(16)];
        let lx = f32::from(i16::try_from(gx.rem_euclid(16)).unwrap_or(0)) * 16.0;
        let lz = f32::from(i16::try_from(gz.rem_euclid(16)).unwrap_or(0)) * 16.0;
        let record = GpuInstanceRecord::new(
            cell,
            [lx, 0.0, lz],
            [0.0, 0.0, 0.0, 1.0],
            1.0,
            bin,
            true,
            true,
            mesh_id,
            mesh_id,
            2.0,
            3,
            0,
        );
        let handle = scene.add(record);
        assert!(handle.is_some());
        if let Some(h) = handle {
            handles.push(h);
        }
    }

    assert_eq!(scene.len(), 100_000);
    let initial_deltas = scene.take_deltas();
    assert_eq!(initial_deltas.len(), 100_000);
    assert!(scene.take_deltas().is_empty());

    // Move 500, hide 500, remove 500 -> verify coalesced delta tracking and handle stability.
    for h in &handles[0..500] {
        assert!(scene.update_transform(*h, [1, 0], [12.0, 3.0, -24.0], [0.0, 0.0, 0.0, 1.0], 1.5));
    }
    for h in &handles[500..1_000] {
        assert!(scene.set_visible(*h, false));
    }
    for h in &handles[1_000..1_500] {
        assert!(scene.remove(*h));
        assert!(scene.get(*h).is_none());
        assert!(!scene.set_visible(*h, true));
    }
    assert_eq!(scene.len(), 99_500);
    let edit_deltas = scene.take_deltas();
    assert_eq!(edit_deltas.len(), 1_500);

    // 50 meshes, each with 3 LOD levels.
    let lod_table = [
        MeshLodEntry {
            index_count: 3_000,
            first_index: 0,
            vertex_offset: 0,
            geometric_error: 0.0,
        },
        MeshLodEntry {
            index_count: 1_200,
            first_index: 3_000,
            vertex_offset: 0,
            geometric_error: 0.08,
        },
        MeshLodEntry {
            index_count: 300,
            first_index: 4_200,
            vertex_offset: 0,
            geometric_error: 0.40,
        },
    ];
    let mesh_lods: Vec<&[MeshLodEntry]> = (0..50).map(|_| lod_table.as_slice()).collect();

    // Sequence of camera cuts across directions and world cells.
    let cuts = [
        make_camera([0, 0], Vec3::new(0.0, 10.0, 0.0), Vec3::new(0.0, 10.0, -100.0)),
        make_camera([0, 0], Vec3::new(0.0, 10.0, 0.0), Vec3::new(100.0, 10.0, 0.0)),
        make_camera([0, 0], Vec3::new(0.0, 10.0, 0.0), Vec3::new(0.0, 10.0, 100.0)),
        make_camera([3, -2], Vec3::new(10.0, 25.0, 10.0), Vec3::new(-40.0, 0.0, -60.0)),
    ];

    let mut cull_state = CullState::default();
    let empty_hiz = HiZPyramid::empty(64, 36);

    for cam in &cuts {
        // On a camera cut, the Hi-Z pyramid is cleared to REVERSED_Z_CLEAR (0.0).
        let out = cull_cpu_reference(&scene, &mesh_lods, cam, &empty_hiz, &mut cull_state);
        assert!(
            out.active_bin_count() <= 16,
            "expected <= 16 draw bins, got {}",
            out.active_bin_count()
        );
        assert!(!out.visible_slots.is_empty());

        let gpu_visible: HashSet<u32> = out.visible_slots.iter().copied().collect();

        // Brute-force frustum check: verify 0 false negatives.
        let mut false_negatives = 0_usize;
        for (idx, rec) in scene.records().iter().enumerate() {
            if !rec.is_visible() {
                continue;
            }
            let pos = instance_relative_pos(rec, cam.cell);
            let scale = rec.scale().abs().max(1e-4);
            let radius = rec.bounds_radius * scale;
            let dx = pos[0] - cam.offset[0];
            let dy = pos[1] - cam.offset[1];
            let dz = pos[2] - cam.offset[2];
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist - radius <= cam.view_distance_m
                && sphere_in_frustum(&cam.view_proj, pos, radius)
            {
                let slot = u32::try_from(idx).unwrap_or(0);
                if !gpu_visible.contains(&slot) {
                    false_negatives += 1;
                }
            }
        }
        assert_eq!(false_negatives, 0, "camera cut produced false negatives");
    }

    // Steady frame on the last camera: pass 0 should draw all previously visible instances.
    let steady = cull_cpu_reference(&scene, &mesh_lods, &cuts[3], &empty_hiz, &mut cull_state);
    assert!(steady.pass0_count > 0);
    assert_eq!(steady.pass1_count, 0);

    // Projected-error LOD selection chooses finer LOD near and coarser LOD far.
    let near_lod = select_lod(&lod_table, 1.0, 5.0, &cuts[0], 0);
    let far_lod = select_lod(&lod_table, 1.0, 5_000.0, &cuts[0], 0);
    assert_eq!(near_lod, 0);
    assert_eq!(far_lod, 2);
}

#[test]
fn reversed_z_separates_five_cm_at_sixteen_km() {
    let proj = perspective_reversed_z(60.0_f32.to_radians(), 16.0 / 9.0, DEFAULT_NEAR_PLANE_M);
    let z_near = depth_at_distance(DEFAULT_NEAR_PLANE_M, DEFAULT_NEAR_PLANE_M);
    let z_inf = depth_at_distance(DEFAULT_NEAR_PLANE_M, f32::INFINITY);
    assert!((z_near - 1.0).abs() < 1e-6);
    assert_eq!(z_inf.to_bits(), REVERSED_Z_CLEAR.to_bits());

    let z1 = depth_at_distance(DEFAULT_NEAR_PLANE_M, 16_000.0);
    let z2 = depth_at_distance(DEFAULT_NEAR_PLANE_M, 16_000.05);
    assert!(z1 > z2, "5 cm separation at 16 km must be strictly distinct");
    assert!(z1.to_bits() > z2.to_bits());

    let c1 = project_view_point(&proj, [0.0, 0.0, -16_000.0]);
    let c2 = project_view_point(&proj, [0.0, 0.0, -16_000.05]);
    assert!((c1[2] / c1[3]) > (c2[2] / c2[3]));
}

#[test]
fn quat_smallest_three_and_f16_scale_round_trip() {
    let axes = [
        [1.0_f32, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.577_350_26, 0.577_350_26, 0.577_350_26],
        [-0.371_390_67, 0.742_781_34, -0.557_086],
    ];
    for axis in axes {
        for step in 0_u16..24 {
            let angle = f32::from(step) * (core::f32::consts::TAU / 24.0);
            let half = angle * 0.5;
            let (s, c) = half.sin_cos();
            let q = [axis[0] * s, axis[1] * s, axis[2] * s, c];

            let (packed, meta) = pack_quat(q);
            let unpacked = unpack_quat(packed, meta);
            let dot = (q[0] * unpacked[0]
                + q[1] * unpacked[1]
                + q[2] * unpacked[2]
                + q[3] * unpacked[3])
                .abs()
                .min(1.0);
            let angular_err = 2.0 * dot.acos();
            assert!(
                angular_err < 1e-3,
                "quat round-trip error {angular_err} rad exceeded 1e-3 for angle {angle}"
            );
        }
    }

    let scales = [0.0_f32, 0.01, 0.25, 0.5, 1.0, 1.5, 2.5, 10.0, 100.0, 512.0];
    for s in scales {
        let rt = f16_to_f32(f32_to_f16(s));
        let tol = (s * 1e-3).max(1e-5);
        assert!(
            (rt - s).abs() <= tol,
            "f16 round-trip for {s} produced {rt} (tol {tol})"
        );
    }
}

#[test]
fn tier0_shaders_compile_to_valid_spirv() {
    for (name, bytes) in [("scene_cull.comp", SCENE_CULL_SPV), ("scene_hiz.comp", SCENE_HIZ_SPV)] {
        assert!(bytes.len() >= 20, "{name} SPIR-V too short");
        assert_eq!(bytes.len() % 4, 0, "{name} SPIR-V not 4-byte aligned");
        let magic = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        assert_eq!(magic, 0x0723_0203, "{name} missing SPIR-V magic");
    }
}
