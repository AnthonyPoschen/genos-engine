#![expect(
    clippy::expect_used,
    reason = "the build stops when a host tool or OUT_DIR is missing"
)]
#![expect(
    clippy::format_push_string,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::manual_assert,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::panic,
    reason = "the build stops when a host tool or OUT_DIR is missing"
)]
#![allow(
    clippy::disallowed_methods,
    reason = "the build reads OUT_DIR from Cargo"
)]
#![expect(
    clippy::unwrap_used,
    reason = "the build stops when a host tool or OUT_DIR is missing"
)]

use std::path::PathBuf;
use std::process::Command;

fn main() {
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    #[cfg(feature = "knockout")]
    for name in ["NORMAL_DISTANCE", "NORMAL_ORIENTATION"] {
        compile_glslc_define(
            "shaders/gbuffer.frag",
            &out.join(format!("{name}.frag.spv")),
            &format!("KNOCKOUT_{name}"),
        );
    }
    let raster = compile_raster_modules(&out);
    let reflection_spv = reflection_shaders(&out);
    let media = compile_media_modules(&out);
    let denoise = compile_denoise_modules(&out);
    let lighting = compile_lighting_modules(&out);
    write_shader_glue(&out, &raster, &media, &denoise, &lighting, &reflection_spv);
    rerun_shader_pieces();
}

struct RasterModules {
    vert: PathBuf,
    frag: PathBuf,
    depth_mask: PathBuf,
    wire_vert: PathBuf,
    wire: PathBuf,
    audio: PathBuf,
    fxaa: PathBuf,
}

fn compile_raster_modules(out: &std::path::Path) -> RasterModules {
    RasterModules {
        vert: compile("shaders/scene.vert", &out.join("scene.vert.spv")),
        frag: compile("shaders/overlay.frag", &out.join("overlay.frag.spv")),
        depth_mask: compile("shaders/depth_mask.frag", &out.join("depth_mask.frag.spv")),
        wire_vert: compile("shaders/wire.vert", &out.join("wire.vert.spv")),
        wire: compile("shaders/wire.frag", &out.join("wire.frag.spv")),
        audio: compile("shaders/transmit.comp", &out.join("transmit.comp.spv")),
        fxaa: compile("shaders/fxaa.comp", &out.join("fxaa.comp.spv")),
    }
}

struct MediaModules {
    check: PathBuf,
    inject: PathBuf,
    integrate: PathBuf,
}

/// Media and froxel modules, and the compile-only checks that sit with them.
fn compile_media_modules(out: &std::path::Path) -> MediaModules {
    // Compile check only: no pass includes lighting_check.comp yet.
    let _lighting_check = compile(
        "shaders/lighting_check.comp",
        &out.join("lighting_check.comp.spv"),
    );
    let media = MediaModules {
        check: compile(
            "shaders/media_check.comp",
            &out.join("media_check.comp.spv"),
        ),
        inject: compile(
            "shaders/froxel_inject.comp",
            &out.join("froxel_inject.comp.spv"),
        ),
        integrate: compile(
            "shaders/froxel_integrate.comp",
            &out.join("froxel_integrate.comp.spv"),
        ),
    };
    // Not embedded: catches errors in a piece no pass includes yet.
    let reflections_check = "shaders/reflections_check.comp";
    println!("cargo:rerun-if-changed={reflections_check}");
    compile(reflections_check, &out.join("reflections_check.comp.spv"));
    // Not embedded: GPU parity fixture for pbr_brdf.glsl (tests/pbr_parity.rs).
    let pbr_check = "shaders/pbr_check.comp";
    println!("cargo:rerun-if-changed={pbr_check}");
    println!("cargo:rerun-if-changed=shaders/pbr_brdf.glsl");
    compile(pbr_check, &out.join("pbr_check.comp.spv"));
    media
}

struct DenoiseModules {
    reach: PathBuf,
}

fn compile_denoise_modules(out: &std::path::Path) -> DenoiseModules {
    let reach = compile(
        "shaders/lighting_reach.comp",
        &out.join("lighting_reach.comp.spv"),
    );
    DenoiseModules { reach }
}

fn compile_lighting_modules(out: &std::path::Path) -> Vec<(&'static str, PathBuf)> {
    [
        ("GBUFFER_VERT_SPV", "gbuffer.vert"),
        ("GBUFFER_FRAG_SPV", "gbuffer.frag"),
        ("LIGHTING_COMPACT_SPV", "lighting_compact.comp"),
        ("LIGHTING_PLACE_SPV", "lighting_noop.comp"),
        ("LIGHTING_TRACE_SPV", "lighting_trace.comp"),
        ("LIGHTING_DIRECT_SPV", "lighting_direct.comp"),
        ("LIGHTING_GATHER_SPV", "lighting_noop.comp"),
        ("LIGHTING_FILTER_SPV", "lighting_noop.comp"),
        ("LIGHTING_CACHE_SPV", "lighting_cache.comp"),
        ("LIGHTING_COMPOSE_SPV", "lighting_compose.comp"),
        // Compiled into the binary. The pipeline is created the first time a
        // small sun step asks for it, not at startup, so the nine lighting
        // pipelines and their compile stay the lighting set.
        ("SUN_COMPOSE_SPV", "lighting_sun_compose.comp"),
        ("HDR_AGX_SPV", "hdr_agx.comp"),
        ("HDR_BLOOM_SPV", "hdr_bloom.comp"),
        ("HDR_METER_SPV", "hdr_meter.comp"),
        // The cone-traced cascades (experimental, lighting key cone_cascades).
        ("CONE_INSERT_SPV", "cone_insert.comp"),
        ("CONE_COMPACT_SPV", "cone_compact.comp"),
        ("CONE_CHAIN_SPV", "cone_chain.comp"),
        ("CONE_TRACE_SPV", "cone_trace.comp"),
        ("CONE_WEIGHTS_SPV", "cone_weights.comp"),
        ("CONE_MERGE_SPV", "cone_merge.comp"),
        ("CONE_SHADE_SPV", "cone_shade.comp"),
        ("CONE_LAMPS_SPV", "cone_lamps.comp"),
        ("CONE_SPREAD_SPV", "cone_spread.comp"),
        ("CONE_LIGHT_SPV", "cone_light.comp"),
        ("CONE_LANDSCAPE_SPV", "cone_landscape.comp"),
        ("CONE_WORLD_SPV", "cone_world.comp"),
        ("CONE_SUN_SPV", "cone_sun.comp"),
        ("CONE_RESOLVE_SPV", "cone_resolve.comp"),
        ("CONE_FILL_SPV", "cone_fill.comp"),
        ("CONE_TARGETS_SPV", "cone_targets.comp"),
        ("CONE_LAMP_SPV", "cone_lamp.comp"),
        ("CONE_MAP_LIST_SPV", "cone_map_list.comp"),
        ("CONE_MAP_TRACE_SPV", "cone_map_trace.comp"),
        ("CONE_SPECULAR_SPV", "cone_specular.comp"),
        ("CONE_STARTUP_DIRECT_SPV", "cone_startup_direct.comp"),
    ]
    .iter()
    .map(|(name, file)| {
        let src = format!("shaders/{file}");
        println!("cargo:rerun-if-changed={src}");
        let dest = out.join(format!("{file}.spv"));
        // Every compose compile, flags on or off, loads the cache relight.
        // The neighbour walk is not in the module.
        let spv = if *file == "lighting_compose.comp" || *file == "lighting_sun_compose.comp" {
            compile_args(
                &src,
                &dest,
                &["-DGENOS_COMPOSE_NO_WALK=1", "-DGENOS_LEVEL0_PICTURE=1"],
            )
        } else {
            compile(&src, &dest)
        };
        (*name, spv)
    })
    .collect()
}

fn write_shader_glue(
    out: &std::path::Path,
    raster: &RasterModules,
    media: &MediaModules,
    denoise: &DenoiseModules,
    lighting: &[(&str, PathBuf)],
    reflection_spv: &[(&str, PathBuf)],
) {
    let glue = out.join("shaders.rs");
    std::fs::write(
        &glue,
        format!(
            "pub static VERT_SPV: &[u8] = include_bytes!(\"{}\");\npub static FRAG_SPV: &[u8] = include_bytes!(\"{}\");\npub static DEPTH_MASK_SPV: &[u8] = include_bytes!(\"{}\");\npub static WIRE_VERT_SPV: &[u8] = include_bytes!(\"{}\");\npub static WIRE_FRAG_SPV: &[u8] = include_bytes!(\"{}\");\npub static AUDIO_SPV: &[u8] = include_bytes!(\"{}\");\npub static FXAA_SPV: &[u8] = include_bytes!(\"{}\");\npub static MEDIA_CHECK_SPV: &[u8] = include_bytes!(\"{}\");\npub static FROXEL_INJECT_SPV: &[u8] = include_bytes!(\"{}\");\npub static FROXEL_INTEGRATE_SPV: &[u8] = include_bytes!(\"{}\");\n",
            raster.vert.display(),
            raster.frag.display(),
            raster.depth_mask.display(),
            raster.wire_vert.display(),
            raster.wire.display(),
            raster.audio.display(),
            raster.fxaa.display(),
            media.check.display(),
            media.inject.display(),
            media.integrate.display()
        ),
    )
    .unwrap();
    let mut glue_text = std::fs::read_to_string(&glue).unwrap();
    for (name, path) in lighting {
        glue_text.push_str(&format!(
            "pub static {name}: &[u8] = include_bytes!(\"{}\");\n",
            path.display()
        ));
    }
    glue_text.push_str(&format!(
        "pub static LIGHTING_REACH_SPV: &[u8] = include_bytes!(\"{}\");\n",
        denoise.reach.display()
    ));
    for (name, path) in reflection_spv {
        glue_text.push_str(&format!(
            "pub static {name}: &[u8] = include_bytes!(\"{}\");\n",
            path.display()
        ));
    }
    append_hdr_compose(&mut glue_text, out);
    append_restir(&mut glue_text, out);
    append_particles(&mut glue_text, out);
    for (name, source) in [
        ("PLANT_DEPTH_VERT", "plant_depth.vert"),
        ("PLANT_DEPTH_FRAG", "plant_depth.frag"),
        ("PLANT_GBUFFER_VERT", "gbuffer.vert"),
        ("PLANT_GBUFFER_FRAG", "gbuffer.frag"),
    ] {
        let spv = compile_glslc_define(
            &format!("shaders/{source}"),
            &out.join(format!("{name}.spv")),
            "PLANT_DRAW",
        );
        glue_text.push_str(&format!(
            "pub static {name}: &[u8] = include_bytes!(\"{}\");\n",
            spv.display()
        ));
    }
    let plants = compile("shaders/plant_cull.comp", &out.join("plant_cull.comp.spv"));
    glue_text.push_str(&format!(
        "pub static PLANT_CULL_SPV: &[u8] = include_bytes!(\"{}\");\n", plants.display()
    ));
    let pyramid = compile("shaders/plant_hiz.comp", &out.join("plant_hiz.comp.spv"));
    let occlusion = compile_glslc_define(
        "shaders/plant_cull.comp", &out.join("plant_occlusion.spv"), "PLANT_HIZ",
    );
    for (name, spv) in [("PLANT_HIZ_SPV", pyramid), ("PLANT_OCCLUSION_SPV", occlusion)] {
        glue_text.push_str(&format!(
            "pub static {name}: &[u8] = include_bytes!(\"{}\");\n",
            spv.display()
        ));
    }
    std::fs::write(&glue, glue_text).unwrap();
}

fn append_restir(glue_text: &mut String, out: &std::path::Path) {
    println!("cargo:rerun-if-changed=shaders/restir_reach.glsl");
    let direct = compile_glslc_define(
        "shaders/lighting_direct.comp",
        &out.join("lighting_direct_restir.comp.spv"),
        "GENOS_RESTIR_DI",
    );
    glue_text.push_str(&format!(
        "pub static LIGHTING_DIRECT_RESTIR_SPV: &[u8] = include_bytes!(\"{}\");\n",
        direct.display()
    ));
}

fn append_particles(glue_text: &mut String, out: &std::path::Path) {
    let comp = compile("shaders/particles.comp", &out.join("particles.comp.spv"));
    let emit = compile("shaders/particles_emit.comp", &out.join("particles_emit.comp.spv"));
    let touch_read = compile(
        "shaders/particles_touch_read.comp",
        &out.join("particles_touch_read.comp.spv"),
    );
    let vert = compile("shaders/particles.vert", &out.join("particles.vert.spv"));
    let frag = compile("shaders/particles.frag", &out.join("particles.frag.spv"));
    let hdr = compile("shaders/particles_hdr.comp", &out.join("particles_hdr.comp.spv"));
    glue_text.push_str(&format!(
        "pub static PARTICLES_COMP_SPV: &[u8] = include_bytes!(\"{}\");\n",
        comp.display()
    ));
    glue_text.push_str(&format!(
        "pub static PARTICLES_EMIT_SPV: &[u8] = include_bytes!(\"{}\");\n",
        emit.display()
    ));
    glue_text.push_str(&format!(
        "pub static PARTICLES_TOUCH_READ_SPV: &[u8] = include_bytes!(\"{}\");\n",
        touch_read.display()
    ));
    glue_text.push_str(&format!(
        "pub static PARTICLES_VERT_SPV: &[u8] = include_bytes!(\"{}\");\n",
        vert.display()
    ));
    glue_text.push_str(&format!(
        "pub static PARTICLES_FRAG_SPV: &[u8] = include_bytes!(\"{}\");\n",
        frag.display()
    ));
    glue_text.push_str(&format!(
        "pub static PARTICLES_HDR_SPV: &[u8] = include_bytes!(\"{}\");\n",
        hdr.display()
    ));
}

fn reflection_shaders(out: &std::path::Path) -> Vec<(&'static str, PathBuf)> {
    [
        ("REFLECTION_FRAME_SPV", "reflections_frame.comp"),
        ("REFLECTION_WATER_SPV", "reflections_water.frag"),
        ("REFLECTION_ALBEDO_SPV", "reflections_albedo.frag"),
        ("WATER_SURFACE_SPV", "water_surface.vert"),
        ("REFLECTION_QUAD_SPV", "reflections_quad.vert"),
        ("REFLECTION_PORTAL_SPV", "reflections_portal.vert"),
        ("REFLECTION_COMPOSITE_SPV", "reflections_composite.frag"),
        ("REFLECTION_GGX_SPV", "reflections_ggx.frag"),
    ]
    .into_iter()
    .map(|(name, file)| {
        let src = format!("shaders/{file}");
        (name, compile(&src, &out.join(format!("{file}.spv"))))
    })
    .collect()
}

fn rerun_shader_pieces() {
    for piece in [
        "cone_common.glsl",
        "cone_environment.glsl",
        "cone_visibility.glsl",
        "cone_weights.glsl",
        "cone_lamp_on.glsl",
        "skin_dqs.glsl",
        "strands.glsl",
        "grass_tuft.glsl",
        "grass_cover.glsl",
        "grass_palette.glsl",
        "terrain_morph.glsl",
        "detail_height.glsl",
        "cone_gather.glsl",
        "cone_landscape.glsl",
        "cone_specular.glsl",
        "lighting_common.glsl",
        "lighting_screen_probe.glsl",
        "lighting_pack.glsl",
        "lighting_cache.glsl",
        "lighting_cascade.glsl",
        "lighting_cache_slots.glsl",
        "lighting_lamp_pick.glsl",
        "lighting_sun_compose.comp",
        "media.glsl",
        "media_check.comp",
        "froxel_common.glsl",
        "froxel_inject.comp",
        "froxel_integrate.comp",
        "froxel_compose.glsl",
        "lighting_check.comp",
        "lighting_sh_drain.comp",
        "lighting_cascade_pub.comp",
        "lighting_cascade_l0_trace.comp",
        "lighting_cascade_l0_shade.comp",
        "lighting_cascade_upper_claim.comp",
        "lighting_cascade_upper_pick.comp",
        "lighting_cascade_upper_trace.comp",
        "lighting_cascade_upper_shade.comp",
        "scene.vert",
        "gbuffer.vert",
        "instance_ssbo.glsl",
        "overlay.frag",
        "depth_mask.frag",
        "material_atlas.glsl",
        "gbuffer_layout.glsl",
        "wire.vert",
        "wire.frag",
        "scene_rays.glsl",
        "restir_reach.glsl",
        "mesh_field.glsl",
        "landscape_sun.glsl",
        "reflections.glsl",
        "reflections_frame.comp",
        "reflections_water.frag",
        "reflections_albedo.frag",
        "reflections_quad.vert",
        "water_surface.vert",
        "ocean_motion.glsl",
        "water_data.glsl",
        "water_light.glsl",
        "water_caustics.glsl",
        "water_reflection.glsl",
        "reflections_portal.vert",
        "reflections_composite.frag",
        "reflections_ggx.frag",
        "reflections_check.comp",
        "pbr_brdf.glsl",
        "pbr_check.comp",
        "scene_data.glsl",
        "scene_projection.glsl",
        "dither.glsl",
        "hdr_shoulder.glsl",
        "hdr_meter.comp",
        "hdr_display.glsl",
        "hdr_agx.comp",
        "scope_lens.glsl",
        "scope_portal.glsl",
        "transmit.comp",
        "fxaa.comp",
        "plant_cull.comp",
        "plant_hiz.comp",
        "plant_occlusion.glsl",
        "plant_depth.vert",
        "plant_depth.frag",
        "plant_skyline.glsl",
        "particles.comp",
        "particles_touch_read.comp",
        "particles.vert",
        "particles.frag",
        "particles_hdr.comp",
    ] {
        println!("cargo:rerun-if-changed=shaders/{piece}");
    }
}

/// HDR compose stores scene radiance. The plain compile does not declare it.
fn append_hdr_compose(glue_text: &mut String, out: &std::path::Path) {
    let compose_hdr = compile_defines(
        "shaders/lighting_compose.comp",
        &out.join("lighting_compose_hdr.comp.spv"),
        &[
            "GENOS_HDR_COMPOSE",
            "GENOS_COMPOSE_NO_WALK",
            "GENOS_LEVEL0_PICTURE",
        ],
    );
    // #142: the compose writes, run just before the read-only compose.
    // The walk stays out of this compile. Maintenance enqueues. The drain gathers.
    let maint = compile_args(
        "shaders/lighting_compose.comp",
        &out.join("lighting_compose_maint.comp.spv"),
        &["-DGENOS_COMPOSE_MAINT", "-DGENOS_COMPOSE_NO_WALK=1"],
    );
    glue_text.push_str(&format!(
        "pub static LIGHTING_COMPOSE_MAINT_SPV: &[u8] = include_bytes!(\"{}\");\n",
        maint.display()
    ));
    // The neighbour walk lives here, after maintenance and before compose.
    let drain = compile(
        "shaders/lighting_sh_drain.comp",
        &out.join("lighting_sh_drain.comp.spv"),
    );
    glue_text.push_str(&format!(
        "pub static LIGHTING_SH_DRAIN_SPV: &[u8] = include_bytes!(\"{}\");\n",
        drain.display()
    ));
    let sun_hdr = compile_defines(
        "shaders/lighting_sun_compose.comp",
        &out.join("lighting_sun_compose_hdr.comp.spv"),
        &[
            "GENOS_HDR_COMPOSE",
            "GENOS_COMPOSE_NO_WALK",
            "GENOS_LEVEL0_PICTURE",
        ],
    );
    // Level-0 resolve, after the lattice drain and before picture compose.
    let cascade_pub = compile(
        "shaders/lighting_cascade_pub.comp",
        &out.join("lighting_cascade_pub.comp.spv"),
    );
    glue_text.push_str(&format!(
        "pub static LIGHTING_CASCADE_PUB_SPV: &[u8] = include_bytes!(\"{}\");\n",
        cascade_pub.display()
    ));
    let cascade_l0_trace = compile(
        "shaders/lighting_cascade_l0_trace.comp",
        &out.join("lighting_cascade_l0_trace.comp.spv"),
    );
    glue_text.push_str(&format!(
        "pub static LIGHTING_CASCADE_L0_TRACE_SPV: &[u8] = include_bytes!(\"{}\");\n",
        cascade_l0_trace.display()
    ));
    let cascade_l0_shade = compile(
        "shaders/lighting_cascade_l0_shade.comp",
        &out.join("lighting_cascade_l0_shade.comp.spv"),
    );
    glue_text.push_str(&format!(
        "pub static LIGHTING_CASCADE_L0_SHADE_SPV: &[u8] = include_bytes!(\"{}\");\n",
        cascade_l0_shade.display()
    ));
    for (src, sym) in [
        (
            "shaders/lighting_cascade_upper_claim.comp",
            "LIGHTING_CASCADE_UPPER_CLAIM_SPV",
        ),
        (
            "shaders/lighting_cascade_upper_pick.comp",
            "LIGHTING_CASCADE_UPPER_PICK_SPV",
        ),
        (
            "shaders/lighting_cascade_upper_trace.comp",
            "LIGHTING_CASCADE_UPPER_TRACE_SPV",
        ),
        (
            "shaders/lighting_cascade_upper_shade.comp",
            "LIGHTING_CASCADE_UPPER_SHADE_SPV",
        ),
    ] {
        let name = src.rsplit('/').next().expect("shader");
        let spv = compile(src, &out.join(format!("{name}.spv")));
        glue_text.push_str(&format!(
            "pub static {sym}: &[u8] = include_bytes!(\"{}\");\n",
            spv.display()
        ));
    }
    glue_text.push_str(&format!(
        "pub static LIGHTING_COMPOSE_HDR_SPV: &[u8] = include_bytes!(\"{}\");\n",
        compose_hdr.display()
    ));
    glue_text.push_str(&format!(
        "pub static SUN_COMPOSE_HDR_SPV: &[u8] = include_bytes!(\"{}\");\n",
        sun_hdr.display()
    ));
}

fn compile(src: &str, dest: &std::path::Path) -> PathBuf {
    compile_args(src, dest, &[])
}

/// `glslc -D`. The macro has to change the module: a ignored `-D` would ship
/// the reservoir shade under the plain name.
fn compile_glslc_define(src: &str, dest: &std::path::Path, define: &str) -> PathBuf {
    let flag = format!("-D{define}");
    compile_args(src, dest, &[&flag])
}

fn compile_args(src: &str, dest: &std::path::Path, extra: &[&str]) -> PathBuf {
    let mut args = vec![src];
    args.extend(extra);
    args.extend(["-o", dest.to_str().unwrap()]);
    let status = Command::new("glslc").args(&args).status().expect("glslc");
    if !status.success() {
        panic!("glslc failed for {src} {extra:?}");
    }
    dest.to_path_buf()
}

fn compile_defines(src: &str, dest: &std::path::Path, defines: &[&str]) -> PathBuf {
    let flags: Vec<String> = defines.iter().map(|define| format!("-D{define}")).collect();
    let mut args = vec![
        "-V".to_string(),
        "--target-env".to_string(),
        "vulkan1.0".to_string(),
    ];
    args.extend(flags);
    args.push(src.to_string());
    args.push("-o".to_string());
    args.push(dest.to_str().unwrap().to_string());
    let status = Command::new("glslangValidator")
        .args(&args)
        .status()
        .expect("glslangValidator");
    if !status.success() {
        panic!("glslangValidator failed for {src} {defines:?}");
    }
    dest.to_path_buf()
}
