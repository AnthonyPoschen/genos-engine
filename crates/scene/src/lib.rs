//! Scene, capsule camera, and script host.
//!
//! Lights and objects live here. The renderer decides which light reaches which surface.
//! Positions and directions use `genos-math`.

mod animation;
pub use genos_math::curvature;
pub mod ik;
pub mod suspended;
pub mod limits;
pub mod attach;
pub mod animator;
pub mod fade;
mod edit;
mod camera;
mod codimation;
mod debug_settings;
mod event_loop;
mod fog;
mod fps_counter;
mod geometry;
mod hdr;
mod heat;
mod hierarchy;
mod lighting;
mod live_script;
mod menu;
mod model;
mod objects;
mod particles;
pub mod pick;
mod pose;
mod reflections;
mod scope;
pub mod saved;
mod scene_store;
mod script;
mod settings;
mod mesh_snapshot;
mod sun;
mod night;
pub use night::NightSky;
mod transform;
mod types;
pub mod weather;

pub use animation::{
    pose_time, tick, AnimCharacter, AnimCue, AnimFrame, AnimGraph, AnimQuality, AnimState,
    AnimationSettings, FiredCue, PoseSource, Predicate, SharedPoses, TickReport, JOINT_BYTES, SIM_HZ,
    SKIN_BUDGET_BYTES, VERTEX_BYTES,
};
pub use camera::{
    listener_state, look_direction, transform_point, update, view_proj, view_proj_with_near, viewport_uv, Actions,
    Camera, CAMERA_FAR, CAMERA_HEIGHT, CAMERA_NEAR, DEFAULT_VIEW_TAN, PITCH_LIMIT,
};
pub use codimation::{Codimation, Easing};
pub use debug_settings::DebugSettings;
pub use event_loop::EventLoopSettings;
pub use fog::{
    apply_fog_arg, check_fog_arg, fog_flag_needs_value, parse_fog_count, parse_fog_grid,
    parse_fog_number, parse_fog_switch, FogCli, FogEnv, FogInspect, FogSettings, FogShape,
    FogVolume,
};
pub use fps_counter::{parse_enabled, parse_rate, FpsCli, FpsCounterSettings};
pub use geometry::{GeometryPreset, GeometrySettings, RasterPath};
pub use scope::{ScopeQuality, ScopeSettings};
pub use genos_ecs::SceneHandle;
pub use genos_math::{Mat3, Mat4, Quat, Vec2, Vec3, Vec4};
pub use genos_physics::water;
pub use hdr::{
    hdr_flag_needs_value, DisplayTransform, ExposureMode, HdrCli, HdrEnv, HdrSettings, OutputMode,
    HDR_ENV_MIRRORS, HDR_LOOK_KEYS,
};
pub use heat::HeatSettings;
pub use hierarchy::{set_parent, world_point, world_yaw, HierarchyError, Parent};
pub use lighting::{
    check_lighting_arg, lighting_arg_time_of_day,
    lighting_env, lighting_env_flag, lighting_env_os, lighting_flag_needs_value,
    parse_lighting_toggles, AmbientMode, AmbientSettings, BounceSettings, DenoiserSettings,
    ConeCascadeSettings, ConeView, DirectSettings, GiSettings, GpuBuckets, LampPickMode, LampPickSettings,
    LightingExperimentSettings, LightingPreset, LightingSettings, ProbeSettings, ShadowFilter,
    ShadowSettings, SurfaceCacheBlend, SurfaceCacheSettings, WorldCacheSettings,
    MOVING_NEAR_DEFAULT, MOVING_RAYS_DEFAULT, MOVING_RAYS_MIN,
    LAMP_PICK_CANDIDATES_HIGH, LAMP_PICK_CANDIDATES_LOW, LAMP_PICK_CANDIDATES_MEDIUM,
    LAMP_PICK_SPATIAL_RADIUS, LIGHTING_BOUNCES_UNLIMITED, LIGHTING_DEFAULT_SC_FLAGS,
    LIGHTING_TOGGLE_BOUNCE_ONLY, LIGHTING_TOGGLE_CELLS_ONLY, LIGHTING_TOGGLE_DIRECT_ONLY,
    LIGHTING_TOGGLE_FREEZE_CACHE, LIGHTING_TOGGLE_FREEZE_PROBES, RESTIR_CANDIDATES,
    RESTIR_RESOLUTION_SCALE, RESTIR_SPATIAL_CHECKERBOARD, RESTIR_SPATIAL_NEIGHBORS,
    RESTIR_SPATIAL_RADIUS, RESTIR_SPLIT_PASSES,
};
pub use menu::{parse_focus_policy, parse_menu_visible, FocusPolicy, MenuCli, MenuSettings};
pub use model::{Model, DOCUMENT_SOURCE, ModelClip, ModelJoint, ModelMaterial, ModelSlot};
pub use transform::{world_matrices, yaw_about_y, LocalTransform};
pub use particles::{
    apply_particle_arg, particle_flag_needs_value, ParticleCli, ParticleEnv, ParticleLight,
    ParticlePreset, ParticleQuality, ParticleSettings, DEFAULT_SEED, HIGH_MAX_PARTICLES, LOW_MAX_PARTICLES,
    MAX_PARTICLE_SLOTS, MEDIUM_MAX_PARTICLES, SPAWN_COUNT,
};
pub use pose::{
    apply_layers, blend_additive, blend_override, pose_probe_text, sample_pose, write_palette,
    write_rest, JointIndex, LayerMode, LayerSample, JointTransform, PoseBuffers, Skeleton,
    SkeletonError, SkeletonJoint, SkinMatrix,
};
pub use reflections::{
    check_reflection_arg, reflection_flag_needs_value, Caustics, ReflectionCli, ReflectionEnv,
    ReflectionSettings, ReflectionTracer,
};
pub use edit::{is_sun, sun_angles, sun_direction, EditError};
pub use mesh_snapshot::{
    discover_sibling_maps, MeshSnapshot, PreviewMaterial, ViewChannel, SiblingMaps, SnapshotBone, SnapshotCheck,
    SnapshotCheckpoint, SnapshotClip, SnapshotCorrective, SnapshotLimitLine, ANIMATOR_CLIP, SnapshotMaps, SnapshotPose, SnapshotSlot, SnapshotTexture,
};
pub use sun::{solar_angles, SunClock};
pub use live_script::eval;
pub use script::{load_path, load_str};
pub use settings::EngineSettings;
pub use types::{
    bounce_radiance, color_mix_of, diffuse_brdf, reflectance_of, Ceiling, Floor, Light, Scene,
    Shape, Sky, Solid, Spotlight, Wall, DEFAULT_BRDF, DEFAULT_REFLECTANCE, MAX_LAMPS, MAX_OCCLUDERS,
    PAINT_ALBEDO,
};
