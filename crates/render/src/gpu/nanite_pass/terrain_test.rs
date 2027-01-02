use super::{NaniteGpuFrameInput, Renderer};
use crate::{
    Bounds,
    nanite_vis::{GpuClusterRecord, GpuInstanceTransform},
    reversed_z::perspective_reversed_z,
};

#[test]
fn gpu_filters_subpixel_terrain_and_keeps_zoomed_placements() -> Result<(), String> {
    let mut renderer = Renderer::open_offscreen(256, 128)?;
    let clusters = [test_cluster()];
    let mut pass = std::mem::take(&mut renderer.gpu.nanite_pass);
    let mut check = |depth: f32, x: f32, fov: f32, terrain: bool| {
        let input = NaniteGpuFrameInput {
            width: 256,
            height: 128,
            instances: &[],
            clusters: &clusters,
            view_proj: perspective_reversed_z(fov.to_radians(), 2., 0.1),
            eye: [0.; 3],
            lod_error_px: 1.,
            sw_raster_tri_px: 16.,
        };
        let mut instance = GpuInstanceTransform {
            col3: [x, 0., -depth, 1.],
            ..Default::default()
        };
        if terrain {
            instance = instance.with_terrain_bounds(Bounds {
                center: [x, 0., -depth],
                half: [0.5; 3],
            });
        }
        let report =
            renderer
                .gpu
                .execute_cull_only(&mut pass, &input, &[instance], 1, String::new());
        report.map(|r| r.hw_draw_count + r.sw_cluster_count)
    };
    let counts = [
        check(300., 0., 60., false),
        check(300., 0., 60., true),
        check(300., 0., 10., true),
        check(10., 0., 60., true),
        check(10., 100., 60., true),
    ];
    renderer.gpu.nanite_pass = pass;
    assert_eq!(counts, [Ok(1), Ok(0), Ok(1), Ok(1), Ok(0)]);
    Ok(())
}

fn test_cluster() -> GpuClusterRecord {
    let sphere = [0., 0., 0., 0.5];
    GpuClusterRecord {
        bounds_center_radius: sphere,
        self_group_bounds_center_radius: sphere,
        parent_bounds_center_radius: sphere,
        cone_apex_self_error: [0.; 4],
        cone_axis_cutoff: [0.; 4],
        parent_error: f32::MAX,
        page_id: 0,
        child_group_id: u32::MAX,
        material_id: 0,
        vertex_offset: 0,
        index_offset: 0,
        tri_and_vert_count: 1 | (3 << 16),
        asset_and_mip: 0,
    }
}

#[test]
fn gpu_selects_lod_per_rigid_instance_of_a_shared_mesh() -> Result<(), String> {
    let mut renderer = Renderer::open_offscreen(256, 128)?;
    let mut pass = std::mem::take(&mut renderer.gpu.nanite_pass);
    let mut parent = test_cluster();
    parent.cone_apex_self_error[3] = 0.2;
    parent.child_group_id = 0;
    parent.asset_and_mip = 1;
    let child = GpuClusterRecord {
        parent_error: parent.cone_apex_self_error[3],
        tri_and_vert_count: GpuClusterRecord::pack_tri_vert_count(4, 6),
        ..test_cluster()
    };
    let clusters = [parent, child, child];
    let placement = |x| GpuInstanceTransform {
        col3: [x, 0., -16., 1.],
        ..Default::default()
    };
    let left = placement(-1.);
    let right = placement(1.);
    let coarse = left.with_rigid_lod_scale(0.5);
    let fine = right.with_rigid_lod_scale(2.);

    // Parent error projects to 1.43 px. The parent routes to hardware
    // and its two denser children route to software.
    for (lod_error_px, instances, expected) in [
        (1., [left, right], (0, 4)),
        (1., [coarse, right], (1, 2)),
        (2., [left, right], (2, 0)),
        (2., [left, fine], (1, 2)),
        (1., [coarse.with_skin(7, 1), right], (0, 4)),
    ] {
        let input = NaniteGpuFrameInput {
            width: 256,
            height: 128,
            instances: &[],
            clusters: &clusters,
            view_proj: perspective_reversed_z(60_f32.to_radians(), 2., 0.1),
            eye: [0.; 3],
            lod_error_px,
            sw_raster_tri_px: 16.,
        };
        let result = renderer
            .gpu
            .execute_cull_only(&mut pass, &input, &instances, 1, String::new())?;
        assert_eq!(
            (result.hw_draw_count, result.sw_cluster_count),
            expected,
            "LOD error {lod_error_px} px, instances {instances:?}",
        );
    }
    renderer.gpu.nanite_pass = pass;
    Ok(())
}

#[test]
fn software_clusters_keep_pixel_hits_wind_and_zoom() -> Result<(), String> {
    use crate::nanite_world::NANITE_INST_FLAG_WIND_BOUNDS;
    let mut renderer = Renderer::open_offscreen(256, 128)?;
    let mut pass = std::mem::take(&mut renderer.gpu.nanite_pass);
    let clusters = [test_cluster()];
    // At 90 degrees and 256 m depth, each pixel is 4 m wide. The
    // optical axis passes through the corner shared by four pixels.
    let mut check = |[x, y]: [f32; 2], fov: f32, shift: f32, sw: f32| {
        let mut instance = GpuInstanceTransform {
            col3: [x, y, -256., 1.],
            ..Default::default()
        };
        instance.col1[3] = f32::from_bits(NANITE_INST_FLAG_WIND_BOUNDS << 16);
        instance.meta[2] = 0;
        instance.meta[3] = shift.to_bits();
        let input = NaniteGpuFrameInput {
            width: 256,
            height: 128,
            instances: &[],
            clusters: &clusters,
            view_proj: perspective_reversed_z(fov.to_radians(), 2., 0.1),
            eye: [0.; 3],
            lod_error_px: 1.,
            sw_raster_tri_px: sw,
        };
        let report =
            renderer
                .gpu
                .execute_cull_only(&mut pass, &input, &[instance], 1, String::new());
        report.map(|r| r.hw_draw_count + r.sw_cluster_count)
    };
    for (xy, fov, shift, sw, expected) in [
        ([0.; 2], 90., 0., 16., 0),
        ([2.; 2], 90., 0., 16., 1),
        ([1.4, 2.], 90., 0., 16., 1),
        ([1.4; 2], 90., 0., 16., 0),
        ([1.4; 2], 90., 0.4, 16., 1),
        ([1.55; 2], 90., 0., 16., 1),
        ([0.; 2], 90., 2., 16., 1),
        ([0.; 2], 10., 0., 16., 1),
        ([0.; 2], 90., 0., 0., 1),
    ] {
        assert_eq!(
            check(xy, fov, shift, sw),
            Ok(expected),
            "centre {xy:?}, fov {fov}, wind {shift}, split {sw}",
        );
    }
    renderer.gpu.nanite_pass = pass;
    Ok(())
}

#[test]
fn software_plants_keep_coverage_and_depth_in_mixed_queues() -> Result<(), String> {
    use super::{NaniteClusterVertex, NaniteFullFrameInput};
    use crate::foliage::nanite_foliage::{NANITE_INST_FLAG_TWO_SIDED, NANITE_INST_FLAG_WIND_MAT4};
    use crate::nanite_world::NANITE_INST_FLAG_WIND_BOUNDS;

    let mut renderer = Renderer::open_offscreen(128, 128)?;
    let mut pass = std::mem::take(&mut renderer.gpu.nanite_pass);
    let mut cluster = test_cluster();
    cluster.tri_and_vert_count = 2 | (6 << 16);
    let mut vertices = [
        [-0.25, -0.25], [0.25, -0.25], [0.25, 0.25],
        [-0.25, -0.25], [0.25, 0.25], [-0.25, 0.25],
    ].map(|[x, y]| {
        let mut v = NaniteClusterVertex::new([x, y, 0.], [0., 0., 1.], [0.; 2]);
        v.color_skin[3] = 255;
        v
    });
    for v in &mut vertices[3..] {
        v.color_skin[0] = 0xff00_ff00;
    }
    let indices = crate::foliage::nanite_foliage::visibility::pack(
        std::slice::from_mut(&mut cluster), &vertices, &[0, 1, 2, 3, 4, 5],
    );
    let input = NaniteFullFrameInput {
        width: 128,
        height: 128,
        instances: &[],
        clusters: &[cluster],
        vertices: &vertices,
        indices: &indices,
        materials: &[],
        color_atlas_rgba: None,
        view_proj: perspective_reversed_z(90_f32.to_radians(), 1., 0.1),
        eye: [0.; 3],
        lod_error_px: 1.,
        sw_raster_tri_px: 1.0e9,
        readback_gbuf: true,
    };
    let positions = [
        (-0.75, -4.), (0.75, -4.), (0.375, -2.),
        (-20., -32.), (-16., -32.), (16., -32.), (20., -32.),
    ];
    let mut draw = |bounded: [bool; 7]| {
        let instances: [_; 7] = std::array::from_fn(|i| {
            let (x, z) = positions[i];
            let mut instance = GpuInstanceTransform {
                col3: [x, 0., z, 1.],
                ..Default::default()
            };
            let mut flags = NANITE_INST_FLAG_TWO_SIDED | NANITE_INST_FLAG_WIND_MAT4;
            if bounded[i] {
                flags |= NANITE_INST_FLAG_WIND_BOUNDS;
            }
            instance.col1[3] = f32::from_bits(flags << 16);
            instance.meta[2] = 0;
            instance.with_skin(0, 1)
        });
        renderer
            .gpu
            .execute_full_chain(&mut pass, &input, &instances, 1, String::new())
    };
    // The near 16 x 16 square hides the right 8 x 8 square. The left square stays visible.
    let reference = draw([false; 7])?;
    assert_eq!(reference.shaded_gbuf_pixels, 8 * 8 + 16 * 16 + 4);
    for bounded in [
        [true; 7],
        [true, true, false, false, false, false, false],
        [false, false, true, true, true, true, true],
    ] {
        let result = draw(bounded)?;
        assert_eq!(result.sw_cluster_count, 7);
        assert!(result.gbuf_words == reference.gbuf_words, "wind bounds {bounded:?}");
    }
    renderer.gpu.nanite_pass = pass;
    Ok(())
}

#[test]
fn crown_detail_tracks_the_first_frame_after_turning_around() -> Result<(), String> {
    use crate::{World, foliage::Plant};
    use genos_scene::{Camera, Floor, Scene, Vec3};

    let mut renderer = Renderer::open_offscreen(256, 128)?;
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 1.,
        half_z: 1.,
        color: [0.; 3],
    }));
    let vertices = [[0., 0., 0.], [1., 0., 0.], [0., 1., 1.]].repeat(256);
    let count = vertices.len();
    world.add_plants(
        vertices,
        vec![[0., 1., 0.]; count],
        vec![[0.1, 0.6, 0.1]; count],
        &[Plant { root: Vec3::ZERO, height: 3., yaw: 0. }],
    )?;

    // The cold draw uses the mesh. Once ready, the very first frame
    // looking the other way has to select the opposite view of the crown.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        renderer.draw(&world, &Camera::new(0., 155., 0.), true)?;
        let buffers = &renderer.gpu.nanite_pass.bufs;
        if buffers.uploaded_voxel_count > 0 {
            break;
        }
        assert!(buffers.uploaded_candidate_count > 0, "tree lost while preparing its billboard");
        assert!(std::time::Instant::now() < deadline, "crown billboard never became ready");
    }
    // An uninitialised view points down -Z. That gives the right result
    // from the first position but sends the far crown through as triangles
    // when looking back at it from the opposite side.
    let turn = std::f32::consts::PI;
    for (z, yaw, crowns) in [(155., 0., 1), (-155., turn, 1), (-16., turn, 0)] {
        renderer.draw(&world, &Camera::new(0., z, yaw), true)?;
        let buffers = &renderer.gpu.nanite_pass.bufs;
        assert_eq!(buffers.uploaded_voxel_count, crowns, "camera at z={z}");
        if crowns == 0 {
            assert!(buffers.uploaded_candidate_count > 0, "nearby tree lost its mesh");
        }
    }
    Ok(())
}

#[test]
fn uncovered_branches_match_the_first_unoccluded_frame() -> Result<(), String> {
    use crate::{DebugView, ViewMode, World, foliage::Plant};
    use genos_scene::{Camera, Floor, Scene, Vec3};

    let mut renderer = Renderer::open_offscreen(256, 128)?;
    renderer.set_debug_view(DebugView { mode: ViewMode::Albedo, lamp: 0 });
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO, half_x: 1., half_z: 1., color: [0.; 3],
    }));
    let mut sheet = |steps: u16, color, copies: &[Plant]| {
        let mut vertices = Vec::new();
        for y in 0..steps {
            for x in 0..steps {
                let p = |dx, dy| [
                    f32::from(x + dx) / f32::from(steps) - 0.5,
                    f32::from(y + dy) / f32::from(steps),
                    0.,
                ];
                vertices.extend([p(0,0),p(1,0),p(0,1),p(0,1),p(1,0),p(1,1)]);
            }
        }
        let n = vertices.len();
        world.add_plants(vertices, vec![[0., 0., 1.]; n], vec![color; n], copies)
    };
    let plants: [_; 12] = std::array::from_fn(|i| Plant {
        root: Vec3::new(f32::from(u16::try_from(i).unwrap()) - 5.5, 1., 0.),
        height: 0.95,
        yaw: 0.,
    });
    sheet(32, [0., 1., 0.], &plants)?;
    let wall = sheet(1, [1., 0., 0.], &[Plant {
        root: Vec3::new(0., -3., 4.), height: 10., yaw: 0.,
    }])?;
    let camera = Camera::new(0., 8., 0.);
    let mut draw = |world: &World, use_depth: bool| -> Result<Vec<bool>, String> {
        renderer.gpu.nanite_pass.hiz_disabled = !use_depth;
        let image = renderer.draw(world, &camera, true)?.unwrap();
        Ok(image.chunks_exact(4).map(|p| p[1] > 150 && p[0] < 50 && p[2] < 50).collect())
    };
    world.objects[wall].hidden = true;
    let reference = draw(&world, false)?;
    let green = reference.iter().filter(|&&p| p).count();
    assert!(green > 400, "missing reference foliage ({green} pixels)");
    world.objects[wall].hidden = false;
    for _ in 0..2 {
        let covered = draw(&world, true)?;
        assert!(!covered.contains(&true), "wall must hide every branch");
    }
    world.objects[wall].hidden = true;
    let first = draw(&world, true)?;
    assert!(first == reference, "the previous occluder left a hole");
    Ok(())
}
