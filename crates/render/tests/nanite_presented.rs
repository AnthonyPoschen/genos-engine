//! Presented-frame gate for live GPU-driven Nanite rendering through Lighting v3.
//!
//! Renders a cooked `.gcook` v3 `ClusterDag` (24x48 UV sphere, 128v/128t) registered
//! on `World` via `World::add_nanite_dag` straight through the real `Renderer::draw`
//! frame loop and Lighting v3 compute pipeline, depth-merged into `self.lighting.gbuf`.
//!
//! Passes with `NANITE_VIS_GBUFFER` enabled, and goes red under
//! `GENOS_KNOCKOUT=nanite_vis_gbuffer` (`scripts/ci-gate-knockout.sh`).

use genos_cook::build_cluster_dag;
use genos_load::{GltfMesh, Primitive, LIMITS_128_128};
use genos_render::gpu_scene::{GpuInstanceRecord, PipelineBin};
use genos_render::nanite_vis::{GpuInstanceTransform, NaniteMaterialDesc};
use genos_render::{build_runtime_clusters, NaniteBatch, Renderer, World, NANITE_VIS_GBUFFER};
use genos_scene::{
    AmbientMode, Camera, Floor, LampPickMode, Light, LightingPreset, LightingSettings, Scene, Vec3,
    Wall,
};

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
        name: Some("nanite_presented_sphere".to_string()),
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

fn make_brick_atlas_rgba8(width: u32, height: u32) -> Vec<u8> {
    let cap = usize::try_from(width.saturating_mul(height).saturating_mul(4)).unwrap_or(0);
    let mut out = Vec::with_capacity(cap);
    for y in 0..height {
        let shift = if ((y / 8) & 1) == 0 { 0 } else { 8 };
        for x in 0..width {
            if ((x + shift) % 16) == 0 || (y % 8) == 0 {
                out.extend_from_slice(&[218, 210, 198, 255]);
            } else {
                let jitter =
                    u8::try_from((x.wrapping_mul(17) ^ y.wrapping_mul(31)) & 0x1F).unwrap_or(0);
                out.extend_from_slice(&[
                    195_u8.saturating_add(jitter),
                    68_u8.saturating_add(jitter / 2),
                    42_u8.saturating_add(jitter / 3),
                    255,
                ]);
            }
        }
    }
    out
}

fn write_uncompressed_png(path: &std::path::Path, width: u32, height: u32, rgb: &[u8]) {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFF_u32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if (crc & 1) != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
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
    let h_usize = usize::try_from(height).unwrap_or(0);
    let mut raw = Vec::with_capacity(h_usize * (row_bytes + 1));
    for y in 0..h_usize {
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

fn build_lit_scene() -> Scene {
    let mut settings = LightingSettings::preset(LightingPreset::Fallback);
    settings.direct.max_lights = 0;
    settings.direct.refresh_frames = 1;
    settings.direct.resolution_scale = 1;
    settings.direct.specular = true;
    settings.sky = true;
    settings.ambient.mode = AmbientMode::Off;
    settings.shadows.enabled = true;
    settings.gi.enabled = false;
    settings.bounce.count = 0;
    settings.probes.enabled = false;
    settings.world_cache.enabled = false;
    settings.lamp_pick.mode = LampPickMode::Off;
    settings.lamp_pick.radius = 0;
    settings.compose_reuse = false;
    settings.restir_di = false;

    let mut scene = Scene::from_lists(
        Floor {
            position: Vec3::ZERO,
            half_x: 16.0,
            half_z: 16.0,
            color: [0.32, 0.34, 0.38],
        },
        vec![Wall {
            position: Vec3::new(0.0, 0.0, -10.5),
            half_x: 16.0,
            half_z: 0.25,
            height: 8.0,
            base: 0.0,
            color: [0.18, 0.22, 0.28],
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
        }],
        Vec::new(),
        vec![
            Light {
                position: Vec3::new(3.5, 5.5, 2.0),
                color: [16.0, 14.5, 12.5],
                direction: Vec3::ZERO,
            },
            Light {
                position: Vec3::new(-4.0, 3.8, 1.5),
                color: [5.0, 6.5, 9.0],
                direction: Vec3::ZERO,
            },
        ],
    );
    scene.ceiling = None;
    scene.lighting = settings;
    scene
}

fn build_sphere_instances() -> Vec<GpuInstanceRecord> {
    let mut instances = Vec::with_capacity(6);
    for row in 0_u32..2 {
        for col in 0_u32..3 {
            let idx = row * 3 + col;
            let x = (f32::from(u8::try_from(col).unwrap_or(0)) - 1.0) * 2.55;
            let y = 1.35 + f32::from(u8::try_from(row).unwrap_or(0)) * 2.15;
            let z = -4.8 - f32::from(u8::try_from(row).unwrap_or(0)) * 0.9;
            let angle = 0.45 * f32::from(u8::try_from(idx).unwrap_or(0));
            let (s, c) = (angle * 0.5).sin_cos();
            let scale = 0.85 + 0.08 * f32::from(u8::try_from(idx % 3).unwrap_or(0));
            instances.push(GpuInstanceRecord::new(
                [0, 0],
                [x, y, z],
                [0.0, s, 0.0, c],
                scale,
                PipelineBin::Opaque,
                true,
                false,
                0,
                0,
                1.0,
                1,
                0,
            ));
        }
    }
    instances
}

#[test]
fn nanite_meshes_render_through_live_lighting_v3_and_present() {
    let width = 640_u32;
    let height = 360_u32;
    let Ok(mut renderer) = Renderer::open_offscreen(width, height) else {
        panic!("Renderer::open_offscreen({width}, {height}) failed");
    };

    let mut world = World::from_scene(build_lit_scene());
    let sphere = make_uv_sphere_mesh(24, 48);
    let dag = build_cluster_dag(&sphere, LIMITS_128_128);
    assert!(!dag.clusters.is_empty(), "cooked ClusterDag was empty");

    let atlas_w = 64_u32;
    let atlas_h = 64_u32;
    let atlas_rgba = make_brick_atlas_rgba8(atlas_w, atlas_h);
    let materials = vec![NaniteMaterialDesc {
        base_color_factor: [1.0, 1.0, 1.0, 0.0],
        emissive_rm: [
            0.0,
            0.0,
            0.0,
            NaniteMaterialDesc::pack_rm_flags(
                0.45,
                0.05,
                genos_render::MAT_BASE | genos_render::MAT_PBR,
                false,
            ),
        ],
        color_atlas_rect: [0.0, 0.0, 64.0, 64.0],
        normal_atlas_rect: [0.0; 4],
        occlusion_atlas_rect: [0.0; 4],
        extra_flags: [genos_render::MAT_BASE | genos_render::MAT_PBR, 0, 0, 0],
    }];
    let instances = build_sphere_instances();
    world.add_nanite_dag(&dag, instances, materials, Some((atlas_rgba, atlas_w, atlas_h)));

    let mut camera = Camera::new(0.0, 2.8, 0.0);
    camera.position = Vec3::new(0.0, 2.2, 2.8);
    camera.pitch = -0.02;

    // Render 2 frames so Lighting v3 + persistent Nanite buffers settle and prove multi-frame safety.
    let mut presented = Vec::new();
    for _ in 0..2 {
        let frame = match renderer.draw(&world, &camera, true) {
            Ok(Some(pixels)) => pixels,
            Ok(None) => panic!("Renderer::draw returned no pixels on readback"),
            Err(err) => panic!("Renderer::draw failed: {err}"),
        };
        presented = frame;
    }

    let expected_bytes = usize::try_from(width)
        .unwrap_or(0)
        .saturating_mul(usize::try_from(height).unwrap_or(0))
        .saturating_mul(4);
    assert_eq!(presented.len(), expected_bytes, "presented BGRA size mismatch");

    // Convert BGRA8 presented frame to RGB8 and write visual proof PNG.
    let mut rgb = Vec::with_capacity(presented.len() / 4 * 3);
    let mut warm_lit_pixels = 0_u32;
    let mut red_sum = 0_u64;
    let mut blue_sum = 0_u64;
    for bgra in presented.chunks_exact(4) {
        let (b, g, r) = (bgra[0], bgra[1], bgra[2]);
        rgb.extend_from_slice(&[r, g, b]);
        // Warm red-brick Nanite spheres lit by the key lamp have R significantly above B.
        if r > 60 && r > b.saturating_add(25) {
            warm_lit_pixels = warm_lit_pixels.saturating_add(1);
            red_sum = red_sum.saturating_add(u64::from(r));
            blue_sum = blue_sum.saturating_add(u64::from(b));
        }
    }

    let out_path = std::path::Path::new("genos-debug/nanite-presented/lit_presented.png");
    write_uncompressed_png(out_path, width, height, &rgb);
    println!(
        "NANITE_PRESENTED width={width} height={height} warm_lit_pixels={warm_lit_pixels} red_sum={red_sum} blue_sum={blue_sum} png={}",
        out_path.display()
    );

    assert!(
        warm_lit_pixels >= 8_000,
        "expected >= 8000 lit red-brick Nanite pixels in the presented Lighting v3 frame, got {warm_lit_pixels} (guard {NANITE_VIS_GBUFFER})"
    );
    assert!(
        red_sum > blue_sum.saturating_mul(2),
        "expected brick-red Nanite shading to dominate blue channel (red_sum={red_sum}, blue_sum={blue_sum}) (guard {NANITE_VIS_GBUFFER})"
    );
}

fn make_box_mesh(hx: f32, hy: f32, hz: f32, color: [f32; 3]) -> (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<[f32; 3]>, Vec<u32>) {
    let faces: [([[f32; 3]; 4], [f32; 3]); 6] = [
        ([[-hx, -hy, hz], [hx, -hy, hz], [hx, hy, hz], [-hx, hy, hz]], [0.0, 0.0, 1.0]),
        ([[hx, -hy, -hz], [-hx, -hy, -hz], [-hx, hy, -hz], [hx, hy, -hz]], [0.0, 0.0, -1.0]),
        ([[-hx, -hy, -hz], [-hx, -hy, hz], [-hx, hy, hz], [-hx, hy, -hz]], [-1.0, 0.0, 0.0]),
        ([[hx, -hy, hz], [hx, -hy, -hz], [hx, hy, -hz], [hx, hy, hz]], [1.0, 0.0, 0.0]),
        ([[-hx, hy, hz], [hx, hy, hz], [hx, hy, -hz], [-hx, hy, -hz]], [0.0, 1.0, 0.0]),
        ([[-hx, -hy, -hz], [hx, -hy, -hz], [hx, -hy, hz], [-hx, -hy, hz]], [0.0, -1.0, 0.0]),
    ];
    let mut positions = Vec::with_capacity(24);
    let mut normals = Vec::with_capacity(24);
    let mut uvs = Vec::with_capacity(24);
    let mut colors = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for (quad, n) in faces {
        let base = u32::try_from(positions.len()).unwrap_or(0);
        for (k, p) in quad.iter().enumerate() {
            positions.push(*p);
            normals.push(n);
            uvs.push([if k == 1 || k == 2 { 1.0 } else { 0.0 }, if k >= 2 { 1.0 } else { 0.0 }]);
            colors.push(color);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (positions, normals, uvs, colors, indices)
}

#[test]
fn nanite_multi_batch_hybrid_hw_sw_and_hiz_present() {
    let width = 640_u32;
    let height = 360_u32;
    let Ok(mut renderer) = Renderer::open_offscreen(width, height) else {
        panic!("Renderer::open_offscreen({width}, {height}) failed");
    };

    let mut world = World::from_scene(build_lit_scene());

    // Batch 0: cooked ClusterDag UV spheres (warm brick-red textured atlas).
    let sphere = make_uv_sphere_mesh(24, 48);
    let dag = build_cluster_dag(&sphere, LIMITS_128_128);
    let atlas_w = 64_u32;
    let atlas_h = 64_u32;
    let atlas_rgba = make_brick_atlas_rgba8(atlas_w, atlas_h);
    let sphere_mats = vec![NaniteMaterialDesc {
        base_color_factor: [1.0, 1.0, 1.0, 0.0],
        emissive_rm: [
            0.0,
            0.0,
            0.0,
            NaniteMaterialDesc::pack_rm_flags(
                0.45,
                0.05,
                genos_render::MAT_BASE | genos_render::MAT_PBR,
                false,
            ),
        ],
        color_atlas_rect: [0.0, 0.0, 64.0, 64.0],
        normal_atlas_rect: [0.0; 4],
        occlusion_atlas_rect: [0.0; 4],
        extra_flags: [genos_render::MAT_BASE | genos_render::MAT_PBR, 0, 0, 0],
    }];
    let sphere_instances = vec![GpuInstanceRecord::new(
        [0, 0],
        [-2.2, 1.6, -4.6],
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
    )];
    world.add_nanite_dag(&dag, sphere_instances, sphere_mats, Some((atlas_rgba, atlas_w, atlas_h)));

    // Batch 1: runtime-clustered large emerald-green pillar (routes large triangles through HW VisBuffer!).
    let (bpos, bnrm, buv, bcol, bidx) = make_box_mesh(1.1, 1.8, 1.1, [0.05, 0.45, 0.10]);
    let (b_clusters, b_verts, b_indices) =
        build_runtime_clusters(&bpos, &bnrm, &buv, &bcol, &bidx, 0, 0);
    assert!(!b_clusters.is_empty());
    let pillar_mat = NaniteMaterialDesc {
        base_color_factor: [1.0, 1.0, 1.0, 0.0],
        emissive_rm: [
            0.0,
            0.0,
            0.0,
            NaniteMaterialDesc::pack_rm_flags(
                0.35,
                0.0,
                genos_render::MAT_BASE | genos_render::MAT_PBR,
                false,
            ),
        ],
        color_atlas_rect: [0.0; 4],
        normal_atlas_rect: [0.0; 4],
        occlusion_atlas_rect: [0.0; 4],
        extra_flags: [genos_render::MAT_BASE | genos_render::MAT_PBR, 0, 0, 0],
    };
    let pillar_xform = GpuInstanceTransform::from_matrix(
        [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            2.1, 1.8, -4.2, 1.0,
        ],
        42,
        false,
    );
    world.add_nanite_batch(NaniteBatch {
        clusters: b_clusters,
        vertices: b_verts,
        indices: b_indices,
        materials: vec![pillar_mat],
        transforms: vec![pillar_xform],
        lod_error_px: 1.0,
        // Hybrid HW + SW threshold: large pillar triangles go through HW `vis_hw`, small sphere tris via SW!
        sw_raster_tri_px: 16.0,
        ..NaniteBatch::default()
    });

    let mut camera = Camera::new(0.0, 2.8, 0.0);
    camera.position = Vec3::new(0.0, 2.1, 2.6);
    camera.pitch = -0.02;

    // Render 2 frames so Frame 2 exercises live Hi-Z occlusion culling + Depth Resolve + HW+SW merge.
    let mut presented = Vec::new();
    for _ in 0..2 {
        let frame = match renderer.draw(&world, &camera, true) {
            Ok(Some(pixels)) => pixels,
            Ok(None) => panic!("Renderer::draw returned no pixels on readback"),
            Err(err) => panic!("Renderer::draw failed: {err}"),
        };
        presented = frame;
    }

    let mut rgb = Vec::with_capacity(presented.len() / 4 * 3);
    let mut warm_red_pixels = 0_u32;
    let mut emerald_pillar_pixels = 0_u32;
    for bgra in presented.chunks_exact(4) {
        let (b, g, r) = (bgra[0], bgra[1], bgra[2]);
        rgb.extend_from_slice(&[r, g, b]);
        if r > 60 && r > b.saturating_add(25) {
            warm_red_pixels = warm_red_pixels.saturating_add(1);
        }
        if g > 60 && g > r.saturating_add(20) && g > b.saturating_add(20) {
            emerald_pillar_pixels = emerald_pillar_pixels.saturating_add(1);
        }
    }

    let out_path = std::path::Path::new("genos-debug/nanite-presented/multi_batch_hybrid.png");
    write_uncompressed_png(out_path, width, height, &rgb);
    println!(
        "NANITE_MULTI_HYBRID width={width} height={height} warm_red_pixels={warm_red_pixels} emerald_pillar_pixels={emerald_pillar_pixels} png={}",
        out_path.display()
    );

    assert!(
        warm_red_pixels >= 2_500,
        "expected >= 2500 warm red-brick pixels from Batch 0 sphere, got {warm_red_pixels}"
    );
    assert!(
        emerald_pillar_pixels >= 8_000,
        "expected >= 8000 emerald-green pixels from Batch 1 HW-rasterized runtime pillar, got {emerald_pillar_pixels}"
    );
}

#[test]
fn standard_world_room_renders_exclusively_through_nanite() {
    use genos_scene::{Shape, Solid};

    let width = 640_u32;
    let height = 360_u32;
    let Ok(mut renderer) = Renderer::open_offscreen(width, height) else {
        panic!("Renderer::open_offscreen({width}, {height}) failed");
    };

    let mut scene = build_lit_scene();
    scene.sky = None;
    scene.push_solid(Solid {
        shape: Shape::Square,
        position: Vec3::new(0.0, 0.0, -4.5),
        size: 2.4,
        height: 2.6,
        color: [0.65, 0.08, 0.05],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    });
    // ZERO add_nanite_dag / add_nanite_batch calls — pure World::from_scene!
    let world = World::from_scene(scene);

    let mut camera = Camera::new(0.0, 2.6, 0.0);
    camera.position = Vec3::new(0.0, 2.2, 2.6);
    camera.pitch = -0.05;

    let mut presented = Vec::new();
    // Reuse the first flight slot to collect its asynchronous GPU timestamps.
    for _ in 0..3 {
        let frame = match renderer.draw(&world, &camera, true) {
            Ok(Some(pixels)) => pixels,
            Ok(None) => panic!("Renderer::draw returned no pixels on readback"),
            Err(err) => panic!("Renderer::draw failed: {err}"),
        };
        presented = frame;
    }

    if std::env::args().any(|arg| arg == "--performance-profile") {
        let profile = renderer.take_performance_samples().expect("requested profile");
        assert!(profile.contains("NANITE_CAPS ") && profile.contains("atomic_int64_buffer=true"));
        assert!(profile.contains("NANITE_PATH frame=1 path=nanite"));
        assert!(profile.contains("runtime_builds="));
        if profile.contains("timestamps=true") {
            let pass = profile.lines().find(|s| s.starts_with("NANITE_MS ")).expect("Nanite timestamps");
            for field in ["total=", "legacy=", "cull=", "reqs=", "strm_mb=", "evict=", "frame="] {
                assert!(pass.contains(field), "missing {field} in {pass}");
            }
        }
    }

    let mut rgb = Vec::with_capacity(presented.len() / 4 * 3);
    let mut lit_world_pixels = 0_u32;
    let mut red_solid_pixels = 0_u32;
    for bgra in presented.chunks_exact(4) {
        let (b, g, r) = (bgra[0], bgra[1], bgra[2]);
        rgb.extend_from_slice(&[r, g, b]);
        if r > 20 || g > 20 || b > 20 {
            lit_world_pixels = lit_world_pixels.saturating_add(1);
        }
        if r > 70 && r > b.saturating_add(30) {
            red_solid_pixels = red_solid_pixels.saturating_add(1);
        }
    }

    let out_path = std::path::Path::new("genos-debug/nanite-presented/world_room_nanite_only.png");
    write_uncompressed_png(out_path, width, height, &rgb);
    println!(
        "NANITE_WORLD_ONLY width={width} height={height} lit_world_pixels={lit_world_pixels} red_solid_pixels={red_solid_pixels} png={}",
        out_path.display()
    );

    assert!(
        lit_world_pixels >= 80_000,
        "expected standard World::from_scene floor+walls+solid to render via NanitePass (got {lit_world_pixels} lit pixels, guard {NANITE_VIS_GBUFFER})"
    );
    assert!(
        red_solid_pixels >= 12_000,
        "expected red solid in World::from_scene to render via NanitePass (got {red_solid_pixels} red pixels, guard {NANITE_VIS_GBUFFER})"
    );
}

fn make_pine_plant_mesh() -> (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 3]>) {
    let mut verts = Vec::new();
    let mut norms = Vec::new();
    let mut cols = Vec::new();

    let mut push_tri = |a: [f32; 3], b: [f32; 3], c: [f32; 3], col: [f32; 3]| {
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let cr = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        let len = (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt().max(1.0e-6);
        let n = [cr[0] / len, cr[1] / len, cr[2] / len];
        // The 32 original faces fit one cluster, which never selects voxel crowns.
        let center = std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3.);
        for (start, end) in [(a, b), (b, c), (c, a)] {
            let mid = std::array::from_fn(|i| f32::midpoint(start[i], end[i]));
            verts.extend_from_slice(&[start, mid, center, mid, end, center]);
            norms.extend_from_slice(&[n; 6]);
            cols.extend_from_slice(&[col; 6]);
        }
    };

    // Trunk (4-sided tapered prism from y=0.0 to y=0.45)
    let trunk_col = [0.22, 0.14, 0.08];
    for s in 0_u8..4 {
        let a0 = f32::from(s) * core::f32::consts::FRAC_PI_2;
        let a1 = f32::from(s + 1) * core::f32::consts::FRAC_PI_2;
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let rb = 0.06;
        let rt = 0.035;
        let p00 = [c0 * rb, 0.0, s0 * rb];
        let p10 = [c1 * rb, 0.0, s1 * rb];
        let p01 = [c0 * rt, 0.45, s0 * rt];
        let p11 = [c1 * rt, 0.45, s1 * rt];
        push_tri(p00, p10, p11, trunk_col);
        push_tri(p00, p11, p01, trunk_col);
    }

    // 3 stacked lush conifer canopy tiers (y=0.28..1.0)
    let tiers: [(f32, f32, f32, [f32; 3]); 3] = [
        (0.28, 0.62, 0.38, [0.06, 0.36, 0.08]),
        (0.50, 0.82, 0.30, [0.08, 0.44, 0.10]),
        (0.70, 1.00, 0.21, [0.11, 0.52, 0.12]),
    ];
    for (y0, y1, rad, col) in tiers {
        let apex = [0.0, y1, 0.0];
        let segs = 8_u8;
        for s in 0..segs {
            let a0 = f32::from(s) * (core::f32::consts::TAU / f32::from(segs));
            let a1 = f32::from(s + 1) * (core::f32::consts::TAU / f32::from(segs));
            let (s0, c0) = a0.sin_cos();
            let (s1, c1) = a1.sin_cos();
            let p0 = [c0 * rad, y0, s0 * rad];
            let p1 = [c1 * rad, y0, s1 * rad];
            push_tri(p0, p1, apex, col);
        }
    }

    (verts, norms, cols)
}

#[test]
fn nanite_foliage_assemblies_dynamic_wind_and_billboards_present() {
    use genos_render::foliage::Plant;

    let width = 640_u32;
    let height = 360_u32;
    let Ok(mut renderer) = Renderer::open_offscreen(width, height) else {
        panic!("Renderer::open_offscreen({width}, {height}) failed");
    };

    let mut scene = Scene::from_lists(
        Floor {
            position: Vec3::ZERO,
            half_x: 16.0,
            half_z: 16.0,
            color: [0.32, 0.34, 0.38],
        },
        Vec::new(),
        Vec::new(),
        vec![
            Light {
                position: Vec3::new(3.5, 5.5, 2.0),
                color: [16.0, 14.5, 12.5],
                direction: Vec3::ZERO,
            },
            Light {
                position: Vec3::new(100.0, 120.0, -420.0),
                color: [12_000.0, 11_500.0, 10_500.0],
                direction: Vec3::ZERO,
            },
        ],
    );
    scene.ceiling = None;
    scene.lighting = build_lit_scene().lighting;
    scene.lighting.ambient.intensity = 0.25;
    scene.lighting.sky = true;

    let mut world = World::from_scene(scene);
    let (verts, norms, cols) = make_pine_plant_mesh();

    // Near swaying triangle clusters.
    let near_plants = [
        Plant { root: Vec3::new(-1.8, 0.0, -3.6), height: 2.8, yaw: 0.3 },
        Plant { root: Vec3::new(-0.4, 0.0, -4.4), height: 3.1, yaw: 1.4 },
    ];
    // Each tree on the right horizon projects below the 8-pixel threshold.
    let mut all_plants = near_plants.to_vec();
    for row in 0_u8..4 {
        for col in 0_u8..10 {
            let x = 32.0 + f32::from(col) * 14.0;
            let y = 4.0 + f32::from(row) * 4.5;
            let z = -460.0 - f32::from(row) * 14.0;
            all_plants.push(Plant {
                root: Vec3::new(x, y, z),
                height: 2.0,
                yaw: f32::from(col) * 0.7,
            });
        }
    }
    world
        .add_plants(verts, norms, cols, &all_plants)
        .expect("add_plants failed");

    let mut camera = Camera::new(0.0, 2.2, 0.0);
    camera.position = Vec3::new(0.0, 1.8, 2.2);
    camera.pitch = -0.02;

    // Frame A: calm rest pose (wind strength = 0.0).
    world.set_plant_wind(0.0, 0.0);
    let mut calm = Vec::new();
    for _ in 0..2 {
        calm = renderer
            .draw(&world, &camera, true)
            .expect("Renderer::draw calm failed")
            .expect("no readback pixels");
    }

    // Frame B: skeletal dynamic wind active (t = 1.5s, strength = 0.8).
    world.set_plant_wind(1.5, 0.8);
    let breezy = renderer
        .draw(&world, &camera, true)
        .expect("Renderer::draw breezy failed")
        .expect("no readback pixels");

    let w_usize = usize::try_from(width).unwrap_or(0);
    let h_usize = usize::try_from(height).unwrap_or(0);
    let mut rgb = Vec::with_capacity(w_usize * h_usize * 3);
    let mut near_green_pixels = 0_u32;
    let mut distant_billboard_green_pixels = 0_u32;
    let mut wind_changed_pixels = 0_u32;

    for y in 0..h_usize {
        for x in 0..w_usize {
            let idx = (y * w_usize + x) * 4;
            let (b, g, r) = (breezy[idx], breezy[idx + 1], breezy[idx + 2]);
            rgb.extend_from_slice(&[r, g, b]);

            let is_green = g > 35 && g > r.saturating_add(12) && g > b.saturating_add(8);
            if x < w_usize / 2 {
                if is_green {
                    near_green_pixels = near_green_pixels.saturating_add(1);
                }
                let dr = r.abs_diff(calm[idx + 2]);
                let dg = g.abs_diff(calm[idx + 1]);
                let db = b.abs_diff(calm[idx]);
                if dr > 10 || dg > 10 || db > 10 {
                    wind_changed_pixels = wind_changed_pixels.saturating_add(1);
                }
            } else if is_green {
                distant_billboard_green_pixels = distant_billboard_green_pixels.saturating_add(1);
            }
        }
    }

    let out_path = std::path::Path::new("genos-debug/nanite-presented/nanite_foliage_billboards.png");
    write_uncompressed_png(out_path, width, height, &rgb);
    println!(
        "NANITE_FOLIAGE_BILLBOARDS width={width} height={height} near_green={near_green_pixels} distant_billboard_green={distant_billboard_green_pixels} wind_changed={wind_changed_pixels} png={}",
        out_path.display()
    );

    assert!(
        near_green_pixels >= 1_000,
        "expected >= 1000 lit near Nanite foliage pixels, got {near_green_pixels}"
    );
    assert!(
        distant_billboard_green_pixels >= 25,
        "expected >= 25 lit distant Nanite foliage pixels, got {distant_billboard_green_pixels}"
    );
    assert!(
        wind_changed_pixels >= 100,
        "expected skeletal dynamic wind (t=0.0 -> t=1.5) to move >= 100 foliage pixels, got {wind_changed_pixels}"
    );
}

fn dq_from_rot_z_about_pivot(angle_rad: f32, pivot: [f32; 3]) -> genos_render::BoneDualQuat {
    let (s, c) = (angle_rad * 0.5).sin_cos();
    let qr = [0.0_f32, 0.0, s, c];
    let (sa, ca) = angle_rad.sin_cos();
    // R(p) around Z: (ca*x - sa*y, sa*x + ca*y, z)
    let rp = [
        ca * pivot[0] - sa * pivot[1],
        sa * pivot[0] + ca * pivot[1],
        pivot[2],
    ];
    let t = [pivot[0] - rp[0], pivot[1] - rp[1], pivot[2] - rp[2]];
    // dual = 0.5 * (t_quat * qr) where t_quat = (t.x, t.y, t.z, 0)
    let qd = [
        0.5 * (t[0] * qr[3] + t[1] * qr[2] - t[2] * qr[1]),
        0.5 * (-t[0] * qr[2] + t[1] * qr[3] + t[2] * qr[0]),
        f32::midpoint(t[0] * qr[1] - t[1] * qr[0], t[2] * qr[3]),
        0.5 * (-t[0] * qr[0] - t[1] * qr[1] - t[2] * qr[2]),
    ];
    genos_render::BoneDualQuat { real: qr, dual: qd }
}

#[test]
fn nanite_skinned_character_dqs_morph_hidden_and_correctives_present() {
    use genos_render::{identity_pose, BoneDualQuat, Bounds, CorrectiveTable, DrawKind, Object};

    let width = 640_u32;
    let height = 360_u32;
    let Ok(mut renderer) = Renderer::open_offscreen(width, height) else {
        panic!("Renderer::open_offscreen({width}, {height}) failed");
    };

    let mut scene = build_lit_scene();
    scene.sky = None;
    let mut world = World::from_scene(scene);

    let mut verts: Vec<[f32; 3]> = Vec::new();
    let mut norms: Vec<[f32; 3]> = Vec::new();
    let mut cols: Vec<[f32; 3]> = Vec::new();
    let mut joints: Vec<[u16; 4]> = Vec::new();
    let mut weights: Vec<[f32; 4]> = Vec::new();

    let mut push_box = |center: [f32; 3],
                        half: [f32; 3],
                        color: [f32; 3],
                        joint: u16| -> (usize, usize) {
        let start_vert = verts.len();
        let (bpos, bnrm, _buv, bcol, bidx) =
            make_box_mesh(half[0], half[1], half[2], color);
        for &idx in &bidx {
            let i = usize::try_from(idx).unwrap_or(0);
            let p = bpos[i];
            verts.push([p[0] + center[0], p[1] + center[1], p[2] + center[2]]);
            norms.push(bnrm[i]);
            cols.push(bcol[i]);
            joints.push([joint, 0, 0, 0]);
            weights.push([1.0, 0.0, 0.0, 0.0]);
        }
        (start_vert, verts.len())
    };

    // Part 0: Torso (bone 0, royal blue).
    let _torso = push_box([0.0, 1.35, -3.5], [0.38, 0.48, 0.22], [0.10, 0.28, 0.78], 0);
    // Part 1: Head (bone 0, warm amber; will also receive a bind-pose slot morph).
    let (head_v0, head_v1) = push_box([0.0, 2.08, -3.5], [0.24, 0.24, 0.24], [0.85, 0.60, 0.35], 0);
    // Part 2: Articulated arm (bone 1 + synthetic corrective joints, vivid green).
    let (arm_v0, arm_v1) = push_box([0.92, 1.60, -3.5], [0.52, 0.16, 0.16], [0.04, 0.45, 0.08], 1);
    // Part 3: Removable chest badge (bone 0, bright magenta -> hidden region test).
    let (badge_v0, badge_v1) =
        push_box([0.0, 1.35, -3.22], [0.22, 0.22, 0.08], [0.95, 0.04, 0.95], 0);
    let badge_tri_start = u32::try_from(badge_v0 / 3).unwrap_or(0);
    let badge_tri_end = u32::try_from(badge_v1 / 3).unwrap_or(0);

    // Assign synthetic corrective joints (2..2+arm_count) to the arm vertices.
    let arm_count = arm_v1 - arm_v0;
    for (local, slot) in joints[arm_v0..arm_v1].iter_mut().enumerate() {
        let syn = u16::try_from(2 + local).unwrap_or(1);
        *slot = [syn, 0, 0, 0];
    }
    let corr_bindings = vec![([1_u16, 0, 0, 0], [1.0_f32, 0.0, 0.0, 0.0]); arm_count];
    let corr_shape = genos_scene::SnapshotCorrective {
        bone: 1,
        parent: Some(0),
        axis: [0.0, 0.0, 1.0],
        trigger_deg: 45.0,
        falloff_deg: 45.0,
        deltas: (0..arm_count)
            .map(|i| (u32::try_from(i).unwrap_or(0), [0.0, 0.14, 0.0]))
            .collect(),
    };
    let corr_table = CorrectiveTable::new(2, &corr_bindings, &[corr_shape])
        .expect("valid character corrective table");
    world.correctives.insert(0, corr_table.into());

    // Rest pose: 2 bones (identity) + 1 corrective driver (weight = 0.0).
    world.skins = vec![vec![
        BoneDualQuat::IDENTITY,
        BoneDualQuat::IDENTITY,
        BoneDualQuat {
            real: [0.0, 0.0, 0.0, 1.0],
            dual: [0.0, 0.0, 0.0, 0.0],
        },
    ]];

    let total_verts = verts.len();
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [0.25, 1.65, -3.5],
            half: [1.8, 1.4, 1.0],
        },
        kind: DrawKind::SkinnedMesh {
            vertices: verts.into(),
            normals: norms.into(),
            texcoords: Vec::new().into(),
            color: [1.0; 3],
            colors: cols.into(),
            joints: joints.into(),
            weights: weights.into(),
            pose: identity_pose(),
            emission: [0.0; 3],
            surface: None,
            skin: 0,
            morph: Vec::new(),
            hidden: Vec::new(),
        },
    });

    let mut camera = Camera::new(0.0, 1.5, 0.0);
    camera.position = Vec3::new(0.2, 1.65, 0.8);
    camera.pitch = -0.02;

    // Frame A: rest pose, badge visible.
    let mut rest_pixels = Vec::new();
    for _ in 0..2 {
        rest_pixels = renderer
            .draw(&world, &camera, true)
            .expect("Renderer::draw rest failed")
            .expect("no readback pixels");
    }
    assert_eq!(renderer.shape_upload_bytes(), 0, "skinned character must not allocate gpu_shapes");
    assert_eq!(renderer.shape_pages(), (0, 0), "skinned character must not allocate shape pages");
    assert_eq!(renderer.skin_cache_failure(), None);
    assert_eq!(
        renderer.skin_cache_vertices(),
        u32::try_from(arm_count).unwrap_or(0),
        "skin_cache should compute all corrected arm bindings"
    );

    let count_magenta = |pixels: &[u8]| -> u32 {
        let mut n = 0_u32;
        for bgra in pixels.chunks_exact(4) {
            let (b, g, r) = (bgra[0], bgra[1], bgra[2]);
            if r > g.saturating_add(35) && b > g.saturating_add(25) {
                n = n.saturating_add(1);
            }
        }
        n
    };
    let rest_magenta = count_magenta(&rest_pixels);
    assert!(
        rest_magenta >= 200,
        "expected >= 200 magenta badge pixels when unhidden, got {rest_magenta}"
    );

    // Frame B: rotate arm bone +45 deg around shoulder pivot, activate corrective driver,
    // apply bind-pose head morph (+0.18m Y), and hide the magenta badge triangle range.
    world.skins[0][1] = dq_from_rot_z_about_pivot(45.0_f32.to_radians(), [0.42, 1.60, -3.5]);
    world.skins[0][2].dual[0] = 1.0;
    let mut morph = vec![[0.0_f32; 3]; total_verts];
    for delta in &mut morph[head_v0..head_v1] {
        *delta = [0.0, 0.18, 0.0];
    }
    if let Some(Object {
        kind: DrawKind::SkinnedMesh { morph: m, hidden: h, .. },
        ..
    }) = world.objects.last_mut()
    {
        *m = morph;
        *h = vec![[badge_tri_start, badge_tri_end]];
    }

    let mut posed_pixels = Vec::new();
    for _ in 0..2 {
        posed_pixels = renderer
            .draw(&world, &camera, true)
            .expect("Renderer::draw posed failed")
            .expect("no readback pixels");
    }
    assert_eq!(renderer.shape_upload_bytes(), 0, "posed skinned character must not allocate gpu_shapes");
    assert_eq!(renderer.shape_pages(), (0, 0), "posed skinned character must not allocate shape pages");
    assert_eq!(renderer.skin_cache_failure(), None);

    let posed_magenta = count_magenta(&posed_pixels);
    let mut rgb = Vec::with_capacity(posed_pixels.len() / 4 * 3);
    let mut green_arm_pixels = 0_u32;
    let mut blue_torso_pixels = 0_u32;
    let mut pose_changed_pixels = 0_u32;
    for (a, b) in rest_pixels.chunks_exact(4).zip(posed_pixels.chunks_exact(4)) {
        let (pb, pg, pr) = (b[0], b[1], b[2]);
        rgb.extend_from_slice(&[pr, pg, pb]);
        if pg > 55 && pg > pr.saturating_add(12) && pg > pb.saturating_add(10) {
            green_arm_pixels = green_arm_pixels.saturating_add(1);
        }
        if pb > 55 && pb > pr.saturating_add(20) {
            blue_torso_pixels = blue_torso_pixels.saturating_add(1);
        }
        if a[0].abs_diff(pb) > 12 || a[1].abs_diff(pg) > 12 || a[2].abs_diff(pr) > 12 {
            pose_changed_pixels = pose_changed_pixels.saturating_add(1);
        }
    }

    let out_path = std::path::Path::new("genos-debug/nanite-presented/nanite_skinned_character.png");
    write_uncompressed_png(out_path, width, height, &rgb);
    println!(
        "NANITE_SKINNED_CHARACTER width={width} height={height} rest_magenta={rest_magenta} posed_magenta={posed_magenta} green_arm={green_arm_pixels} blue_torso={blue_torso_pixels} pose_changed={pose_changed_pixels} png={}",
        out_path.display()
    );

    assert_eq!(
        posed_magenta, 0,
        "hidden badge region must draw 0 magenta pixels, got {posed_magenta}"
    );
    assert!(
        green_arm_pixels >= 500,
        "expected >= 500 green articulated arm pixels, got {green_arm_pixels}"
    );
    assert!(
        blue_torso_pixels >= 500,
        "expected >= 500 blue torso pixels, got {blue_torso_pixels}"
    );
    assert!(
        pose_changed_pixels >= 500,
        "expected DQS rotation + morph + correctives to move >= 500 pixels, got {pose_changed_pixels}"
    );
}

#[test]
fn nanite_two_pass_hiz_disoccludes_on_first_moved_camera_frame() {
    use genos_scene::{Shape, Solid};

    let width = 640_u32;
    let height = 360_u32;
    let Ok(mut renderer) = Renderer::open_offscreen(width, height) else {
        panic!("Renderer::open_offscreen({width}, {height}) failed");
    };

    let mut scene = build_lit_scene();
    scene.sky = None;
    // Near neutral-gray occluder pillar on the left/center that hides the green target from pose A.
    scene.push_solid(Solid {
        shape: Shape::Square,
        position: Vec3::new(-0.3, 0.0, -2.0),
        size: 2.2,
        height: 4.0,
        color: [0.35, 0.35, 0.38],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    });
    // Bright emerald-green target behind the occluder pillar.
    scene.push_solid(Solid {
        shape: Shape::Square,
        position: Vec3::new(-0.2, 0.0, -5.2),
        size: 1.5,
        height: 3.0,
        color: [0.05, 0.65, 0.08],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    });
    let world = World::from_scene(scene);

    let count_green = |pixels: &[u8]| -> u32 {
        let mut n = 0_u32;
        for bgra in pixels.chunks_exact(4) {
            let (b, g, r) = (bgra[0], bgra[1], bgra[2]);
            if g > 55 && g > r.saturating_add(25) && g > b.saturating_add(25) {
                n = n.saturating_add(1);
            }
        }
        n
    };

    // Pose A: target is completely hidden behind the near gray pillar (populates Frame 1/2 Hi-Z).
    let mut pose_a = Camera::new(0.0, 1.8, 0.0);
    pose_a.position = Vec3::new(-0.3, 1.8, 1.4);
    pose_a.pitch = -0.02;
    let mut occluded_pixels = Vec::new();
    for _ in 0..2 {
        occluded_pixels = renderer
            .draw(&world, &pose_a, true)
            .expect("Renderer::draw pose A failed")
            .expect("no readback pixels");
    }
    let occluded_green = count_green(&occluded_pixels);
    assert_eq!(
        occluded_green, 0,
        "target behind near pillar must be occluded in Pose A, got {occluded_green} green pixels"
    );

    // Pose B: camera strafes right and turns left so the green target is newly disoccluded
    // while still projecting behind Pose A's pillar in previous-frame Hi-Z.
    let mut pose_b = Camera::new(0.0, 1.8, 0.0);
    pose_b.position = Vec3::new(2.6, 1.8, 1.4);
    pose_b.yaw = -0.36;
    pose_b.pitch = -0.02;
    let disoccluded_pixels = renderer
        .draw(&world, &pose_b, true)
        .expect("Renderer::draw pose B failed")
        .expect("no readback pixels");
    let stats_b = renderer.skin_draw_stats();
    let disoccluded_green = count_green(&disoccluded_pixels);

    // Reference at Pose B with Hi-Z disabled.
    renderer.set_skin_draws_enabled(false);
    let ref_pixels = renderer
        .draw(&world, &pose_b, true)
        .expect("Renderer::draw pose B ref failed")
        .expect("no readback pixels");
    let ref_green = count_green(&ref_pixels);

    println!(
        "NANITE_TWO_PASS_HIZ occluded_green={occluded_green} disoccluded_green={disoccluded_green} ref_green={ref_green} hiz_active={}",
        stats_b.hiz
    );
    assert!(
        stats_b.hiz,
        "2-pass moving-camera Hi-Z must stay active on the moved frame"
    );
    assert!(
        ref_green >= 2_500,
        "expected >= 2500 reference green pixels at Pose B, got {ref_green}"
    );
    let diff = disoccluded_green.abs_diff(ref_green);
    assert!(
        diff * 50 <= ref_green,
        "first moved frame with 2-pass Hi-Z must match Hi-Z-off reference within 2% (got {disoccluded_green} vs ref {ref_green})"
    );
}

#[test]
fn nanite_cooked_dag_live_gpu_streaming_and_parent_fallback() {
    use genos_cook::build_cluster_dag;
    use genos_load::{ClusterLimits, ClusterStreamBudget, GltfMesh, Primitive};
    use genos_render::{identity_pose, Bounds, DrawKind, Object};
    use genos_scene::RasterPath;
    use std::sync::Arc;

    let width = 640_u32;
    let height = 360_u32;
    let Ok(mut renderer) = Renderer::open_offscreen(width, height) else {
        panic!("Renderer::open_offscreen({width}, {height}) failed");
    };

    // Build a 32x32 wavy green panel (2,048 triangles) so `build_cluster_dag`
    // emits multiple cluster levels (`root_page` + `stream_pages` + `groups`).
    let grid = 32_usize;
    let mut pos = Vec::with_capacity((grid + 1) * (grid + 1));
    let mut nrm = Vec::with_capacity((grid + 1) * (grid + 1));
    let mut uvs = Vec::with_capacity((grid + 1) * (grid + 1));
    for iy in 0..=grid {
        let v = f32::from(u16::try_from(iy).unwrap_or(0)) / f32::from(u16::try_from(grid).unwrap_or(1));
        for ix in 0..=grid {
            let u = f32::from(u16::try_from(ix).unwrap_or(0)) / f32::from(u16::try_from(grid).unwrap_or(1));
            let x = (u - 0.5) * 4.0;
            let y = 0.2 + v * 3.0;
            let z = -3.8 + 0.25 * (u * 12.566).sin() * (v * 9.424).cos();
            pos.push([x, y, z]);
            nrm.push([0.0, 0.0, 1.0]);
            uvs.push([u, v]);
        }
    }
    let mut indices = Vec::with_capacity(grid * grid * 6);
    for iy in 0..grid {
        for ix in 0..grid {
            let a = u32::try_from(iy * (grid + 1) + ix).unwrap_or(0);
            let b = a + 1;
            let c = a + u32::try_from(grid + 1).unwrap_or(0);
            let d = c + 1;
            indices.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }
    let gltf_mesh = GltfMesh {
        name: Some("wavy_panel".to_string()),
        primitives: vec![Primitive {
            positions: pos.clone(),
            normals: nrm.clone(),
            colors: Vec::new(),
            texcoords: uvs.clone(),
            texcoord_sets: Vec::new(),
            tangents: Vec::new(),
            indices: indices.clone(),
            material: Some(0),
            joints: Vec::new(),
            weights: Vec::new(),
        }],
    };
    let dag = Arc::new(build_cluster_dag(&gltf_mesh, ClusterLimits::LIMITS_128_128));
    assert!(
        !dag.stream_pages.is_empty() && !dag.groups.is_empty(),
        "32x32 wavy mesh must cook into root + stream pages (got {} stream pages, {} groups)",
        dag.stream_pages.len(),
        dag.groups.len()
    );

    let mut scene = build_lit_scene();
    scene.sky = None;
    scene.geometry.lod_error_px = 0.25;
    let mut world = World::from_scene(scene);
    let mut mesh_verts = Vec::with_capacity(indices.len());
    let mut mesh_norms = Vec::with_capacity(indices.len());
    for &idx in &indices {
        let i = usize::try_from(idx).unwrap_or(0);
        mesh_verts.push(pos[i]);
        mesh_norms.push(nrm[i]);
    }
    let obj_idx = world.objects.len();
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [0.0, 1.7, -3.8],
            half: [2.1, 1.6, 0.4],
        },
        kind: DrawKind::Mesh {
            vertices: mesh_verts.into(),
            normals: mesh_norms.into(),
            texcoords: Default::default(),
            color: [0.06, 0.72, 0.14],
            colors: Default::default(),
            pose: identity_pose(),
            emission: [0.0; 3],
            surface: None,
        },
    });
    world.attach_cooked_dag(obj_idx, Arc::clone(&dag));

    let mut camera = Camera::new(0.0, 1.7, 0.0);
    camera.position = Vec3::new(0.0, 1.7, 0.4);
    camera.pitch = -0.02;

    let count_green = |pixels: &[u8]| -> u32 {
        let mut n = 0_u32;
        for bgra in pixels.chunks_exact(4) {
            let (b, g, r) = (bgra[0], bgra[1], bgra[2]);
            if g > 50 && g > r.saturating_add(20) && g > b.saturating_add(20) {
                n = n.saturating_add(1);
            }
        }
        n
    };

    // Frame 1: root-page-only admission -> draws root fallback cleanly and emits GPU GpuPageRequest.
    let frame1 = renderer
        .draw(&world, &camera, true)
        .expect("frame 1 draw failed")
        .expect("frame 1 readback missing");
    let stats1 = renderer.nanite_stream_stats();
    let green1 = count_green(&frame1);
    assert_eq!(renderer.shape_upload_bytes(), 0);
    assert!(stats1.root_bytes > 0, "root page must be resident on frame 1");
    assert_eq!(stats1.stream_bytes, 0, "no stream pages should upload before GPU feedback");
    assert!(
        green1 >= 2_000,
        "root fallback on frame 1 must render without holes (got {green1} green pixels)"
    );

    // Frames 2..4: GPU post-fence feedback streams finer child pages and flips group residency atomically.
    let mut frame_fine = Vec::new();
    let mut stats_fine = stats1;
    for _ in 0..3 {
        frame_fine = renderer
            .draw(&world, &camera, true)
            .expect("stream frame draw failed")
            .expect("stream frame readback missing");
        stats_fine = renderer.nanite_stream_stats();
        if stats_fine.stream_bytes > 0 {
            break;
        }
    }
    let green_fine = count_green(&frame_fine);
    assert!(
        stats_fine.stream_bytes > 0,
        "GPU GpuPageRequest feedback must stream child pages (stats={stats_fine:?})"
    );
    assert!(
        green_fine >= 2_000,
        "fine streamed DAG must render cleanly with zero holes (got {green_fine} green pixels)"
    );

    // Verify GeometrySettings raster_path + hiz knobs run cleanly on live frames.
    world.scene.geometry.raster_path = RasterPath::Software;
    world.scene.geometry.hiz = false;
    let frame_sw = renderer
        .draw(&world, &camera, true)
        .expect("SW raster path draw failed")
        .expect("SW readback missing");
    assert!(count_green(&frame_sw) >= 2_000, "RasterPath::Software must render cleanly");
    world.scene.geometry.raster_path = RasterPath::Indirect;
    let frame_hw = renderer
        .draw(&world, &camera, true)
        .expect("HW indirect raster path draw failed")
        .expect("HW readback missing");
    assert!(count_green(&frame_hw) >= 2_000, "RasterPath::Indirect must render cleanly");
    world.scene.geometry.raster_path = RasterPath::Auto;
    world.scene.geometry.hiz = true;

    // Force stream-page eviction by capping budget to root_bytes only -> instant parent fallback!
    renderer.set_nanite_stream_budget(ClusterStreamBudget {
        max_resident_bytes: stats_fine.root_bytes,
        per_frame_upload_bytes: 16 << 20,
        in_flight_frames: 0,
        relevancy_hold_frames: 60,
        dwell_frames: 0,
    });
    let frame_evict = renderer
        .draw(&world, &camera, true)
        .expect("eviction fallback frame failed")
        .expect("eviction readback missing");
    let stats_evict = renderer.nanite_stream_stats();
    let green_evict = count_green(&frame_evict);

    let mut rgb = Vec::with_capacity(frame_fine.len() / 4 * 3);
    for bgra in frame_fine.chunks_exact(4) {
        rgb.extend_from_slice(&[bgra[2], bgra[1], bgra[0]]);
    }
    let out_path = std::path::Path::new("genos-debug/nanite-presented/nanite_cooked_streaming.png");
    write_uncompressed_png(out_path, width, height, &rgb);
    println!(
        "NANITE_COOKED_STREAMING root_bytes={} fine_stream_bytes={} evictions={} green_root={} green_fine={} green_evict={} png={}",
        stats1.root_bytes,
        stats_fine.stream_bytes,
        stats_evict.evictions_total,
        green1,
        green_fine,
        green_evict,
        out_path.display()
    );

    assert!(
        stats_evict.evictions_total >= 1,
        "shrinking stream budget must evict stream pages (stats={stats_evict:?})"
    );
    assert_eq!(
        stats_evict.stream_bytes, 0,
        "all stream pages must evict when budget == root_bytes"
    );
    assert!(
        green_evict >= 2_000,
        "forced eviction must immediately fall back to resident parent with zero holes (got {green_evict})"
    );
}

fn write_sphere_glb(path: &std::path::Path, mesh: &GltfMesh) -> std::io::Result<()> {
    let prim = &mesh.primitives[0];
    let mut bin = Vec::new();
    let pos_off = bin.len();
    let (mut min_p, mut max_p) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for p in &prim.positions {
        for a in 0..3 {
            min_p[a] = min_p[a].min(p[a]);
            max_p[a] = max_p[a].max(p[a]);
            bin.extend_from_slice(&p[a].to_le_bytes());
        }
    }
    let pos_len = bin.len() - pos_off;
    let nrm_off = bin.len();
    for n in &prim.normals {
        for c in n {
            bin.extend_from_slice(&c.to_le_bytes());
        }
    }
    let nrm_len = bin.len() - nrm_off;
    let uv_off = bin.len();
    for uv in &prim.texcoords {
        for c in uv {
            bin.extend_from_slice(&c.to_le_bytes());
        }
    }
    let uv_len = bin.len() - uv_off;
    let idx_off = bin.len();
    for &i in &prim.indices {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    let idx_len = bin.len() - idx_off;
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }

    let mut json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0}}],"materials":[{{"pbrMetallicRoughness":{{"baseColorFactor":[0.06,0.72,0.14,1.0],"metallicFactor":0.0,"roughnessFactor":0.85}}}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2}},"indices":3,"material":0}}]}}],"buffers":[{{"byteLength":{}}}],"bufferViews":[{{"buffer":0,"byteOffset":{},"byteLength":{}}},{{"buffer":0,"byteOffset":{},"byteLength":{}}},{{"buffer":0,"byteOffset":{},"byteLength":{}}},{{"buffer":0,"byteOffset":{},"byteLength":{}}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":{},"type":"VEC3","min":[{},{},{}],"max":[{},{},{}]}},{{"bufferView":1,"componentType":5126,"count":{},"type":"VEC3"}},{{"bufferView":2,"componentType":5126,"count":{},"type":"VEC2"}},{{"bufferView":3,"componentType":5125,"count":{},"type":"SCALAR"}}]}}"#,
        bin.len(),
        pos_off,
        pos_len,
        nrm_off,
        nrm_len,
        uv_off,
        uv_len,
        idx_off,
        idx_len,
        prim.positions.len(),
        min_p[0],
        min_p[1],
        min_p[2],
        max_p[0],
        max_p[1],
        max_p[2],
        prim.normals.len(),
        prim.texcoords.len(),
        prim.indices.len(),
    )
    .into_bytes();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }

    let total_len = 12 + 8 + json.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total_len);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2_u32.to_le_bytes());
    glb.extend_from_slice(&u32::try_from(total_len).unwrap_or(0).to_le_bytes());
    glb.extend_from_slice(&u32::try_from(json.len()).unwrap_or(0).to_le_bytes());
    glb.extend_from_slice(&0x4E4F_534A_u32.to_le_bytes());
    glb.extend_from_slice(&json);
    glb.extend_from_slice(&u32::try_from(bin.len()).unwrap_or(0).to_le_bytes());
    glb.extend_from_slice(&0x004E_4942_u32.to_le_bytes());
    glb.extend_from_slice(&bin);
    std::fs::write(path, glb)
}

/// Proves that `genos-cook --sidecar` generates `<file>.gcook` v3, `load_gltf_file`
/// auto-registers its per-primitive `ClusterDag`, `World::add_gltf` attaches it without
/// caller changes, and the live GPU loop renders root fallback + streams child pages.
#[test]
fn sidecar_gcook_auto_loads_streams_and_renders_via_add_gltf() {
    let dir = std::env::temp_dir().join(format!("genos-sidecar-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create sidecar temp dir");
    let glb_path = dir.join("sphere.glb");
    let mesh = make_uv_sphere_mesh(48, 96);
    write_sphere_glb(&glb_path, &mesh).expect("write sphere glb");

    let (first, sidecar_path) =
        genos_cook::cook_sidecar(&glb_path, genos_cook::Threads::ONE).expect("cook_sidecar");
    assert_eq!(first, genos_cook::Outcome::Cooked);
    assert!(sidecar_path.is_file());
    let (second, _) =
        genos_cook::cook_sidecar(&glb_path, genos_cook::Threads::ONE).expect("cook_sidecar repeat");
    assert_eq!(second, genos_cook::Outcome::UpToDate);

    let scene = genos_load::load_gltf_file(&glb_path).expect("load_gltf_file with sidecar");
    let mut world_scene = build_lit_scene();
    world_scene.sky = None;
    let mut world = World::from_scene(world_scene);
    let place = [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 2.0, -3.5, 1.0,
    ];
    let objects = world.add_gltf(&scene, &place, false);
    assert_eq!(objects.len(), 1);
    let dag = world
        .cooked_dag(objects[0])
        .expect("sidecar .gcook v3 must auto-attach via add_gltf");
    assert!(
        !dag.stream_pages.is_empty(),
        "48x96 sphere sidecar must emit stream pages"
    );

    let (width, height) = (640_u32, 360_u32);
    let mut renderer = Renderer::open_offscreen(width, height).expect("renderer creation failed");
    let mut camera = Camera::new(0.0, 2.0, 0.0);
    camera.position = Vec3::new(0.0, 2.0, 0.8);
    camera.view_tan = 0.65;

    let count_green = |bgra_bytes: &[u8]| -> usize {
        bgra_bytes
            .chunks_exact(4)
            .filter(|px| px[1] > 50 && px[1] > px[2].saturating_add(20) && px[1] > px[0].saturating_add(20))
            .count()
    };

    let frame1 = renderer
        .draw(&world, &camera, true)
        .expect("sidecar frame 1 failed")
        .expect("sidecar frame 1 readback missing");
    let green1 = count_green(&frame1);
    let stats1 = renderer.nanite_stream_stats();
    assert!(
        green1 >= 2_000,
        "sidecar root page must render cleanly (got green1={green1})"
    );
    assert_eq!(renderer.shape_upload_bytes(), 0);
    assert!(stats1.root_bytes > 0, "sidecar root page must be resident on frame 1");

    let mut stats = stats1;
    for _ in 0..3 {
        let frame = renderer
            .draw(&world, &camera, true)
            .expect("sidecar stream frame failed")
            .expect("sidecar stream readback missing");
        let green_fine = count_green(&frame);
        stats = renderer.nanite_stream_stats();
        assert!(green_fine >= 2_000, "sidecar stream frame must stay green (got {green_fine})");
        if stats.stream_bytes > 0 {
            break;
        }
    }
    assert!(
        stats.stream_bytes > 0,
        "sidecar DAG must stream child pages via GPU feedback (stats={stats:?})"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nanite_mown_grass_uses_plant_candidates_and_moves_in_wind() {
    use genos_foliage::{Wind, grass::{Grass, Stroke}};
    use genos_render::{DebugView, ViewMode, foliage::GrassDraw};
    let mut renderer = Renderer::open_offscreen(640, 360).expect("offscreen renderer");
    renderer.set_debug_view(DebugView { mode: ViewMode::Albedo, ..DebugView::default() });
    let mut scene = Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 40.,
        half_z: 40.,
        color: [0.32, 0.22, 0.12],
    });
    scene.ceiling = None;
    scene.lighting = build_lit_scene().lighting;
    let mut world = World::from_scene(scene);
    let mut grass = Grass::landscape(Vec3::ZERO);
    grass.apply(Stroke {
        center: [0., 0.],
        radius: 32.,
        density: 200,
        length: [0.12, 0.25],
        width: 0.015,
        seed: 51,
    }, |_, _| Some(0.)).expect("paint mown field");
    let mut draw = GrassDraw::new(&mut world, &grass);
    let mut camera = Camera::new(0., 0., 0.);
    camera.position.y = 0.8;
    camera.pitch = -0.14;
    let calm = renderer.draw(&world, &camera, true).unwrap().unwrap();
    let candidates = renderer.plant_cull_stats().gpu_candidates;
    assert!(candidates > 100, "missing Nanite grass candidates: {candidates}");
    grass.step(0.1, 1.2, &Wind::new(Vec3::X * 5., 0.25, 13), &[]);
    draw.sync(&mut world, &grass);
    let moving = renderer.draw(&world, &camera, true).unwrap().unwrap();
    let mut rgb = Vec::new();
    let mut changed = 0;
    for (a, b) in calm.chunks_exact(4).zip(moving.chunks_exact(4)) {
        rgb.extend_from_slice(&[b[2], b[1], b[0]]);
        if b[1] > b[0] && b[1] > b[2] && a[1].abs_diff(b[1]) > 6 {
            changed += 1;
        }
    }
    let path = std::path::Path::new("genos-debug/nanite-presented/mown_grass.png");
    write_uncompressed_png(path, 640, 360, &rgb);
    eprintln!("Nanite grass candidates {candidates}, moving green pixels {changed}");
    assert!(changed > 500, "missing mown grass wind");
}
