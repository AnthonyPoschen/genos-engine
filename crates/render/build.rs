#![expect(
    clippy::expect_used,
    reason = "the build stops when a host tool or OUT_DIR is missing"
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

use std::fmt::Write;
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
        compile_glslc_define(
            "shaders/vis_shade.comp",
            &out.join(format!("vis_shade_{name}.comp.spv")),
            &format!("KNOCKOUT_{name}"),
        );
    }
    compile("shaders/glass.frag", &out.join("glass.frag.spv"));
    let raster = compile_raster_modules(&out);
    let reflection_spv = reflection_shaders(&out);
    let media = compile_media_modules(&out);
    let denoise = compile_denoise_modules(&out);
    let lighting = compile_lighting_modules(&out);
    write_shader_glue(&out, &raster, &media, &denoise, &lighting, &reflection_spv);
    rerun_shader_pieces();
    println!("cargo:rerun-if-changed=shaders/blade.glsl");
    println!("cargo:rerun-if-changed=shaders/rock.glsl");
    println!("cargo:rerun-if-changed=shaders/leaf_light.glsl");
}

struct RasterModules {
    vert: PathBuf,
    frag: PathBuf,
    depth_mask: PathBuf,
    wire_vert: PathBuf,
    wire: PathBuf,
    audio: PathBuf,
    fxaa: PathBuf,
    taa: PathBuf,
    native_aa: PathBuf,
}

fn compile_raster_modules(out: &std::path::Path) -> RasterModules {
    RasterModules {
        vert: compile("shaders/scene.vert", &out.join("scene.vert.spv")),
        frag: compile("shaders/overlay.frag", &out.join("overlay.frag.spv")),
        depth_mask: compile("shaders/depth_mask.frag", &out.join("depth_mask.frag.spv")),
        wire_vert: compile("shaders/wire.vert", &out.join("wire.vert.spv")),
        wire: compile("shaders/wire.frag", &out.join("wire.frag.spv")),
        audio: compile("shaders/transmit.comp", &out.join("transmit.comp.spv")),
        taa: compile("shaders/taa.comp", &out.join("taa.comp.spv")),
        native_aa: compile("shaders/native_aa.comp", &out.join("native_aa.comp.spv")),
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
        ("CONE_LAMP_STARTS_SPV", "cone_lamp_starts.comp"),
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
    .chain([
        ("CONE_RAY_SHADE_SPV", "cone_shade"),
        ("CONE_RAY_SUN_SPV", "cone_sun"),
        ("CONE_RAY_RESOLVE_SPV", "cone_resolve"),
        ("CONE_RAY_FILL_SPV", "cone_fill"),
        ("CONE_RAY_LIGHT_SPV", "cone_light"),
        ("CONE_RAY_STARTUP_SPV", "cone_startup_direct"),
        ("CONE_RAY_LANDSCAPE_SPV", "cone_landscape"),
        ("CONE_RAY_SPECULAR_SPV", "cone_specular"),
    ].into_iter().map(|(name, shader)| {
        let path = out.join(format!("{shader}.ray.spv"));
        (name, compile_args(&format!("shaders/{shader}.comp"), &path,
            &["--target-env=vulkan1.2", "-DGENOS_RAY_QUERY=1"]))
    }))
    .collect()
}

// Read the compiled std430 offset. A mismatched scene header made the first
// landscape lighting dispatch interpret monitor data as lamps and grid indices.
fn scene_tail_offset(path: &std::path::Path) -> u32 {
    let bytes = std::fs::read(path).expect("compiled landscape shader");
    let words: Vec<_> = bytes.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
    let mut module = &words[5..]; // SPIR-V header
    let mut tail = None;
    while let Some(&header) = module.first() {
        let count = usize::try_from(header >> 16).unwrap();
        assert!(count > 0, "empty SPIR-V instruction");
        let (op, rest) = module.split_at(count);
        module = rest;
        match (header & 0xffff, op) {
            // OpMemberName followed by OpMemberDecorate Offset.
            (6, [_, block, member, name, 0]) if name.to_le_bytes() == *b"tail" => {
                tail = Some((*block, *member));
            }
            (72, [_, block, member, 35, offset]) if tail == Some((*block, *member)) => {
                return *offset;
            }
            _ => {}
        }
    }
    panic!("missing SceneData.tail offset in cone_landscape.comp");
}

fn append_shader(text: &mut String, name: &str, path: &std::path::Path) {
    let file = path.file_name().unwrap().to_str().unwrap();
    writeln!(text, "pub static {name}: &[u8] = include_bytes!({file:?});").unwrap();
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
    let mut glue_text = String::new();
    for (name, path) in [
        ("VERT_SPV", &raster.vert),
        ("FRAG_SPV", &raster.frag),
        ("DEPTH_MASK_SPV", &raster.depth_mask),
        ("WIRE_VERT_SPV", &raster.wire_vert),
        ("WIRE_FRAG_SPV", &raster.wire),
        ("AUDIO_SPV", &raster.audio),
        ("TAA_SPV", &raster.taa),
        ("NATIVE_AA_SPV", &raster.native_aa),
        ("FXAA_SPV", &raster.fxaa),
        ("MEDIA_CHECK_SPV", &media.check),
        ("FROXEL_INJECT_SPV", &media.inject),
        ("FROXEL_INTEGRATE_SPV", &media.integrate),
        ("LIGHTING_REACH_SPV", &denoise.reach),
    ] {
        append_shader(&mut glue_text, name, path);
    }
    let tail = scene_tail_offset(&out.join("cone_landscape.comp.spv"));
    writeln!(glue_text, "const _: () = assert!(crate::pack::SCENE_TAIL == {tail}, \"Rust scene header disagrees with SceneData.tail in cone_landscape.comp\");").unwrap();
    for (name, path) in lighting.iter().chain(reflection_spv) {
        append_shader(&mut glue_text, name, path);
    }
    append_hdr_compose(&mut glue_text, out);
    append_restir(&mut glue_text, out);
    append_particles(&mut glue_text, out);
    for (name, source) in [("MIRROR_VERT", "scene.vert"), ("MIRROR_FRAG", "reflections_albedo.frag")] {
        let spv = compile_glslc_define(
            &format!("shaders/{source}"),
            &out.join(format!("{name}.spv")),
            "MIRROR_VIEW",
        );
        append_shader(&mut glue_text, name, &spv);
    }
    let shelter = compile("shaders/weather_shelter.comp", &out.join("weather_shelter.comp.spv"));
    append_shader(&mut glue_text, "WEATHER_SHELTER_SPV", &shelter);
    let shadow = compile("shaders/weather_shadow.comp", &out.join("weather_shadow.comp.spv"));
    let air = compile("shaders/weather_air.comp", &out.join("weather_air.comp.spv"));
    append_shader(&mut glue_text, "WEATHER_AIR_SPV", &air);
    let sky = compile("shaders/weather_sky.comp", &out.join("weather_sky.comp.spv"));
    append_shader(&mut glue_text, "WEATHER_SHADOW_SPV", &shadow);
    append_shader(&mut glue_text, "WEATHER_SKY_SPV", &sky);
    let skin = compile("shaders/skin_cache.comp", &out.join("skin_cache.comp.spv"));
    append_shader(&mut glue_text, "SKIN_CACHE_SPV", &skin);
    let _scene_cull = compile("shaders/scene_cull.comp", &out.join("scene_cull.comp.spv"));
    let _scene_hiz = compile("shaders/scene_hiz.comp", &out.join("scene_hiz.comp.spv"));
    println!("cargo:rerun-if-changed=shaders/nanite_common.glsl");
    println!("cargo:rerun-if-changed=shaders/nanite_skin_dqs.glsl");
    for file in [
        "cluster_cull.comp",
        "vis_hw.vert",
        "nanite_depth_resolve.vert",
    ] {
        println!("cargo:rerun-if-changed=shaders/{file}");
        let _ = compile(&format!("shaders/{file}"), &out.join(format!("{file}.spv")));
    }
    for file in [
        "vis_hw.frag",
        "nanite_depth_resolve.frag",
    ] {
        println!("cargo:rerun-if-changed=shaders/{file}");
        let _ = compile_args(
            &format!("shaders/{file}"),
            &out.join(format!("{file}.spv")),
            &["--target-env=vulkan1.2"],
        );
    }
    for file in [
        "vis_classify.comp",
        "nanite_shade_args.comp",
        "nanite_post_args.comp",
        "vis_shade.comp",
        "blade_templates.comp",
        "cluster_sw_raster.comp",
        "cluster_voxel_raster.comp",
        "cluster_task.task",
        "cluster_mesh.mesh",
        "nanite_vis_to_hiz.comp",
    ] {
        println!("cargo:rerun-if-changed=shaders/{file}");
        let _ = compile_args(
            &format!("shaders/{file}"),
            &out.join(format!("{file}.spv")),
            &["--target-env=vulkan1.3"],
        );
    }
    let _ = compile_args(
        "shaders/cluster_sw_raster.comp",
        &out.join("cluster_plant_depth.comp.spv"),
        &["--target-env=vulkan1.3", "-DGENOS_PLANT_DEPTH=1", "-O"],
    );
    std::fs::write(&glue, glue_text).unwrap();
}

fn append_restir(glue_text: &mut String, out: &std::path::Path) {
    println!("cargo:rerun-if-changed=shaders/restir_reach.glsl");
    let direct = compile_glslc_define(
        "shaders/lighting_direct.comp",
        &out.join("lighting_direct_restir.comp.spv"),
        "GENOS_RESTIR_DI",
    );
    append_shader(glue_text, "LIGHTING_DIRECT_RESTIR_SPV", &direct);
}

fn append_particles(glue_text: &mut String, out: &std::path::Path) {
    for (name, key) in [
        ("effects.comp", "EFFECTS_SPV"),
        ("particles_volume.comp", "PARTICLES_VOLUME_SPV"),
        ("particle_transport.comp", "PARTICLE_TRANSPORT_SPV"),
        ("particles_cache.comp", "PARTICLES_CACHE_SPV"),
    ] {
        let bytes = compile(&format!("shaders/{name}"), &out.join(format!("{name}.spv")));
        append_shader(glue_text, key, &bytes);
        println!("cargo:rerun-if-changed=shaders/{name}");
    }
    for piece in [
        "particles.comp",
        "particles_touch_read.comp",
        "particles.vert",
        "particles.frag",
        "particles_hdr.comp",
        "particles_emit.comp",
        "particles_light.glsl",
        "particle_field.glsl",
    ] {
        println!("cargo:rerun-if-changed=shaders/{piece}");
    }
    let comp = compile("shaders/particles.comp", &out.join("particles.comp.spv"));
    let emit = compile("shaders/particles_emit.comp", &out.join("particles_emit.comp.spv"));
    let touch_read = compile(
        "shaders/particles_touch_read.comp",
        &out.join("particles_touch_read.comp.spv"),
    );
    let vert = compile("shaders/particles.vert", &out.join("particles.vert.spv"));
    let frag = compile("shaders/particles.frag", &out.join("particles.frag.spv"));
    let hdr = compile("shaders/particles_hdr.comp", &out.join("particles_hdr.comp.spv"));
    append_shader(glue_text, "PARTICLES_COMP_SPV", &comp);
    append_shader(glue_text, "PARTICLES_EMIT_SPV", &emit);
    append_shader(glue_text, "PARTICLES_TOUCH_READ_SPV", &touch_read);
    append_shader(glue_text, "PARTICLES_VERT_SPV", &vert);
    append_shader(glue_text, "PARTICLES_FRAG_SPV", &frag);
    append_shader(glue_text, "PARTICLES_HDR_SPV", &hdr);
    let heat = compile("shaders/heat.comp", &out.join("heat.comp.spv"));
    append_shader(glue_text, "HEAT_SPV", &heat);
    println!("cargo:rerun-if-changed=shaders/heat.comp");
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

const ATMOSPHERE_SHADERS: [&str; 17] = [
    "media.glsl",
    "media_check.comp",
    "froxel_common.glsl",
    "froxel_inject.comp",
    "froxel_integrate.comp",
    "froxel_compose.glsl",
    "clouds.glsl",
    "night_sky.glsl",
    "atmosphere.glsl",
    "atmosphere_compose.glsl",
    "weather_grid.glsl",
    "weather_shadow.comp",
    "weather_sky.comp",
    "weather_air.comp",
    "weather_shelter.comp",
    "weather_surface.glsl",
    "beach.glsl",
];

const CONE_INCLUDES: [&str; 19] = [
    "cone_beams.glsl",
    "cone_beam_hits.glsl",
    "cone_beam_bounce.glsl",
    "cone_common.glsl",
    "cone_directions.glsl",
    "cone_field_sun.glsl",
    "cone_screen.glsl",
    "cone_surface.glsl",
    "cone_shadow_range.glsl",
    "cone_environment.glsl",
    "cone_visibility.glsl",
    "cone_weights.glsl",
    "cone_lamp_on.glsl",
    "cone_gather.glsl",
    "cone_gather_layout.glsl",
    "cone_lamp_word.glsl",
    "cone_landscape_lamps.glsl",
    "cone_landscape.glsl",
    "cone_specular.glsl",
];

fn rerun_shader_pieces() {
    for piece in [
        "skin_dqs.glsl",
        "strands.glsl",
        "grass_tuft.glsl",
        "grass_cover.glsl",
        "grass_mask.glsl",
        "turf.glsl",
        "grass_palette.glsl",
        "terrain_morph.glsl",
        "curvature.glsl",
        "detail_height.glsl",
        "lighting_common.glsl",
        "lighting_screen_probe.glsl",
        "lighting_pack.glsl",
        "lighting_cache.glsl",
        "lighting_cascade.glsl",
        "lighting_cache_slots.glsl",
        "lighting_lamp_pick.glsl",
        "lighting_sun_compose.comp",
    ]
    .into_iter()
    .chain(CONE_INCLUDES)
    .chain(ATMOSPHERE_SHADERS)
    .chain([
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
        "glass.frag",
        "depth_mask.frag",
        "material_atlas.glsl",
        "material_moments.glsl",
        "nanite_atlas.glsl",
        "gbuffer_layout.glsl",
        "wire.vert",
        "wire.frag",
        "scene_rays.glsl",
        "restir_reach.glsl",
        "mesh_field.glsl",
        "landscape_query.glsl",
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
        "hdr_intensifier.glsl",
        "hdr_meter.comp",
        "hdr_display.glsl",
        "hdr_agx.comp",
        "scope_lens.glsl",
        "scope_portal.glsl",
        "transmit.comp",
        "fxaa.comp",
        "taa.comp",
        "native_aa.comp",
        "skin_cache.comp",
        "plant_occlusion.glsl",
        "skin_occlusion.glsl",
        "plant_skyline.glsl",
        "scene_cull.comp",
        "scene_hiz.comp",
    ]) {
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
    append_shader(glue_text, "LIGHTING_COMPOSE_MAINT_SPV", &maint);
    // The neighbour walk lives here, after maintenance and before compose.
    let drain = compile(
        "shaders/lighting_sh_drain.comp",
        &out.join("lighting_sh_drain.comp.spv"),
    );
    append_shader(glue_text, "LIGHTING_SH_DRAIN_SPV", &drain);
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
    append_shader(glue_text, "LIGHTING_CASCADE_PUB_SPV", &cascade_pub);
    let cascade_l0_trace = compile(
        "shaders/lighting_cascade_l0_trace.comp",
        &out.join("lighting_cascade_l0_trace.comp.spv"),
    );
    append_shader(glue_text, "LIGHTING_CASCADE_L0_TRACE_SPV", &cascade_l0_trace);
    let cascade_l0_shade = compile(
        "shaders/lighting_cascade_l0_shade.comp",
        &out.join("lighting_cascade_l0_shade.comp.spv"),
    );
    append_shader(glue_text, "LIGHTING_CASCADE_L0_SHADE_SPV", &cascade_l0_shade);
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
        append_shader(glue_text, sym, &spv);
    }
    append_shader(glue_text, "LIGHTING_COMPOSE_HDR_SPV", &compose_hdr);
    append_shader(glue_text, "SUN_COMPOSE_HDR_SPV", &sun_hdr);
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
