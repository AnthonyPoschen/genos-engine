//! Live Vulkan GPU verification and benchmark for Phase 3 Nanite cluster culling
//! (`cluster_cull.comp`) on `Renderer::open_offscreen`.
//!
//! Runs on both discrete hardware (RTX 4070) and software Vulkan (lavapipe).

use genos_cook::build_cluster_dag;
use genos_load::{
    ClusterDag, ClusterLimits, GltfMesh, Primitive, LIMITS_128_128, LIMITS_64_128, LIMITS_64_64,
};
use genos_math::{Mat4, Vec3};
use genos_render::gpu_scene::{GpuInstanceRecord, GpuScene, PipelineBin};
use genos_render::nanite_vis::{GpuClusterRecord, INVALID_GPU_ID};
use genos_render::reversed_z::{perspective_reversed_z, DEFAULT_NEAR_PLANE_M};
use genos_render::{NaniteGpuFrameInput, Renderer};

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

fn make_uv_sphere_mesh(rings: u16, sectors: u16) -> GltfMesh {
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
            positions.push([nx, ny, nz]);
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
            indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
        }
    }

    GltfMesh {
        name: Some("uv_sphere".to_string()),
        primitives: vec![Primitive {
            positions,
            normals,
            texcoords,
            indices,
            material: Some(0),
            ..Primitive::default()
        }],
    }
}

fn dag_to_gpu_clusters(dag: &ClusterDag) -> Vec<GpuClusterRecord> {
    dag.clusters
        .iter()
        .map(|header| {
            let child_group_id = if header.is_leaf {
                INVALID_GPU_ID
            } else {
                header.group_id
            };
            GpuClusterRecord::from_header(header, 0, child_group_id)
        })
        .collect()
}

fn build_thousand_instance_scene() -> GpuScene {
    let mut scene = GpuScene::new(1024);
    for ix in 0..10_i32 {
        for iy in 0..10_i32 {
            for iz in 0..10_i32 {
                let x = (f32::from(i16::try_from(ix).unwrap_or(0)) - 4.5) * 3.0;
                let y = (f32::from(i16::try_from(iy).unwrap_or(0)) - 4.5) * 3.0;
                let z = (f32::from(i16::try_from(iz).unwrap_or(0)) - 4.5) * 3.0;
                let rec = GpuInstanceRecord::new(
                    [0, 0],
                    [x, y, z],
                    [0.0, 0.0, 0.0, 1.0],
                    1.0,
                    PipelineBin::Opaque,
                    true,
                    false,
                    0,
                    0,
                    1.0,
                    1,
                    0,
                );
                let _ = scene.add(rec);
            }
        }
    }
    scene
}

#[test]
fn nanite_cluster_cull_gpu_benchmark() {
    let width = 1280_u32;
    let height = 720_u32;
    let Ok(mut renderer) = Renderer::open_offscreen(width, height) else {
        panic!("Renderer::open_offscreen(1280, 720) failed");
    };

    let sphere = make_uv_sphere_mesh(24, 48);
    let scene = build_thousand_instance_scene();
    assert_eq!(scene.records().len(), 1000);

    let eye = Vec3::new(0.0, 12.0, 45.0);
    let target = Vec3::new(0.0, 0.0, 0.0);
    let fov_y = 60.0_f32.to_radians();
    let aspect = 1280.0_f32 / 720.0_f32;
    let proj = Mat4::from_cols(perspective_reversed_z(fov_y, aspect, DEFAULT_NEAR_PLANE_M));
    let view = look_at_rh(eye, target, Vec3::new(0.0, 1.0, 0.0));
    let vp = proj * view;

    let configs: [(&str, ClusterLimits); 3] = [
        ("64v/64t", LIMITS_64_64),
        ("64v/128t", LIMITS_64_128),
        ("128v/128t", LIMITS_128_128),
    ];

    for (label, limits) in configs {
        let dag = build_cluster_dag(&sphere, limits);
        let clusters = dag_to_gpu_clusters(&dag);
        assert!(
            !clusters.is_empty(),
            "{label}: DAG produced zero clusters"
        );

        let input = NaniteGpuFrameInput {
            width,
            height,
            instances: scene.records(),
            clusters: &clusters,
            view_proj: vp.cols,
            eye: [eye.x, eye.y, eye.z],
            lod_error_px: 1.0,
            sw_raster_tri_px: 16.0,
        };

        let report = match renderer.run_nanite_cull_gpu(&input, 60) {
            Ok(report) => report,
            Err(err) => panic!("{label}: run_nanite_cull_gpu failed: {err}"),
        };

        let visible = report.hw_draw_count.saturating_add(report.sw_cluster_count);
        println!(
            "NANITE_GPU {label} device={:?} clusters_per_mesh={} total_clusters={} dispatches={} cull_gpu_ms={:.4} total_gpu_ms={:.4} hw_draws={} sw_clusters={} page_requests={}",
            report.device_name,
            clusters.len(),
            clusters.len() * scene.records().len(),
            report.dispatches_run,
            report.cull_gpu_ms,
            report.total_gpu_ms,
            report.hw_draw_count,
            report.sw_cluster_count,
            report.page_request_count,
        );

        assert_eq!(report.dispatches_run, 60);
        assert!(
            visible > 0,
            "{label}: expected non-zero visible clusters (hw={}, sw={})",
            report.hw_draw_count,
            report.sw_cluster_count
        );
        assert!(
            report.cull_gpu_ms.is_finite() && report.cull_gpu_ms >= 0.0,
            "{label}: non-finite or negative cull_gpu_ms={}",
            report.cull_gpu_ms
        );
        assert!(
            report.total_gpu_ms.is_finite() && report.total_gpu_ms >= 0.0,
            "{label}: non-finite or negative total_gpu_ms={}",
            report.total_gpu_ms
        );
    }
}
