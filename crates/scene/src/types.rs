#![expect(
    clippy::must_use_candidate,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]

use std::sync::RwLock;

use genos_ecs::SceneHandle;
use genos_math::{Mat4, Vec3};

use crate::{
    DebugSettings, EventLoopSettings, FogSettings, FpsCounterSettings, GeometrySettings,
    LightingSettings, MenuSettings, ReflectionSettings,
};

/// World matrices in draw-list order, reused across a frame.
///
/// Slot 0 is the floor, then the walls, the solids, and the lights. Readers
/// index a slot. The vecs keep their capacity, so a later frame does not allocate.
/// `yaw` is the yaw about +Y of that matrix, for the analytic picture.
#[derive(Clone)]
pub(crate) struct PoseScratch {
    pub(crate) clock: u32,
    pub(crate) floor_x: u32,
    pub(crate) floor_y: u32,
    pub(crate) floor_z: u32,
    pub(crate) origin: Vec<Vec3>,
    pub(crate) yaw: Vec<f32>,
    pub(crate) world: Vec<Mat4>,
}

impl PoseScratch {
    pub(crate) fn new() -> Self {
        Self {
            clock: 0,
            floor_x: 0,
            floor_y: 0,
            floor_z: 0,
            origin: Vec::new(),
            yaw: Vec::new(),
            world: Vec::new(),
        }
    }
}

/// Shared so a scene can be read from the frame thread. A clone copies the
/// scratch instead of sharing the lock.
pub(crate) struct PoseCache(RwLock<PoseScratch>);

impl PoseCache {
    pub(crate) fn new() -> Self {
        Self(RwLock::new(PoseScratch::new()))
    }

    pub(crate) fn read(&self) -> std::sync::RwLockReadGuard<'_, PoseScratch> {
        self.0
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn write(&self) -> std::sync::RwLockWriteGuard<'_, PoseScratch> {
        self.0
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Clone for PoseCache {
    fn clone(&self) -> Self {
        Self(RwLock::new(self.read().clone()))
    }
}

/// Share of the incoming light a white painted surface sends back out.
pub const PAINT_ALBEDO: f32 = 0.8;
/// Reflectance used when a material does not set one: white paint.
///
/// A reflectance is a plain albedo from 0 to 1, the share of the arriving light a
/// surface sends back out (1 sends all of it). The engine divides by π itself where it
/// turns that into outgoing radiance; see [`diffuse_brdf`].
pub const DEFAULT_REFLECTANCE: f32 = PAINT_ALBEDO;
/// Lambertian BRDF of a surface with the default reflectance, `PAINT_ALBEDO / π`.
pub const DEFAULT_BRDF: f32 = PAINT_ALBEDO * std::f32::consts::FRAC_1_PI;
/// Lamps and suns the renderer lights a frame with. A pixel or a probe ray only
/// visits the lamps that can reach it (see the renderer's lamp range), so the cost
/// follows the lamps nearby, not this total.
pub const MAX_LAMPS: usize = 4096;
/// Walls and solids the renderer traces light against. Rays walk a grid over them,
/// so a ray tests the shapes along its path, not every shape.
pub const MAX_OCCLUDERS: usize = 8192;

/// Resolve a material reflectance (albedo, 0 to 1). A negative value selects the game
/// default.
pub fn reflectance_of(value: f32) -> f32 {
    if value < 0.0 {
        DEFAULT_REFLECTANCE
    } else {
        value.clamp(0.0, 1.0)
    }
}

/// Lambertian BRDF of a material reflectance: its albedo over π. Radiance leaving a
/// diffuse surface is this times the irradiance arriving at it.
pub fn diffuse_brdf(value: f32) -> f32 {
    reflectance_of(value) * std::f32::consts::FRAC_1_PI
}

/// Resolve how strongly the surface color tints a bounce. A negative value means full color.
pub fn color_mix_of(value: f32) -> f32 {
    if value < 0.0 {
        1.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

/// Light leaving a diffuse hit.
///
/// The lamp and the previous bounce are one irradiance. The surface color tints both.
/// `color_mix` is 1 for that full tint, and 0 to keep the arriving color.
/// `reflectance` is an albedo from 0 to 1; a negative one uses [`DEFAULT_REFLECTANCE`].
pub fn bounce_radiance(
    albedo: [f32; 3],
    reflectance: f32,
    color_mix: f32,
    direct: f32,
    incoming: [f32; 3],
) -> [f32; 3] {
    let mix = color_mix_of(color_mix);
    let tint = [
        1.0 + (albedo[0] - 1.0) * mix,
        1.0 + (albedo[1] - 1.0) * mix,
        1.0 + (albedo[2] - 1.0) * mix,
    ];
    let reflect = diffuse_brdf(reflectance);
    [
        tint[0] * reflect * (direct + incoming[0]),
        tint[1] * reflect * (direct + incoming[1]),
        tint[2] * reflect * (direct + incoming[2]),
    ]
}

/// A square footprint or a circle footprint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Square,
    Circle,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Wall {
    pub position: Vec3,
    pub half_x: f32,
    pub half_z: f32,
    pub height: f32,
    /// Height of the underside above the floor. 0 stands on the floor; above it the
    /// box is a lintel over a door or window, a sill, a beam or a roof slab.
    pub base: f32,
    pub color: [f32; 3],
    /// Nepers per meter along the straight path. Zero leaves the level unchanged.
    pub absorption: f32,
    /// Albedo, 0 to 1: the share of arriving light that leaves the surface (the engine
    /// divides by π for radiance). Below zero uses the game default, white paint 0.8.
    pub reflectance: f32,
    /// How much of `color` tints the bounce. Below zero uses the full surface color.
    pub color_mix: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Solid {
    pub shape: Shape,
    pub position: Vec3,
    pub size: f32,
    pub height: f32,
    pub color: [f32; 3],
    /// Nepers per meter along the straight path. Zero leaves the level unchanged.
    pub absorption: f32,
    /// Albedo, 0 to 1: the share of arriving light that leaves the surface (the engine
    /// divides by π for radiance). Below zero uses the game default, white paint 0.8.
    pub reflectance: f32,
    /// How much of `color` tints the bounce. Below zero uses the full surface color.
    pub color_mix: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    pub position: Vec3,
    pub color: [f32; 3],
    /// Direction the rays travel. Zero keeps a point lamp at `position`.
    pub direction: Vec3,
}

/// World-space emission cone of a runtime point lamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spotlight {
    pub axis: Vec3,
    pub outer_cos: f32,
    pub soft_spill: bool,
    pub range_m: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Floor {
    pub position: Vec3,
    pub half_x: f32,
    pub half_z: f32,
    pub color: [f32; 3],
}

/// A flat roof over the whole floor footprint, facing down. It closes a room so no
/// light escapes upward.
#[derive(Clone, Debug, PartialEq)]
pub struct Ceiling {
    /// Height of the underside above the floor, in meters.
    pub height: f32,
    pub color: [f32; 3],
}

/// Light from the sky around the scene: a ray that leaves the scene without meeting
/// anything brings `color` back, in the units a surface sends out (radiance). A
/// floor open under it takes pi × `color` as irradiance; a sun at `Light::color` c
/// gives a face turned to it c × 72 / 49 (the sun is one unit lamp 7 m away).
///
/// The sky has one radiance in every direction. In open space this includes
/// the lower hemisphere. With a streamed terrain horizon the cone renderer
/// uses the ground colour to estimate reflected sky light from below.
/// There is no sun disc, horizon glow or blue-to-white gradient.
#[derive(Clone, Debug, PartialEq)]
pub struct Sky {
    pub color: [f32; 3],
}

#[derive(Clone)]
pub struct Scene {
    pub floor: Floor,
    /// Rows for the floor, walls, solids, and lights. The draw order is the
    /// handle lists below, not these columns: a removal swaps a column row and
    /// the list keeps the surviving handles in place.
    pub(crate) objects: crate::scene_store::Objects,
    pub(crate) floor_handle: SceneHandle,
    pub(crate) wall_order: Vec<SceneHandle>,
    pub(crate) solid_order: Vec<SceneHandle>,
    pub(crate) light_order: Vec<SceneHandle>,
    pub(crate) spotlights: std::collections::BTreeMap<SceneHandle, Spotlight>,
    /// glTF instances and mesh-workbench objects. Not a draw list.
    pub(crate) model_order: Vec<SceneHandle>,
    /// Parent writes a walk rejected because they would cycle.
    pub cycle_rejects: u32,
    /// Full-scene clones taken to detect an edit. A one-field edit leaves this at 0.
    pub full_compares: u32,
    /// Times a live script ran. Physics replay does not increment it.
    pub rhai_calls: u32,
    /// Scheduler knobs. The client default is [`genos_jobs::JobSettings::low`].
    /// A headless server sets [`genos_jobs::JobSettings::server`].
    pub jobs: genos_jobs::JobSettings,
    /// Networking knobs (`docs/systems/networking.md`). `get_net_settings`,
    /// `set_net_settings`, and the debug menu's Net rows read and write it.
    pub net: genos_net::NetSettings,
    /// World pose of each draw-list row. Filled when the store clock or the
    /// floor position changes, then read by index.
    pub(crate) poses: PoseCache,
    /// None leaves the scene open to the sky.
    pub ceiling: Option<Ceiling>,
    /// None: a ray that leaves the scene brings nothing back, and the background is black.
    pub sky: Option<Sky>,
    /// Supplied by a running clock, independent of authored sky colour.
    pub night_sky: Option<crate::NightSky>,
    /// Lighting features, quality knobs, and the active preset. A scene file sets
    /// this; the renderer applies it each frame. The default is preset `high`.
    pub lighting: LightingSettings,
    /// Where the sun stands for a latitude, a day and the time of day.
    /// The scene file can override these values. See [`crate::SunClock`].
    pub sun_clock: crate::SunClock,
    /// Debug output directory. Relative to the working directory unless the
    /// path is absolute. `--out` and `GENOS_UNFILLED_DIR` overlay it.
    pub debug: DebugSettings,
    /// Frame-rate overlay. Off until something turns it on. The readout
    /// averages one window of `1 / rate_hz` seconds. The default rate is 4 Hz.
    pub fps_counter: FpsCounterSettings,
    /// Weapon optic lens effects (`docs/systems/scopes.md`).
    pub scope: crate::ScopeSettings,
    /// Animation knobs (`AnimationSettings`): the skin budget, DQS, IK and
    /// the joint-limit clamp. `get_animation_settings` and
    /// `set_animation_settings` read and write it; the editor's animator reads it each frame.
    pub animation: crate::animation::AnimationSettings,
    /// Debug menu. Shown until `--menu hidden`, the hide control, or MCP
    /// sets `visible` to hidden. `tab` is the open page. `collapsed` lists
    /// the folded section keys.
    pub menu: MenuSettings,
    /// Longest gap between window pumps, in milliseconds. The frame writes it.
    /// A value of `0` clears the mark. See `docs/systems/window.md`.
    pub event_loop: EventLoopSettings,
    /// Planar mirrors, portals, and water. The default is the High cap.
    pub reflections: ReflectionSettings,
    /// Authored regions shared by physics, rendering and inspection.
    pub water: crate::water::Water,
    /// Elapsed scene time for water. Ticks do not count as document edits.
    pub water_seconds: f32,
    /// Exposure, bloom, display, and swapchain. `legacy_bytes` keeps the
    /// pre-HDR picture. A lighting preset does not write this struct.
    pub hdr: crate::HdrSettings,
    /// Height fog, local volumes, and the froxel switches. Off and density
    /// zero dispatch nothing, so an existing picture is unchanged.
    pub fog: FogSettings,
    /// GPU particle budget and the stage-1 emitter. Off until `enabled` and
    /// `count` are set, so an existing picture is unchanged.
    pub particles: crate::ParticleSettings,
    /// Heat-haze warp of `scene_lin`. Empty source lists skip the pass.
    pub heat: crate::HeatSettings,
    /// Virtualized geometry LOD, Hi-Z, streaming, and rasterizer knobs.
    pub geometry: GeometrySettings,
}

impl Scene {
    pub fn solid_by_color(&self, color: [f32; 3]) -> Option<&Solid> {
        for index in 0..self.solid_order.len() {
            let Some(solid) = self.solid_at(index) else {
                continue;
            };
            let close = (solid.color[0] - color[0]).abs() < 0.01
                && (solid.color[1] - color[1]).abs() < 0.01
                && (solid.color[2] - color[2]).abs() < 0.01;
            if close {
                return Some(solid);
            }
        }
        None
    }

    /// True when two wall rectangles on the ground plane overlap or touch.
    pub fn walls_share_a_corner(&self) -> bool {
        let count = self.wall_order.len();
        for left in 0..count {
            let Some(a) = self.wall_at(left) else {
                continue;
            };
            for right in (left + 1)..count {
                let Some(b) = self.wall_at(right) else {
                    continue;
                };
                let overlap_x = (a.position.x - b.position.x).abs() <= a.half_x + b.half_x + 0.05;
                let overlap_z = (a.position.z - b.position.z).abs() <= a.half_z + b.half_z + 0.05;
                if overlap_x && overlap_z {
                    return true;
                }
            }
        }
        false
    }
}

impl Solid {
    pub fn contains_xz(&self, x: f32, z: f32) -> bool {
        let dx = x - self.position.x;
        let dz = z - self.position.z;
        let half = self.size * 0.5;
        match self.shape {
            Shape::Square => dx.abs() <= half && dz.abs() <= half,
            Shape::Circle => dx * dx + dz * dz <= half * half,
        }
    }
}
