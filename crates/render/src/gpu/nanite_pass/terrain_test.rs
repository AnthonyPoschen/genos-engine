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
