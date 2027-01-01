//! Free flight, walking on terrain and orbit around a double-clicked object.

use std::sync::Arc;
use genos_terrain::collision::{Hull, Obstacles};
use genos_ecs::SceneHandle;
use genos_json::Value;
use genos_scene::{look_direction, Vec3, PITCH_LIMIT};

use super::live::{EditorInput, OrbitCamera};
use super::Editor;

/// Relative to the road. Wheel order is front left, front right, rear left, rear right.
#[derive(Clone, Copy, Debug)]
pub struct SuspensionReadout {
    pub steering_deg: f32,
    pub roll_deg: f32,
    pub pitch_deg: f32,
    pub heave_m: f32,
    pub lateral_mps2: f32,
    pub longitudinal_mps2: f32,
    pub travel_m: [f32; 4],
    pub load_n: [f32; 4],
}

impl SuspensionReadout {
    /// The suspension values shared by the camera and object details.
    #[must_use]
    pub fn json(&self) -> Value {
        let num = |value: f32| genos_json::float(f64::from(value));
        genos_json::object([
            ("steering_deg", num(self.steering_deg)),
            ("roll_deg", num(self.roll_deg)),
            ("pitch_deg", num(self.pitch_deg)),
            ("heave_m", num(self.heave_m)),
            ("lateral_mps2", num(self.lateral_mps2)),
            ("longitudinal_mps2", num(self.longitudinal_mps2)),
            ("travel_m", genos_json::array(self.travel_m.map(num).to_vec())),
            ("load_n", genos_json::array(self.load_n.map(num).to_vec())),
        ])
    }
}

/// Two presses this close, in milliseconds, are a double click.
pub(super) const DOUBLE_MS: u64 = 400;
/// Two presses this close, in pixels, are a double click.
const DOUBLE_PX: f32 = 8.0;
/// A left press on empty space becomes a drag after this many pixels.
pub(super) const DRAG_START: f32 = 4.0;
/// Frames a glide takes.
const GLIDE_FRAMES: u8 = 14;
/// Radians of rotation per pixel dragged.
pub(super) const ORBIT_PER_PX: f32 = 0.008;
const DEFAULT_SPEED: f32 = 8.0;
const WALK_SPEED: f32 = 1.6;
const MIN_SPEED: f32 = 0.25;
const MAX_SPEED: f32 = 8192.0;
const DOUBLINGS_PER_SECOND: f32 = 2.0;
const SPEED_STEP: f32 = 1.0 / 8.0;
const IDLE_HOLD_MS: u64 = 160;
const SECONDS_PER_NOTCH: f32 = 0.125;
const HINT_MS: u64 = 1800;
/// The longest frame a walk step counts, in milliseconds. A stall does not jump.
const WALK_MAX_MS: u64 = 100;

/// A move of the orbit from one pose to another.
#[derive(Clone, Copy, Debug)]
pub(super) struct Glide {
    from: OrbitCamera,
    to: OrbitCamera,
    frame: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Free,
    Walk,
    Orbit(SceneHandle),
}

/// Camera state beside the orbit itself.
#[derive(Clone, Debug)]
pub(crate) struct CameraState {
    glide: Option<Glide>,
    mode: Mode,
    free_speed: f32,
    walk_speed: f32,
    obstacles: Option<Arc<Obstacles>>,
    parked: Option<Hull>,
    suspension: Option<SuspensionReadout>,
    blocked: bool,
    pub(super) ground: Option<f32>,
    /// Signed metres per second and whether the view is inside the cab.
    pub(super) drive: Option<(f32, bool)>,
    pub(super) condition: Option<[f32; 2]>,
    pub(super) rear_condition: Option<[f32; 2]>,
    pub(super) preview: Option<String>,
    pub(super) vehicle_available: bool,
    pub(super) hatch_opening: Option<f32>,
    held_ms: u64,
    remainder: Vec3,
    pub(super) hint_until: u64,
    /// When and where the last viewport press landed.
    pub(super) press: Option<(u64, [f32; 2])>,
}

impl Default for CameraState {
    fn default() -> Self {
        Self {
            glide: None,
            mode: Mode::Free,
            free_speed: DEFAULT_SPEED,
            walk_speed: WALK_SPEED,
            obstacles: None,
            parked: None,
            suspension: None,
            blocked: false,
            ground: None,
            drive: None,
            condition: None,
            rear_condition: None,
            preview: None,
            vehicle_available: false,
            hatch_opening: None,
            held_ms: 0,
            remainder: Vec3::ZERO,
            hint_until: 0,
            press: None,
        }
    }
}

impl CameraState {
    fn walking_floor(&self, eye: Vec3, height: &dyn Fn(Vec3) -> Option<f32>) -> Option<f32> {
        let y = height(eye)?;
        Some(self.obstacles.as_ref().map_or(y, |site| site.walking_height(eye, y)))
    }

    pub(super) fn walking(&self) -> bool {
        self.mode == Mode::Walk
    }

    pub(super) fn speed_mps(&self) -> f32 {
        self.speed_for(self.mode)
    }

    fn speed_for(&self, mode: Mode) -> f32 {
        if mode == Mode::Walk { self.walk_speed } else { self.free_speed }
    }

    fn set_speed(&mut self, speed: f32) {
        if self.walking() {
            self.walk_speed = speed;
        } else {
            self.free_speed = speed;
        }
    }

    fn scale_speed(&mut self, doublings: f32, now_ms: u64) {
        self.set_speed((self.speed_mps() * doublings.exp2()).clamp(MIN_SPEED, MAX_SPEED));
        self.hint_until = now_ms.saturating_add(HINT_MS);
    }

    pub(super) fn adjust_speed(&mut self, key: char, now_ms: u64) {
        match key {
            '+' | '=' => self.scale_speed(SPEED_STEP, now_ms),
            '-' => self.scale_speed(-SPEED_STEP, now_ms),
            '0' => {
                self.set_speed(if self.walking() { WALK_SPEED } else { DEFAULT_SPEED });
                self.hint_until = now_ms.saturating_add(HINT_MS);
            }
            _ => {}
        }
    }

    fn ramp_speed(&mut self, input: &EditorInput, elapsed_ms: u64, moving: bool) {
        if input.shift == input.ctrl || input.buttons[0] || input.buttons[2] || (!moving && !input.keys.is_empty()) {
            self.held_ms = 0;
            return;
        }
        // Allow a short Ctrl or Shift chord for selection and shortcuts when stationary.
        self.held_ms = self.held_ms.saturating_add(elapsed_ms);
        let active = if moving { elapsed_ms } else { elapsed_ms.min(self.held_ms.saturating_sub(IDLE_HOLD_MS)) };
        let change = std::time::Duration::from_millis(active).as_secs_f32() * DOUBLINGS_PER_SECOND;
        self.scale_speed(if input.shift { change } else { -change }, input.now_ms);
    }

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
        self.live.cam.remainder = Vec3::ZERO;
        self.live.cam.glide = Some(Glide { from: self.live.camera, to, frame: 0 });
    }

    /// One frame of an open glide.
    pub(super) fn step_glide(&mut self) {
        if matches!(self.live.cam.mode, Mode::Orbit(h) if Some(h) != self.selection) {
            self.unfocus();
        }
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

    pub(super) fn orbiting(&self) -> bool {
        matches!(self.live.cam.mode, Mode::Orbit(h) if Some(h) == self.selection)
    }

    pub(super) fn unfocus(&mut self) {
        if !self.live.cam.walking() {
            self.live.cam.mode = Mode::Free;
        }
        self.live.cam.remainder = Vec3::ZERO;
        self.stop_glide();
    }

    pub(super) fn free_camera(&mut self) {
        self.live.cam.mode = Mode::Free;
        self.unfocus();
        self.live.cam.ground = None;
    }

    pub(super) fn update_ground(&mut self, height: &dyn Fn(Vec3) -> Option<f32>) {
        let ground = self.live.cam.walking_floor(self.live.camera.eye(), height);
        if ground.is_some() && self.live.cam.ground.is_none() {
            self.live.cam.hint_until = self.live.now_ms.saturating_add(HINT_MS);
        }
        self.live.cam.ground = ground;
        if self.live.cam.walking() {
            if let Some(y) = ground {
                self.live.camera.stand_on(y);
            }
        }
    }

    pub(super) fn toggle_walk(&mut self) {
        if self.live.cam.walking() {
            self.change_mode(Mode::Free);
        } else if let Some(y) = self.live.cam.ground {
            self.change_mode(Mode::Walk);
            self.live.camera.stand_on(y);
        }
    }

    fn change_mode(&mut self, mode: Mode) {
        let show_hint = self.live.cam.walking() || mode == Mode::Walk;
        self.unfocus();
        self.live.cam.mode = mode;
        self.live.cam.blocked = false;
        self.live.cam.held_ms = 0;
        self.live.cam.press = None;
        if show_hint {
            self.live.cam.hint_until = self.live.now_ms.saturating_add(HINT_MS);
        }
    }

    pub(super) fn navigate(
        &mut self,
        input: &EditorInput,
        wheel: f32,
        since_ms: u64,
        height: &dyn Fn(Vec3) -> Option<f32>,
    ) {
        let walking = self.live.cam.walking();
        let [right, ahead, lift] = input.walk;
        let up = if walking { 0.0 } else { lift };
        let moving = right != 0.0 || ahead != 0.0 || up != 0.0 || wheel != 0.0;
        let elapsed = since_ms.min(WALK_MAX_MS);
        let previous = self.live.cam.speed_mps();
        self.live.cam.ramp_speed(input, elapsed, moving);
        if input.buttons[1] || moving {
            self.live.cam.hint_until = input.now_ms.saturating_add(HINT_MS);
        }
        if !moving {
            return;
        }
        self.stop_glide();
        let seconds = std::time::Duration::from_millis(elapsed).as_secs_f32();
        let speed = self.live.cam.speed_mps();
        let step = f32::midpoint(previous, speed) * seconds;
        if self.orbiting() {
            let camera = &mut self.live.camera;
            let angle = step / camera.distance;
            camera.yaw -= right * angle;
            camera.pitch = (camera.pitch - up * angle).clamp(-PITCH_LIMIT, PITCH_LIMIT);
            camera.distance = ((camera.distance - ahead * step) * 0.88_f32.powf(wheel)).clamp(0.5, 500.0);
            return;
        }
        let camera = &mut self.live.camera;
        let forward = if walking { look_direction(camera.yaw, 0.0) } else { camera.forward() };
        let vertical = Vec3::new(0.0, 1.0, 0.0);
        let across = forward.cross(vertical).normalize();
        let direction = (across * right + forward * ahead + vertical * up).normalize();
        let delta = direction * step + forward * (wheel * speed * SECONDS_PER_NOTCH);
        let before = camera.target;
        let mut requested = delta + self.live.cam.remainder;
        if walking {
            if let Some(solids) = &self.live.cam.obstacles {
                let lift = Vec3::Y * genos_scene::CAMERA_HEIGHT;
                (requested, self.live.cam.blocked) = solids.walk(
                    camera.eye() - lift,
                    requested,
                    self.live.cam.parked,
                    &|foot| self.live.cam.walking_floor(foot + lift, height),
                );
            }
        }
        camera.target += requested;
        self.live.cam.remainder = requested - (camera.target - before);
        if walking {
            if let Some(y) = self.live.cam.walking_floor(camera.eye(), height) {
                self.live.cam.ground = Some(y);
                camera.stand_on(y);
            } else {
                camera.target = before;
                self.live.cam.remainder = Vec3::ZERO;
            }
        }
    }

    pub(super) fn stop_glide(&mut self) {
        if let Some(glide) = self.live.cam.glide.take() {
            if self.orbiting() {
                self.live.camera = glide.to;
            }
        }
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
            let pitch = forward.y.clamp(-1.0, 1.0).asin().clamp(-PITCH_LIMIT, PITCH_LIMIT);
            let yaw = forward.x.atan2(-forward.z);
            return Some(OrbitCamera { target: eye + forward * now.distance, yaw, pitch, ..now });
        }
        let centre = self
            .scene
            .model_world_bounds(handle)
            .or_else(|| {
                let solid = self.scene.solid_at(self.scene.solid_index(handle)?)?;
                let mid = solid.position + Vec3::Y * (solid.height * 0.5);
                let point = genos_scene::world_point(&self.scene, handle, mid);
                Some(([point.x, point.y, point.z], [0.0; 3]))
            })
            .or_else(|| self.world_of(handle).map(|at| (at, [0.0; 3])))?;
        let target = Vec3::new(centre.0[0], centre.0[1], centre.0[2]);
        let extent = Vec3::new(centre.1[0], centre.1[1], centre.1[2]).length();
        let framing = if extent > 0.0 { (extent * 2.6).clamp(1.5, 200.0) } else { 12.0 };
        let distance = (now.eye() - target).length().clamp(0.5, framing);
        Some(OrbitCamera {
            target,
            distance,
            ..now
        })
    }

    pub(super) fn frame_view(&mut self) -> Result<(), String> {
        let handle = self.selection.ok_or("nothing selected")?;
        let pose = self.focus_pose(handle).ok_or("scene handle is stale")?;
        if !self.orbiting() {
            self.live.cam.mode = Mode::Free;
        }
        self.glide_to(pose);
        Ok(())
    }

    /// Centre the camera on the selection and orbit until the author clears focus.
    ///
    /// # Errors
    ///
    /// Nothing is selected, or the selection has no place in the scene.
    pub fn focus_selection(&mut self) -> Result<(), String> {
        self.frame_view()?;
        self.live.cam.mode = self.selection.filter(|h| self.sun_world(*h).is_none()).map_or(Mode::Free, Mode::Orbit);
        Ok(())
    }

    /// True while a drag holds the pointer: the window should lock it so the
    /// motion goes on past the screen edge.
    #[must_use]
    pub fn wants_pointer_lock(&self) -> bool {
        self.pointer_drag()
    }

    /// Shorten a walk step against moving obstacles after resolving static scenery.
    /// The callback receives eye positions and returns the permitted fraction.
    pub fn constrain_walk(&mut self, before: Vec3, allowed: impl FnOnce(Vec3, Vec3) -> f32) {
        if !self.live.cam.walking() {
            return;
        }
        let eye = self.live.camera.eye();
        if eye.x == before.x && eye.z == before.z {
            return;
        }
        let fraction = allowed(before, eye);
        if fraction < 1. {
            self.live.camera.target += (before - eye) * (1. - fraction.max(0.));
            self.live.cam.remainder = Vec3::ZERO;
            self.live.cam.blocked = true;
        }
    }

    /// Set the camera directly. Yaw and pitch are the look direction in radians.
    pub fn set_camera(&mut self, target: Vec3, yaw: f32, pitch: f32, distance: f32) {
        self.free_camera();
        self.live.camera = OrbitCamera::pose(target, yaw, pitch, distance);
    }
}

impl OrbitCamera {
    fn pose(target: Vec3, yaw: f32, pitch: f32, distance: f32) -> Self {
        Self {
            target,
            yaw,
            pitch: pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT),
            distance: distance.clamp(0.5, 500.0),
        }
    }

    fn stand_on(&mut self, ground: f32) {
        self.target.y = ground + genos_scene::CAMERA_HEIGHT + self.forward().y * self.distance;
    }
}

impl Editor {
    /// `{"do":"camera", "target":[x,y,z], "yaw":.., "pitch":.., "distance":..}`:
    /// each part that is named replaces the camera's own.
    pub(super) fn drive_camera(&mut self, value: &Value, height: &dyn Fn(Vec3) -> Option<f32>) -> Result<(), String> {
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
        let pose = ["target", "yaw", "pitch", "distance"].iter().any(|key| value.get(key).is_some());
        let mode = match value.get("mode").map(Value::as_str) {
            Some(Some("walk")) => Mode::Walk,
            Some(Some("free")) => Mode::Free,
            Some(_) => return Err("camera mode must be walk or free. Use focus for orbit.".into()),
            None if pose && !self.live.cam.walking() => Mode::Free,
            None => self.live.cam.mode,
        };
        let speed = number("speed_mps", self.live.cam.speed_for(mode))?;
        if !(MIN_SPEED..=MAX_SPEED).contains(&speed) {
            return Err(format!("camera speed_mps must be between {MIN_SPEED} and {MAX_SPEED}"));
        }
        if pose || value.get("mode").is_some() {
            let mut next = OrbitCamera::pose(
                target,
                number("yaw", now.yaw)?,
                number("pitch", now.pitch)?,
                number("distance", now.distance)?,
            );
            let ground = self.live.cam.walking_floor(next.eye(), height);
            if mode == Mode::Walk {
                next.stand_on(ground.ok_or("Walk needs terrain below the camera")?);
            }
            self.change_mode(mode);
            self.live.cam.ground = ground;
            self.live.camera = next;
        }
        self.live.cam.set_speed(speed);
        Ok(())
    }

    /// The camera for `inspect`: where it orbits, how, and whether it is gliding.
    /// A preview shortcut must leave text fields and tools alone.
    #[must_use]
    pub fn viewport_keys(&self) -> bool {
        !self.tools.active() && !self.workspace.typing() && self.viewer_state().is_none()
    }

    pub fn show_preview(&mut self, hint: Option<String>) {
        self.live.cam.preview = hint;
    }

    /// A loaded vehicle can be entered from any camera position.
    pub fn set_vehicle_available(&mut self, available: bool) {
        if available && !self.live.cam.vehicle_available {
            self.live.cam.hint_until = self.live.now_ms.saturating_add(HINT_MS);
        }
        self.live.cam.vehicle_available = available;
    }

    /// Travel from closed to fully raised, absent for vehicles without a hatch.
    pub fn set_hatch_opening(&mut self, fraction: Option<f32>) {
        self.live.cam.hatch_opening = fraction;
    }

    /// Supply this scene's fixed obstacles and the current parked vehicle.
    /// The contact flag describes the last movement, independent of speed settings.
    pub fn set_obstacles(&mut self, obstacles: Option<&Arc<Obstacles>>, parked: Option<Hull>, driving_hit: Option<bool>) {
        self.live.cam.obstacles = obstacles.cloned();
        self.live.cam.parked = parked;
        if let Some(hit) = driving_hit {
            self.live.cam.blocked = hit;
        } else if !self.live.cam.walking() {
            self.live.cam.blocked = false;
        }
    }

    pub fn show_suspension(&mut self, suspension: Option<SuspensionReadout>) {
        self.live.cam.suspension = suspension;
    }

    /// Display the transient terrain vehicle preview in the viewport and context.
    pub fn show_drive(&mut self, state: Option<(f32, bool)>) {
        if self.live.cam.drive.is_some() && state.is_none() && self.live.cam.vehicle_available {
            self.live.cam.hint_until = self.live.now_ms.saturating_add(HINT_MS);
        }
        self.live.cam.drive = state;
        if state.is_none() {
            self.live.cam.condition = None;
            self.live.cam.rear_condition = None;
        }
    }

    /// Remaining front protection and powerplant capacity, as fractions.
    pub fn show_condition(&mut self, condition: Option<[f32; 2]>) {
        self.live.cam.condition = condition;
    }

    /// Remaining rear bumper and rear drivetrain capacity, as fractions.
    pub fn show_rear_condition(&mut self, condition: Option<[f32; 2]>) {
        self.live.cam.rear_condition = condition;
    }

    pub(super) fn camera_json(&self) -> Value {
        let camera = self.live.camera;
        let num = |value: f32| genos_json::float(f64::from(value));
        let eye = camera.eye();
        let mode = match self.live.cam.drive {
            Some((_, true)) => "cab",
            Some((_, false)) => "chase",
            None if self.live.cam.preview.is_some() => "preview",
            None if self.orbiting() => "orbit",
            None if self.live.cam.walking() => "walk",
            None => "free",
        };
        let speed = self.live.cam.drive.map_or(self.live.cam.speed_mps(), |(speed, _)| speed);
        genos_json::object([
            ("mode", genos_json::string(mode)),
            ("collision", genos_json::bool(self.live.cam.blocked)),
            ("suspension", self.live.cam.suspension.as_ref().map_or(Value::Null, SuspensionReadout::json)),
            ("solid_triangles", genos_json::int(self.live.cam.obstacles.as_ref()
                .and_then(|index| i64::try_from(index.triangles()).ok()).unwrap_or(0))),
            ("vehicle_available", genos_json::bool(self.live.cam.vehicle_available)),
            ("play_available", genos_json::bool(self.play_available())),
            ("hatch_opening", self.live.cam.hatch_opening.map_or(Value::Null, num)),
            ("eye", genos_json::array(vec![num(eye.x), num(eye.y), num(eye.z)])),
            ("terrain_y", self.live.cam.ground.map_or(Value::Null, num)),
            ("speed_mps", num(speed)),
            ("walk_mps", num(speed)),
            ("target", genos_json::array(vec![num(camera.target.x), num(camera.target.y), num(camera.target.z)])),
            ("yaw", num(camera.yaw)),
            ("pitch", num(camera.pitch)),
            ("distance", num(camera.distance)),
            ("gliding", genos_json::bool(self.gliding())),
        ])
    }
}
