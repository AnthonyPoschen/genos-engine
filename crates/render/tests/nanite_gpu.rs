//! Live Vulkan GPU verification and benchmark for Phase 3 Nanite cluster culling
//! (`cluster_cull.comp`) on `Renderer::open_offscreen`.
//!
//! Runs on both discrete hardware (RTX 4070) and software Vulkan (lavapipe).

use genos_cook::build_cluster_dag;
use genos_load::{
    sha256, ClusterDag, ClusterLimits, ClusterStreamBudget, ClusterStreamPool, GltfMesh,
    GroupDeps, PageKey, PageRequest, Primitive, UploadOutcome, LIMITS_128_128, LIMITS_64_128,
    LIMITS_64_64,
};
use genos_math::{Mat4, Vec3};
use genos_render::gpu_scene::{GpuInstanceRecord, GpuScene, PipelineBin};
use genos_render::nanite_vis::{
    GbufferPixelWords, GpuClusterRecord, NaniteMaterialDesc, GBUF_STRIDE, INVALID_GPU_ID,
};
use genos_render::reversed_z::{perspective_reversed_z, DEFAULT_NEAR_PLANE_M};
use genos_render::{
    NaniteClusterVertex, NaniteFullFrameInput, NaniteGpuFrameInput, Renderer,
};

fn look_at_rh(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
    let f = (target - eye).normalize();
    let s = f.cross(up).normalize();
    let u = s.cross(f);
    Mat4::from_cols([
        s.x, u.x, -f.x, 0.0, s.y, u.y, -f.y, 0.0,
        s.z, u.z, -f.z, 0.0, -s.dot(eye), -u.dot(eye), f.dot(eye), 1.0,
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
            indices.extend_from_slice(&[i0, i1, i2, i1, i3, i2]);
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
                    [0, 0], [x, y, z], [0.0, 0.0, 0.0, 1.0], 1.0,
                    PipelineBin::Opaque, true, false, 0, 0, 1.0, 1, 0,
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
        assert!(visible > 0, "{label}: expected non-zero visible clusters (hw={}, sw={})", report.hw_draw_count, report.sw_cluster_count);
        assert!(report.cull_gpu_ms.is_finite() && report.cull_gpu_ms >= 0.0, "{label}: bad cull_gpu_ms={}", report.cull_gpu_ms);
        assert!(report.total_gpu_ms.is_finite() && report.total_gpu_ms >= 0.0, "{label}: bad total_gpu_ms={}", report.total_gpu_ms);
    }
}

fn flatten_dag_for_gpu(
    dag: &ClusterDag,
) -> (Vec<GpuClusterRecord>, Vec<NaniteClusterVertex>, Vec<u32>) {
    let mut clusters = Vec::with_capacity(dag.clusters.len());
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    for header in &dag.clusters {
        let Some(page) = dag.page(header.page_id) else {
            continue;
        };
        let v_start = usize::try_from(header.vertex_offset).unwrap_or(0);
        let v_count = usize::from(header.vertex_count);
        let i_start = usize::try_from(header.triangle_offset.saturating_mul(3)).unwrap_or(0);
        let i_count = usize::from(header.triangle_count).saturating_mul(3);

        let gpu_v_off = u32::try_from(vertices.len()).unwrap_or(0);
        let gpu_i_off = u32::try_from(indices.len()).unwrap_or(0);

        for local in 0..v_count {
            let idx = v_start.saturating_add(local);
            let pos = page
                .positions_q
                .get(idx)
                .map_or([0.0; 3], |&q| page.dequantize(q));
            let nrm = page.normals.get(idx).copied().unwrap_or([0.0, 1.0, 0.0]);
            let uv = page.uvs.get(idx).copied().unwrap_or([0.0, 0.0]);
            vertices.push(NaniteClusterVertex::new(pos, nrm, uv));
        }
        if let Some(slice) = page.indices.get(i_start..i_start.saturating_add(i_count)) {
            indices.extend_from_slice(slice);
        }

        let child_group_id = if header.is_leaf { INVALID_GPU_ID } else { header.group_id };
        let mut rec = GpuClusterRecord::from_header(header, 0, child_group_id);
        rec.vertex_offset = gpu_v_off;
        rec.index_offset = gpu_i_off;
        clusters.push(rec);
    }
    (clusters, vertices, indices)
}

fn make_brick_atlas_rgba8(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(usize::try_from(width.saturating_mul(height).saturating_mul(4)).unwrap_or(0));
    for y in 0..height {
        let shift = if ((y / 8) & 1) == 0 { 0 } else { 8 };
        for x in 0..width {
            if ((x + shift) % 16) == 0 || (y % 8) == 0 {
                out.extend_from_slice(&[205, 198, 186, 255]);
            } else {
                let jitter = u8::try_from((x.wrapping_mul(17) ^ y.wrapping_mul(31)) & 0x1F).unwrap_or(0);
                out.extend_from_slice(&[175_u8.saturating_add(jitter), 78_u8.saturating_add(jitter / 2), 52_u8.saturating_add(jitter / 3), 255]);
            }
        }
    }
    out
}

fn build_256_rotated_scaled_scene() -> GpuScene {
    let mut scene = GpuScene::new(256);
    for idx in 0_u32..256 {
        let gx = i32::try_from(idx % 16).unwrap_or(0);
        let gy = i32::try_from((idx / 16) % 4).unwrap_or(0);
        let gz = i32::try_from(idx / 64).unwrap_or(0);
        let x = (f32::from(i16::try_from(gx).unwrap_or(0)) - 7.5) * 2.4;
        let y = (f32::from(i16::try_from(gy).unwrap_or(0)) - 1.5) * 2.6;
        let z = (f32::from(i16::try_from(gz).unwrap_or(0)) - 1.5) * 2.8;
        let angle = f32::from(u16::try_from(idx).unwrap_or(0)) * 0.37;
        let (s, c) = (angle * 0.5).sin_cos();
        let quat = [0.0, s, 0.0, c];
        let scale = 0.7 + f32::from(u8::try_from(idx % 5).unwrap_or(0)) * 0.12;
        let rec = GpuInstanceRecord::new(
            [0, 0], [x, y, z], quat, scale,
            PipelineBin::Opaque, true, false, 0, 0, 1.0, 1, 0,
        );
        let _ = scene.add(rec);
    }
    scene
}

fn write_uncompressed_png(path: &std::path::Path, width: u32, height: u32, rgb: &[u8]) {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFF_u32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if (crc & 1) != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }
    fn adler32(data: &[u8]) -> u32 {
        let (mut s1, mut s2) = (1_u32, 0_u32);
        for &b in data {
            s1 = (s1 + u32::from(b)) % 65_521;
            s2 = (s2 + s1) % 65_521;
        }
        (s2 << 16) | s1
    }
    fn push_chunk(out: &mut Vec<u8>, kind: [u8; 4], payload: &[u8]) {
        out.extend_from_slice(&u32::try_from(payload.len()).unwrap_or(0).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(&kind);
        out.extend_from_slice(payload);
        out.extend_from_slice(&crc32(&out[start..]).to_be_bytes());
    }
    let row_bytes = usize::try_from(width).unwrap_or(0).saturating_mul(3);
    let mut raw = Vec::with_capacity(usize::try_from(height).unwrap_or(0) * (row_bytes + 1));
    for y in 0..usize::try_from(height).unwrap_or(0) {
        raw.push(0);
        raw.extend_from_slice(&rgb[y * row_bytes..(y + 1) * row_bytes]);
    }
    let mut zlib = Vec::with_capacity(raw.len() + raw.len() / 65_535 * 5 + 16);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut pos = 0;
    while pos < raw.len() {
        let len = (raw.len() - pos).min(65_535);
        let len_u16 = u16::try_from(len).unwrap_or(0);
        zlib.push(u8::from(pos + len == raw.len()));
        zlib.extend_from_slice(&len_u16.to_le_bytes());
        zlib.extend_from_slice(&(!len_u16).to_le_bytes());
        zlib.extend_from_slice(&raw[pos..pos + len]);
        pos += len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut png = Vec::with_capacity(zlib.len() + 128);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = [0_u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 2;
    push_chunk(&mut png, *b"IHDR", &ihdr);
    push_chunk(&mut png, *b"IDAT", &zlib);
    push_chunk(&mut png, *b"IEND", &[]);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, png);
}

#[test]
fn nanite_full_gpu_pipeline_cull_raster_classify_shade_and_stream() {
    let width = 1280_u32;
    let height = 720_u32;
    let Ok(mut renderer) = Renderer::open_offscreen(width, height) else {
        panic!("Renderer::open_offscreen(1280, 720) failed");
    };

    let sphere = make_uv_sphere_mesh(24, 48);
    let dag = build_cluster_dag(&sphere, LIMITS_128_128);
    let (clusters, vertices, indices) = flatten_dag_for_gpu(&dag);
    assert!(!clusters.is_empty());
    assert!(!vertices.is_empty());
    assert!(!indices.is_empty());

    let atlas_w = 64_u32;
    let atlas_h = 64_u32;
    let atlas_rgba = make_brick_atlas_rgba8(atlas_w, atlas_h);
    let materials = [NaniteMaterialDesc {
        base_color_factor: [1.0, 1.0, 1.0, 0.0],
        emissive_rm: [
            0.0,
            0.0,
            0.0,
            NaniteMaterialDesc::pack_rm_flags(
                0.55,
                0.1,
                genos_render::MAT_BASE | genos_render::MAT_PBR,
                false,
            ),
        ],
        color_atlas_rect: [0.0, 0.0, 64.0, 64.0],
        normal_atlas_rect: [0.0; 4],
        occlusion_atlas_rect: [0.0; 4],
        extra_flags: [genos_render::MAT_BASE | genos_render::MAT_PBR, 0, 0, 0],
    }];

    let scene = build_256_rotated_scaled_scene();
    assert_eq!(scene.records().len(), 256);

    let eye = Vec3::new(0.0, 6.0, 26.0);
    let target = Vec3::new(0.0, 0.0, 0.0);
    let fov_y = 60.0_f32.to_radians();
    let aspect = 1280.0_f32 / 720.0_f32;
    let proj = Mat4::from_cols(perspective_reversed_z(fov_y, aspect, DEFAULT_NEAR_PLANE_M));
    let view = look_at_rh(eye, target, Vec3::new(0.0, 1.0, 0.0));
    let vp = proj * view;

    let input = NaniteFullFrameInput {
        width,
        height,
        instances: scene.records(),
        clusters: &clusters,
        vertices: &vertices,
        indices: &indices,
        materials: &materials,
        color_atlas_rgba: Some((&atlas_rgba, atlas_w, atlas_h)),
        view_proj: vp.cols,
        eye: [eye.x, eye.y, eye.z],
        lod_error_px: 1.0,
        sw_raster_tri_px: 1.0e9,
        readback_gbuf: true,
    };

    let report = match renderer.run_nanite_full_gpu(&input, 60) {
        Ok(report) => report,
        Err(err) => panic!("run_nanite_full_gpu failed: {err}"),
    };

    println!(
        "NANITE_FULL_GPU device={:?} sw_clusters={} hw_draws={} visible_px={} shaded_gbuf_px={} page_reqs={} cull_ms={:.4} sw_raster_ms={:.4} classify_ms={:.4} shade_ms={:.4} total_gpu_ms={:.4}",
        report.device_name,
        report.sw_cluster_count,
        report.hw_draw_count,
        report.visible_pixels,
        report.shaded_gbuf_pixels,
        report.page_request_count,
        report.cull_ms,
        report.sw_raster_ms,
        report.classify_ms,
        report.shade_ms,
        report.total_gpu_ms,
    );

    assert!(report.sw_cluster_count > 0, "expected sw_cluster_count > 0");
    assert!(
        report.shaded_gbuf_pixels > 10_000,
        "expected > 10_000 shaded G-buffer pixels, got {}",
        report.shaded_gbuf_pixels
    );

    let pixel_count = usize::try_from(width * height).unwrap_or(0);
    assert_eq!(report.gbuf_words.len(), pixel_count * GBUF_STRIDE);

    let mut rgb = vec![0_u8; pixel_count * 3];
    let mut valid_samples = 0_u32;
    let sun = Vec3::new(0.55, 0.72, 0.42).normalize();
    for px in 0..pixel_count {
        let base = px * GBUF_STRIDE;
        let w = [
            report.gbuf_words[base],
            report.gbuf_words[base + 1],
            report.gbuf_words[base + 2],
            report.gbuf_words[base + 3],
            report.gbuf_words[base + 4],
            report.gbuf_words[base + 5],
        ];
        if w[0] == u32::MAX || w[5] == u32::MAX || w[5] == 0 {
            rgb[px * 3] = 24;
            rgb[px * 3 + 1] = 32;
            rgb[px * 3 + 2] = 48;
            continue;
        }
        let g = GbufferPixelWords(w);
        let dist = g.distance_m();
        let n = g.normal();
        let n_len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let alb = g.albedo();
        let flags = (w[4] >> 24) & 3;
        let obj_id = g.object_id();
        assert!(dist.is_finite() && dist > 0.0 && dist < 10_000.0, "bad dist {dist}");
        assert!((n_len - 1.0).abs() < 0.05, "non-unit normal len {n_len}");
        assert_eq!(flags, 3, "expected GBUF_FLAG_BASE | GBUF_FLAG_PBR");
        assert!((1..=256).contains(&obj_id), "object_id {obj_id} out of 1..=256");
        if alb[0] + alb[1] + alb[2] > 0.05 {
            valid_samples = valid_samples.saturating_add(1);
        }

        let ndl = (n[0] * sun.x + n[1] * sun.y + n[2] * sun.z).max(0.0);
        let hemi = 0.25 + 0.25 * (n[1] * 0.5 + 0.5);
        let lit = hemi + 0.85 * ndl;
        let to_srgb = |c: f32| -> u8 {
            let v = (c * lit).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0;
            u8::try_from(genos_math::floor_i32(f64::from(v) + 0.5).clamp(0, 255)).unwrap_or(0)
        };
        rgb[px * 3] = to_srgb(alb[0]);
        rgb[px * 3 + 1] = to_srgb(alb[1]);
        rgb[px * 3 + 2] = to_srgb(alb[2]);
    }
    assert!(valid_samples > 10_000, "expected > 10_000 non-black textured pixels");

    let png_path = std::path::Path::new("./genos-debug/nanite-gpu/rtx4070_full_chain.png");
    write_uncompressed_png(png_path, width, height, &rgb);
    assert!(png_path.exists(), "expected visual proof PNG at {}", png_path.display());

    // Post-fence ClusterStreamPool feedback integration check.
    let mut pool = ClusterStreamPool::new(ClusterStreamBudget::default());
    let asset_id = [0x42_u8; 32];
    let root_bytes = u64::try_from(dag.root_page.encoded_byte_size().max(64)).unwrap_or(64);
    let _gen = pool.admit_asset(
        asset_id,
        0,
        root_bytes,
        vec![GroupDeps {
            group_id: 1,
            parent_group_id: Some(0),
            required_pages: vec![1],
        }],
    );
    let payload = vec![0xAB_u8; 256];
    let checksum = sha256(&payload);
    let key = PageKey { asset_id, page_id: 1 };
    pool.submit_feedback(
        1,
        &[PageRequest {
            key,
            group_id: 1,
            priority: 10.0 + f32::from(u16::try_from(report.page_request_count.min(1000)).unwrap_or(0)),
            byte_size: 256,
        }],
    );
    let tasks = pool.schedule_uploads(1);
    assert_eq!(tasks.len(), 1);
    let outcome = pool.complete_upload(1, tasks[0].key, tasks[0].generation, checksum, checksum);
    assert_eq!(outcome, UploadOutcome::GroupActivated { group_id: 1 });
}

#[test]
fn software_raster_keeps_shared_edges_at_subpixel_and_wide_spans() -> Result<(), String> {
    let mut renderer = Renderer::open_offscreen(128, 128)?;
    let instance = GpuInstanceRecord::new(
        [0, 0], [0., 0., -4.], [0., 0., 0., 1.], 1.,
        PipelineBin::Opaque, true, false, 0, 0, 1., 1, 0,
    );
    let sphere = [0., 0., 0., 1.5];
    let cluster = GpuClusterRecord {
        bounds_center_radius: sphere,
        self_group_bounds_center_radius: sphere,
        parent_bounds_center_radius: sphere,
        cone_apex_self_error: [0.; 4],
        cone_axis_cutoff: [0.; 4],
        parent_error: f32::MAX,
        page_id: 0,
        child_group_id: INVALID_GPU_ID,
        material_id: 0,
        vertex_offset: 0,
        index_offset: 0,
        tri_and_vert_count: 2 | (4 << 16),
        asset_and_mip: 0,
    };
    // The diagonal passes through pixel centres. The last two projections
    // straddle the 32-bit edge accumulator limit, clipped to the same view.
    for (span, expected) in [(0.75, 0), (2., 4), (32., 1024), (2047., 16384), (2048., 16384)] {
        let mut projection = perspective_reversed_z(90_f32.to_radians(), 1., 0.1);
        projection[0] = span / 32.;
        projection[5] = span / 32.;
        let vertices = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]]
            .map(|[x, y]| NaniteClusterVertex::new([x, y, 0.], [0., 0., 1.], [0.; 2]));
        let report = renderer.run_nanite_full_gpu(&NaniteFullFrameInput {
            width: 128,
            height: 128,
            instances: &[instance],
            clusters: &[cluster],
            vertices: &vertices,
            indices: &[0, 1, 2, 0, 2, 3],
            materials: &[],
            color_atlas_rgba: None,
            view_proj: projection,
            eye: [0.; 3],
            lod_error_px: 1.,
            sw_raster_tri_px: 1.0e9,
            readback_gbuf: false,
        }, 1)?;
        assert_eq!(report.sw_cluster_count, 1);
        assert_eq!(report.visible_pixels, expected, "projected span {span}");
    }
    Ok(())
}
