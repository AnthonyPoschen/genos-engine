//! The viewport camera beyond a plain orbit: a smooth glide to a focus, the
//! double click that asks for it, and the left drag in empty space.
//!
//! - A double click on a thing selects it, glides the orbit target onto it and
//!   keeps orbiting around that point. A double click on the sun turns the
//!   camera to face it.
//! - A left press on empty space waits. A release without a move clears the
//!   selection, as before. A drag past [`DRAG_START`] pixels orbits around the
//!   focus point, and with Shift held it pans. No F key is involved.
//! - Orbit and pan keep working while the pointer is locked: the window then
//!   reports relative motion, and the editor uses it instead of the pointer.

use genos_ecs::SceneHandle;
use genos_json::Value;
use genos_scene::{look_direction, Vec3};

use super::live::OrbitCamera;
use super::Editor;

/// Two presses this close, in milliseconds, are a double click.
pub(super) const DOUBLE_MS: u64 = 400;
/// Two presses this close, in pixels, are a double click.
const DOUBLE_PX: f32 = 8.0;
/// A left press on empty space becomes an orbit after this many pixels.
pub(super) const DRAG_START: f32 = 4.0;
/// Frames a glide takes.
const GLIDE_FRAMES: u8 = 14;
/// Radians of orbit per pixel dragged.
pub(super) const ORBIT_PER_PX: f32 = 0.008;
/// Keyboard walk speed, in orbit distances per second: a far view crosses
/// the scene as fast as a near one crosses a table.
const WALK_PER_DISTANCE: f32 = 0.6;
/// The slowest keyboard walk, in metres per second, so a close orbit still moves.
const WALK_MIN: f32 = 1.0;
/// The longest frame a walk step counts, in milliseconds. A stall does not jump.
const WALK_MAX_MS: u64 = 100;

/// A move of the orbit from one pose to another.
#[derive(Clone, Copy, Debug)]
pub(super) struct Glide {
    from: OrbitCamera,
    to: OrbitCamera,
    frame: u8,
}

/// Camera state beside the orbit itself.
#[derive(Clone, Debug, Default)]
pub(crate) struct CameraState {
    pub(super) glide: Option<Glide>,
    /// When and where the last viewport press landed.
    pub(super) press: Option<(u64, [f32; 2])>,
}

impl CameraState {
    /// True when a press now would be the second of a double click.
    pub(super) fn is_double(&self, now_ms: u64, at: [f32; 2]) -> bool {
        self.press.is_some_and(|(then, was)| {
            now_ms.saturating_sub(then) <= DOUBLE_MS
                && (was[0] - at[0]).hypot(was[1] - at[1]) <= DOUBLE_PX
        })
    }

    /// Record a viewport press. True when it is the second of a double click.
    pub(super) fn double_click(&mut self, now_ms: u64, at: [f32; 2]) -> bool {
        let second = self.is_double(now_ms, at);
        self.press = if second { None } else { Some((now_ms, at)) };
        second
    }
}

fn turn_between(from: f32, to: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let mut diff = (to - from).rem_euclid(tau);
    if diff > std::f32::consts::PI {
        diff -= tau;
    }
    diff
}

impl Editor {
    /// Glide the orbit to `to`. An orbit or a pan in progress ends the glide.
    pub(super) fn glide_to(&mut self, to: OrbitCamera) {
        self.live.cam.glide = Some(Glide { from: self.live.camera, to, frame: 0 });
    }

    /// One frame of an open glide.
    pub(super) fn step_glide(&mut self) {
        let Some(mut glide) = self.live.cam.glide else {
            return;
        };
        glide.frame = glide.frame.saturating_add(1);
        let t = f32::from(glide.frame) / f32::from(GLIDE_FRAMES);
        let t = t.min(1.0);
        let ease = t * t * (3.0 - 2.0 * t);
        let (from, to) = (glide.from, glide.to);
        let camera = &mut self.live.camera;
        camera.target = from.target + (to.target - from.target) * ease;
        camera.distance = from.distance + (to.distance - from.distance) * ease;
        camera.yaw = from.yaw + turn_between(from.yaw, to.yaw) * ease;
        camera.pitch = from.pitch + (to.pitch - from.pitch) * ease;
        self.live.cam.glide = (glide.frame < GLIDE_FRAMES).then_some(glide);
    }

    /// Move the orbit target: `walk` is `[right, forward, up]`. Right and
    /// forward are on the ground plane as seen by the camera; up is world +Y.
    /// It runs over `since_ms` of held keys. Yaw, pitch, and distance stay,
    /// so the view slides without turning.
    pub(super) fn walk(&mut self, walk: [f32; 3], since_ms: u64) {
        if walk == [0.0, 0.0, 0.0] {
            return;
        }
        self.stop_glide();
        let camera = &mut self.live.camera;
        let ahead = look_direction(camera.yaw, 0.0);
        let right = Vec3::new(-ahead.z, 0.0, ahead.x);
        let seconds = std::time::Duration::from_millis(since_ms.min(WALK_MAX_MS)).as_secs_f32();
        let step = (camera.distance * WALK_PER_DISTANCE).max(WALK_MIN) * seconds;
        let up = Vec3::new(0.0, 1.0, 0.0);
        camera.target += (right * walk[0] + ahead * walk[1] + up * walk[2]) * step;
    }

    /// Stop a glide where it is.
    pub(super) fn stop_glide(&mut self) {
        self.live.cam.glide = None;
    }

    /// True while a glide is moving the camera.
    #[must_use]
    pub fn gliding(&self) -> bool {
        self.live.cam.glide.is_some()
    }

    /// The pose that centres `handle`: orbit target on it, and a distance that
    /// shows the whole thing. A sun has no place, so the camera turns to face it.
    fn focus_pose(&self, handle: SceneHandle) -> Option<OrbitCamera> {
        let now = self.live.camera;
        if let Some(sun) = self.sun_world(handle) {
            let eye = now.eye();
            let forward = (sun - eye).normalize();
            let pitch = forward.y.clamp(-1.0, 1.0).asin().clamp(-1.5, 1.5);
            let yaw = forward.x.atan2(-forward.z);
            return Some(OrbitCamera { target: eye + forward * now.distance, yaw, pitch, ..now });
        }
        let centre = self
            .scene
            .models()
            .find(|(item, _)| *item == handle)
            .map(|(_, model)| (model.center, model.half))
            .or_else(|| self.world_of(handle).map(|at| (at, [0.0; 3])))?;
        let extent = Vec3::new(centre.1[0], centre.1[1], centre.1[2]).length();
        let distance = if extent > 0.0 { (extent * 2.6).clamp(1.5, 200.0) } else { now.distance.min(12.0) };
        Some(OrbitCamera {
            target: Vec3::new(centre.0[0], centre.0[1], centre.0[2]),
            distance,
            ..now
        })
    }

    /// Centre the camera on the selection with a glide and keep orbiting around it.
    ///
    /// # Errors
    ///
    /// Nothing is selected, or the selection has no place in the scene.
    pub fn focus_selection(&mut self) -> Result<(), String> {
        let handle = self.selection.ok_or("nothing selected")?;
        let pose = self.focus_pose(handle).ok_or("scene handle is stale")?;
        self.glide_to(pose);
        Ok(())
    }

    /// True while a drag holds the pointer: the window should lock it so the
    /// motion goes on past the screen edge.
    #[must_use]
    pub fn wants_pointer_lock(&self) -> bool {
        self.pointer_drag()
    }

    /// Set the camera directly. Yaw and pitch are the look direction in radians.
    pub fn set_camera(&mut self, target: Vec3, yaw: f32, pitch: f32, distance: f32) {
        self.stop_glide();
        let camera = &mut self.live.camera;
        camera.target = target;
        camera.yaw = yaw;
        camera.pitch = pitch.clamp(-1.5, 1.5);
        camera.distance = distance.clamp(0.5, 500.0);
    }
}

impl Editor {
    /// `{"do":"camera", "target":[x,y,z], "yaw":.., "pitch":.., "distance":..}`:
    /// each part that is named replaces the camera's own.
    pub(super) fn drive_camera(&mut self, value: &Value) -> Result<(), String> {
        let now = self.live.camera;
        let number = |key: &str, old: f32| -> Result<f32, String> {
            match value.get(key) {
                None => Ok(old),
                Some(item) => item
                    .as_f64()
                    .ok_or_else(|| format!("camera {key} is not a number"))
                    .and_then(super::px),
            }
        };
        let target = match value.get("target").and_then(Value::as_array) {
            None => now.target,
            Some(list) => {
                let axis = |at: usize| {
                    list.get(at)
                        .and_then(Value::as_f64)
                        .ok_or_else(|| "camera target is [x, y, z]".to_string())
                        .and_then(super::px)
                };
                Vec3::new(axis(0)?, axis(1)?, axis(2)?)
            }
        };
        self.set_camera(target, number("yaw", now.yaw)?, number("pitch", now.pitch)?, number("distance", now.distance)?);
        Ok(())
    }

    /// The camera for `inspect`: where it orbits, how, and whether it is gliding.
    pub(super) fn camera_json(&self) -> Value {
        let camera = self.live.camera;
        let num = |value: f32| genos_json::float(f64::from(value));
        genos_json::object([
            ("target", genos_json::array(vec![num(camera.target.x), num(camera.target.y), num(camera.target.z)])),
            ("yaw", num(camera.yaw)),
            ("pitch", num(camera.pitch)),
            ("distance", num(camera.distance)),
            ("gliding", genos_json::bool(self.gliding())),
        ])
    }
}
