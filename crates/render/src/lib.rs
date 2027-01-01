mod aa;
mod atlas_pixels;
pub use atlas_pixels::{AtlasPixels, TextureStream};
mod budget;
mod cache_probe;
mod cascade;
pub mod cone_field;
mod cooked_load;
mod finish;
pub mod foliage;
mod fog;
mod fog_budget;
mod fog_pass;
mod gate;
mod heat;
mod gltf_draw;
mod gltf_surface;
mod gpu;
pub mod gpu_scene;
mod hdr_output;
#[cfg(test)]
mod lamp_pick;
pub mod lighting_sh;
mod material_stream;
mod mesh;
mod mesh_field;
pub mod nanite_raster;
mod nanite_pool;
pub mod nanite_scene;
pub mod nanite_skin;
mod nanite_stream;
pub mod nanite_vis;
mod nanite_worker;
mod nanite_world;
mod landscape;
pub use landscape::ShadowStream;
mod occ_grid;
mod correctives;
pub use correctives::CorrectiveTable;
mod pack;
mod effect_draw;
pub mod effects;
mod particle_sim;
mod particles;
mod pool;
mod mesh_mirror;
mod reflections;
mod reflections_grade;
mod restir_live;
pub mod reversed_z;
mod scene_mesh;
pub mod monitor;
pub mod scope;
mod shown_age;
mod terrain;
mod trace;
mod unfilled;
mod water_frame;
mod water_mesh;
mod water_worker;
mod wire;
mod world;

pub use aa::Antialias;
pub use gltf_draw::{pack_visible_normal, PreparedSurfaces, SurfaceBatch, MAT_BAKED_VISIBILITY};
pub use budget::{FrameMemory, ImageAdmit};
pub use cache_probe::{offer_origin, CacheQuery, StoredCell};
pub use cascade::{CascadeTimes, Level0Voxel};
pub use cone_field::{ConeCascadeStats, ConePick, ConePickCone, ConePickLevel, ConePickProbe, ConePickState, ConeProbe};
pub use cooked_load::{CookedReport, RenderSettings};
pub use fog::{
    apply_fog, compose_camera_medium, compose_pixel_medium, default_frame_sun, dispatched_grid,
    frame_fog_view, grid_size, inject, integrate_samples, integrate_unshadowed, leak_broken,
    leak_fixture, local_volume_leak, point_at, puff_volume, ray_dir, sample_depth_aware,
    slice_edge, sphere_leak_broken, still_flicker, still_flicker_broken, still_flicker_fixture,
    uniform_delta_transmittance, world_cache_inscatter, DepthTap, DirectSun, FogColumn, FogView,
    FroxelGrid, GridSize, PixelRay, SliceSample, Z_FAR, Z_NEAR,
};
pub use fog_budget::{
    allocation_bytes, allocation_mb, allocation_mb_doubled, fit_pass, fog_probe,
    millisecond_ceiling, sample_cap, unfitted_milliseconds, FogProbe, PassCost,
};
pub use fog_pass::{
    box_dispatch, box_volume, column_luma, column_peak, composed_frame_camera,
    composed_frame_scene, flicker_dispatch, integrate_traced, media_dispatch, media_images,
    near_dispatch, near_images, picture_from, picture_mean_abs, picture_unchanged, shaft_dispatch,
    shaft_image, smear_broken, smear_dispatch, smear_fixture, smear_tracking, sphere_dispatch,
    sphere_volume, yaw_pop_broken, yaw_pop_fixture, yaw_pop_rel, FogDispatch, FogGpu, FogImage,
    FogPointLamp, FOG_F2_REFERENCE, FOG_FLIP_G, FOG_IGNORE_SPHERE, FOG_LINEAR_SLICE,
    FOG_SKIP_EXTINCTION, FOG_SKIP_SHADOW, YAW_FRAMES,
};
pub use finish::FinishTexel;
pub use terrain::{TerrainPatch, TerrainSample, TerrainVertex};
pub use gate::{
    PARTICLE_BOUNCE, PARTICLE_SORT, PARTICLE_TRANSPORT,
    FOG_DEPTH, WEATHER_GRID, WEATHER_SHADOWS, WEATHER_SURFACE,
    GRASS_CANOPY, GRASS_CLUMPS, GRASS_COVER, GRASS_LOD, STRAND_BEND,
    DETAIL_HEIGHT,
    guard as gate_guard, ATLAS_FINEST_DRAW, ATLAS_LINEAR_STRETCH, ATLAS_MINIFY, BOUNCE_IN_COMPOSE, CACHE_FILL, CONE_CLIP_STABLE, CONE_CONTACT_SHADOW, CONE_CORNER_BOUNCE, CONE_DRAG_SHADOW, CONE_FACE_SIGHT, CONE_FIELD_SEAT, CONE_FIRST_FRAME, CONE_FOLD_SHADOW, CONE_GRAZING_LAMP, CONE_LAMP_CORNER, CONE_LAMP_EDGE, CONE_LAMP_FOLLOW, CONE_LAMP_OUTLINE, CONE_MOVING_OCCLUDERS, CONE_SPECULAR, CONE_TABLE_CAP, CONE_WALL_VISIBILITY, CONE_WORLD_FADE, CONE_WORLD_LAMP_DETAIL, DIRECT_IN_COMPOSE, GLTF_OCCLUSION, LAMP_DISC, LANDSCAPE_FACES, LANDSCAPE_SUN, LANDSCAPE_VISIBILITY,
    MOVING_LAMP_WALL, NANITE_VIS_GBUFFER, NORMAL_DISTANCE, NORMAL_ORIENTATION, PROJECTORS, RETICLE_AT_INFINITY, RUNTIME_FINISH, SCOPE_EXIT_PUPIL, SCOPE_LENS_ACCUMULATES, SCOPE_ONE_VIEW, SCOPE_SCREEN_LENS, SHAPE_GROWTH, TERRAIN_DEPTH, TERRAIN_MORPH, TERRAIN_BOUNCE, TERRAIN_OVERHANG, TERRAIN_SKY, CREST_FOAM, OCEAN_WAVES, WATER_CLOCK, WATER_APPEARANCE, WATER_REFLECTIONS, WATER_CAUSTICS, WATERLINE, PREPARED_WATER, WATER_WORKER, WATER_LIGHT, WATER_WAKE,
};
pub use heat::{coverage, pack, ray_heat, HeatSource, HeatStats, MAX_SOURCES, SOURCE_FLOATS};
pub use genos_bake as bake;
pub use genos_scene::{EngineSettings, LightingPreset, LightingSettings};
pub use gltf_surface::GltfSurface;
pub use gpu::{
    check_gi_metrics_arg, check_gpu_times_arg, check_lighting_sun_arg, gi_metrics_flag_needs_value,
    gpu_times_flag_needs_value, lighting_change_head, lighting_sun_flag_needs_value, CacheRound,
    DebugView, DirectSample, DrawProfile, GiSample, GpuKind, LampPickCounts, LampReport,
    LampShadeGate, LightingAtrousStats,
    LightingChangeHead, LightingSunStats, MaterialStats, NaniteClusterVertex,
    NaniteFullFrameInput, NaniteFullFrameReport, NaniteGpuFrameInput, NaniteGpuFrameReport,
    OverlayAtlas, Renderer, ScenePreparation, ScreenLine,
    ScreenQuad, ScreenRect,
    SettleStats, StreamPartProbe, StreamProbe, StreamTextureProbe, UnfilledControl, UnfilledStats,
    SkinDrawStats, ViewMode, VkTraffic,
};
pub use hdr_output::{
    aces2_rec709, agx_display_linear, agx_rec709, bloom_commute_error, bloom_downsample,
    bloom_downsample_weight_sum, bloom_pyramid, bloom_upsample, bloom_upsample_weight_sum,
    camera_ev100, display_transform, ev100_from_luminance, exposure_adapt_outside,
    exposure_from_camera, exposure_from_ev100, exposure_overshoot, exposure_still_change,
    exposure_with_compensation, grade_peak, grade_relative, grade_weight, graphics_white_linear,
    hdr10_pq, histogram_ev100, histogram_ev100_bins, histogram_ev100_from_counts, auto_ev100, histogram_percentile_log2,
    karis_downsample_rgb, karis_firefly_response, karis_weight, legacy_display,
    legacy_display_channel, near_grade, nits_from_display, pack_f32, pick_hdr_output, pq_st2084,
    present_host, rec2020_from_rec709, rec709_y, resolve_swapchain, scene_luma, scene_peak_error,
    scene_read_from_rgba, scene_referred, scrgb_code, scrgb_from_display, step_exposure,
    bytes_to_mib, mib_centi, mib_cents, mib_ceiling_bytes, align_device_bytes, device_size_matches,
    post_chain, post_device_bytes, post_encode_resident, post_locks_sdr, bloom_divisor,
    bloom_first_mode, bloom_modes,
    bloom_level_count, bloom_passes, PostBuffer, PostChain, PostDevice,
    agx_lut_linear, agx_lut_texel, AGX_LOG_MAX, AGX_LOG_MIN, AGX_LUT_N,
    still_pop_share, surface_choice, swapchain_format_code, swapchain_nits, swapchain_pair,
    DisplayMode, DeckPanel, HdrSwapchain, Image, ListedFormat, PresentHost, SceneRead, COLOR_SPACE_HDR10,
    COLOR_SPACE_SCRGB, COLOR_SPACE_SRGB, FORMAT_A2B10, FORMAT_A2R10, FORMAT_BGRA8, FORMAT_R16F,
    FORMAT_RGBA8, GRAPHICS_WHITE_NITS, HDR_PEAK_NITS, SCRGB_NITS_PER_CODE,
};
pub use mesh::tone;
pub use mesh_field::{field_words, instance_distance, FieldInstance, FIELD_STEPS};
pub use nanite_scene::{build_runtime_clusters, GpuVoxelBrick, NaniteScenePack, NaniteStreamBridge};
pub use occ_grid::{analytic_hit, walk_grid, GridHit};
pub use pack::{build_grid, lamp_range, pack_frame, Pack, PackedDraw, SceneGrid, LAMP_CUTOFF};
pub use particle_sim::{
    buffer_bytes, two_flight_buffer_bytes, CpuParticles, ParticleFault, ParticleStats, StepInput,
    LOW_VRAM_BYTES,
};
pub use particles::{
    card_quad, compose_fog, fire_radiance, fog_along, frame_at, height_fog_along, image_from_map,
    image_from_texture, medium, object_cards, phase_weight, shade_lit, Card, Emitter, FireLight,
    FogHit, FogLamp, Kind, LiveParticle, Puff, Simulation, FIRE_COLOR, PROOF_STEPS, SMOKE_ALBEDO,
    SMOKE_DENSITY, SMOKE_RADIUS, STEP_DT,
};
pub use reflections::{
    frame_ray_count, lighting_reflection_preset, mirror_view_proj, portal_leak, portal_view_proj,
    reflection_frame_active, reflection_grade_from_bytes, scheduled_low_rays, shade_picture,
    shoreline_deep_ratio, shoreline_ratio, water_quad, water_vertices, PictureFault,
    ReflectionGrade, ReflectionPicture, GRADE_BYTES, TILE,
};
pub use reflections_grade::{grade_camera, grade_world, GRADE_HEIGHT, GRADE_WIDTH};
pub use scene_mesh::{SceneMesh, ShapeRef, SurfaceMaterial, CIRCLE_SEGMENTS};
pub use trace::{
    agreement, direct_light, direct_light_in, direct_light_samples, first_outgoing, lamps_in,
    linear_from_display, luminance, radiance, radiance_hits, ray_land, samples_toward, sees,
    solid_contains, solid_contains_at, trace as trace_ray, Hit as TraceHit, Surfaces, SUN_DISC,
};
pub use unfilled::{check_unfilled_arg, unfilled_flag_needs_value};
pub use water_frame::WaterFrame;
pub use water_mesh::WaterMotion;
pub use water_worker::WaterWorkerStats;
pub use world::{
    fixed_bounds, identity_pose, in_view, solid_reach, BoneDualQuat, Bounds, Displacement,
    DrawKind, FixedPart,
    MaterialAtlas, MovingOccluder, NaniteBatch, Object, ParticleFrame, ParticleImage, Projector, Reflector, ReflectorKind, ShadePlane,
    Glass, ShaderSpace, StreamedTexture, Surface, SurfaceMark, World, MAT_ALPHA_METAL, MAT_BASE, MAT_FLAT_NORMAL,
    MAT_DETAIL_HEIGHT, MAT_NORMAL_ROUGH, MAT_PBR, MAT_TERRAIN, MAT_VIEWMODEL,
};

/// `GENOS_SCENE_DELTA=1`: print each frame's resident scene update (S70C).
#[allow(
    clippy::disallowed_methods,
    reason = "TODO(lint-2026-10-14): read the config struct or a CLI flag, not the environment. docs/LINT_RULES.md"
)]
pub(crate) fn scene_delta_trace() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var_os("GENOS_SCENE_DELTA").is_some())
}
