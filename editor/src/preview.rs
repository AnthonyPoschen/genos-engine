//! Project controls for an immediate preview or the editor's Play button.
use genos_input::{InputCode, InputSystem};
use genos_scene::Vec3;

mod climate_map;
pub use climate_map::ClimateMap;

pub use genos_mcp::audio as audio_controls;
pub use genos_audio::environment::{Drive, Motorboat};
pub use genos_editor_dock::{ExposedObject, ObjectExposure, PlayMenu};
pub use genos_render::{OverlayAtlas, ScreenLine, ScreenQuad, ScreenRect};
pub use genos_scene_program::LiveScene;
pub use genos_ui::{Action, PanelBlock, PanelButton, PanelDropdown, PanelRow, PanelSlider, PanelTab, SliderStep};
pub use genos_ui::{desktop_face_at, AtlasGlyph, OutlineFont, Rect, WorkspaceFont};

pub type OpenPreview = fn(&mut LiveScene) -> Result<Box<dyn Preview>, String>;

#[derive(Clone, Copy)]
pub(super) enum Launch {
    Immediate(OpenPreview),
    OnPlay(Play),
}

#[derive(Clone, Copy)]
pub(super) struct Play {
    pub available: fn(&LiveScene) -> bool,
    pub open: OpenPreview,
    pub settings: Option<OpenSettings>,
}

pub type OpenSettings = fn(&LiveScene) -> Result<Option<Box<dyn EditorSettings>>, String>;

/// Per-document project controls for the free editor camera. The project
/// can pass a snapshot to local Play without owning editor navigation.
pub trait EditorSettings {
    fn page(&self) -> PanelTab;
    /// Optional survey layer for the free camera.
    fn climate_map(&self) -> Option<&ClimateMap> { None }
    fn apply(&mut self, action: &Action) -> bool;
    fn take_request(&mut self) -> bool { false }
    /// # Errors
    /// Returns the project error if it cannot update the open scene.
    fn update(&mut self, live: &mut LiveScene, view: View, seconds: f32) -> Result<(), String>;
    /// # Errors
    /// Returns the project error if it cannot start a preview of the open scene.
    fn play(&mut self, live: &mut LiveScene) -> Result<Box<dyn Preview>, String>;

}

/// Pointer in window pixels, relative to the top left.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct ScreenInput {
    pub size: [u32; 2],
    pub position: [f32; 2],
    pub down: bool,
    pub right_down: bool,
    /// Vertical wheel notches, positive for scrolling up.
    pub wheel: f32,
}

/// Short keyboard name for a gameplay prompt.
#[must_use]
pub fn key_label(key: InputCode) -> String {
    match genos_input::name(key).trim_start_matches("key_") {
        "shift_left" | "shift_right" => "Shift".into(),
        "control_left" | "control_right" => "Ctrl".into(),
        "alt_left" | "alt_right" => "Alt".into(),
        "left_bracket" => "[".into(),
        "right_bracket" => "]".into(),
        "semicolon" => ";".into(),
        "space" => "Space".into(),
        "page_up" => "PgUp".into(),
        "page_down" => "PgDn".into(),
        "comma" => ",".into(),
        "period" => ".".into(),
        "slash" => "/".into(),
        "minus" => "-".into(),
        "equal" => "=".into(),
        "mouse_left" => "LMB".into(),
        "mouse_right" => "RMB".into(),
        "mouse_middle" => "MMB".into(),
        "mouse_button4" => "Mouse 4".into(),
        "mouse_button5" => "Mouse 5".into(),
        "gamepad_face_south" => "A".into(),
        "gamepad_face_east" => "B".into(),
        "gamepad_face_west" => "X".into(),
        "gamepad_face_north" => "Y".into(),
        "gamepad_select" => "View".into(),
        "gamepad_left_stick_press" => "LS click".into(),
        "gamepad_right_stick_press" => "RS click".into(),
        "gamepad_left_shoulder" => "LB".into(),
        "gamepad_right_shoulder" => "RB".into(),
        "gamepad_left_trigger" => "LT".into(),
        "gamepad_right_trigger" => "RT".into(),
        "gamepad_dpad_left" => "D-pad left".into(),
        "gamepad_right_stick_left" => "RS left".into(),
        "gamepad_left_stick_left" => "LS left".into(),
        "gamepad_dpad_right" => "D-pad right".into(),
        "gamepad_right_stick_right" => "RS right".into(),
        "gamepad_left_stick_right" => "LS right".into(),
        "gamepad_dpad_up" => "D-pad up".into(),
        "gamepad_right_stick_up" => "RS up".into(),
        "gamepad_left_stick_up" => "LS up".into(),
        "gamepad_dpad_down" => "D-pad down".into(),
        "gamepad_right_stick_down" => "RS down".into(),
        "gamepad_left_stick_down" => "LS down".into(),
        name => name.to_ascii_uppercase(),
    }
}

pub use genos_vehicles::{DriveInput, Pedals};

/// One logical action from a project input source, sampled for this frame.
#[derive(Clone, Copy, Debug)]
pub struct ExternalAction {
    pub key: InputCode,
    /// Directional pressure from zero to one, independent of the button threshold.
    pub strength: f32,
    pub pressed: bool,
    pub down: bool,
}

#[derive(Clone)]
pub struct Controls<'a> {
    throttle_enabled: bool,
    pub screen: ScreenInput,
    /// Elapsed time, capped so a hitch cannot advance a whole journey.
    pub seconds: f32,
    /// Right, forward and up. Opposing inputs cancel.
    pub movement: [f32; 3],
    /// Right and up in radians from mouse motion and right stick.
    pub look: [f32; 2],
    /// Zero-based item clicked in the project menu this frame.
    pub menu_choice: Option<usize>,
    input: Option<&'a InputSystem>,
    mouse_look: [f32; 2],
    stick_deadzones: Option<[f32; 2]>,
    bindings: Option<&'a [(InputCode, InputCode)]>,
    controller: Option<&'a [(InputCode, Option<InputCode>)]>,
    pad: Option<usize>,
    external: &'a [ExternalAction],
}

const MAX_STEP_MS: u64 = 100;

/// Keep at most one update in reserve after a slow frame. A pause or a
/// long load starts a fresh interval instead of replaying stale controls.
pub(super) fn frame_seconds(cursor: &mut u64, now: u64) -> f32 {
    let elapsed = now.saturating_sub(*cursor);
    let step = elapsed.min(MAX_STEP_MS);
    *cursor = if elapsed <= 2 * MAX_STEP_MS && now >= *cursor {
        *cursor + step
    } else {
        now
    };
    std::time::Duration::from_millis(step).as_secs_f32()
}

impl<'a> Controls<'a> {
    #[cfg(test)]
    fn new(elapsed_ms: u64, input: Option<&'a InputSystem>, look: [f32; 2]) -> Self {
        let seconds = frame_seconds(&mut 0, elapsed_ms);
        Self::sample(seconds, input, look)
    }

    /// Build a gameplay frame from live or replayed device state.
    /// Pass no input when the viewport lacks keyboard focus.
    #[must_use]
    pub fn sample(seconds: f32, input: Option<&'a InputSystem>, look: [f32; 2]) -> Self {
        let pad = input.and_then(|devices| {
            devices
                .gamepads
                .iter()
                .enumerate()
                .filter(|(_, p)| p.view.connected)
                .max_by_key(|(_, p)| {
                    (
                        p.view.id == devices.active_id(),
                        p.glyphs == genos_input::GlyphSet::Xbox,
                    )
                })
                .map(|(index, _)| index)
        });
        let mut controls = Self {
            throttle_enabled: true,
            seconds,
            movement: [0.; 3],
            external: &[],
            mouse_look: if input.is_some() { look } else { [0.; 2] },
            stick_deadzones: None,
            bindings: None,
            controller: None,
            look: if input.is_some() { look } else { [0.; 2] },
            menu_choice: None,
            screen: ScreenInput::default(),
            input,
            pad,
        };
        controls.update_movement();
        controls.mix_look([1.; 2], 1.);
        controls
    }

    fn mix_look(&mut self, mouse_scale: [f32; 2], stick_scale: f32) {
        let right = self.stick(InputCode::gamepad_right_stick);
        let dt = self.seconds * stick_scale;
        self.look = [
            self.mouse_look[0] * mouse_scale[0] + right.x * 2.8 * dt,
            self.mouse_look[1] * mouse_scale[1] + right.y * 2.0 * dt,
        ];
    }

    /// Configure keyboard and mouse together with left and right stick rest
    /// thresholds and a separate right-stick look multiplier for this frame.
    #[must_use]
    pub fn configured_with_sticks<'b>(
        mut self,
        bindings: &'b [(InputCode, InputCode)],
        mouse_scale: [f32; 2],
        deadzones: [f32; 2],
        stick_scale: f32,
    ) -> Controls<'b>
    where
        'a: 'b,
    {
        self.stick_deadzones = Some(deadzones);
        self.configure_frame(bindings, mouse_scale, stick_scale)
    }

    /// Apply a project's logical-to-physical keys to this frame only. A project
    /// that supplies bindings owns WASD movement instead of editor aliases.
    /// Mouse scaling leaves the right stick independent.
    #[must_use]
    pub fn configured<'b>(
        self,
        bindings: &'b [(InputCode, InputCode)],
        mouse_scale: [f32; 2],
    ) -> Controls<'b>
    where
        'a: 'b,
    {
        self.configure_frame(bindings, mouse_scale, 1.)
    }

    fn configure_frame<'b>(
        self,
        bindings: &'b [(InputCode, InputCode)],
        mouse_scale: [f32; 2],
        stick_scale: f32,
    ) -> Controls<'b>
    where
        'a: 'b,
    {
        let mut frame: Controls<'b> = self;
        frame.bindings = Some(bindings);
        frame.mix_look(mouse_scale, stick_scale);
        frame.update_movement();
        frame
    }

    fn keyboard_motion(&self) -> [f32; 2] {
        use InputCode as K;
        let axis = |a, b| f32::from(i8::from(self.held_key(a)) - i8::from(self.held_key(b)));
        [axis(K::key_d, K::key_a), axis(K::key_w, K::key_s)]
    }

    /// The physical key for an action, for example when drawing a hint.
    #[must_use]
    pub fn bound_key(&self, key: InputCode) -> InputCode {
        self.bindings
            .and_then(|pairs| pairs.iter().find(|(logical, _)| *logical == key))
            .map_or(key, |&(_, physical)| physical)
    }

    fn stick(&self, key: InputCode) -> genos_input::Axis2d {
        self.pad
            .zip(self.input)
            .and_then(|(slot, input)| {
                let pad = &input.gamepads[slot];
                if let Some([left, right]) = self.stick_deadzones {
                    let threshold = if key == InputCode::gamepad_left_stick { left } else { right };
                    pad.axis2d_with_deadzone(key, threshold)
                } else {
                    pad.axis2d(key)
                }
            })
            .unwrap_or_default()
    }

    #[must_use]
    pub fn using_gamepad(&self) -> bool {
        self.pad
            .zip(self.input)
            .is_some_and(|(slot, input)| input.gamepads[slot].view.id == input.active_id())
    }

    /// Assign independent controller buttons or analog directions to the same actions.
    /// An empty slot leaves the action available to keyboard and mouse only.
    #[must_use]
    pub fn with_controller<'b>(self, bindings: &'b [(InputCode, Option<InputCode>)]) -> Controls<'b>
    where 'a: 'b,
    {
        let mut frame: Controls<'b> = self;
        frame.controller = Some(bindings);
        frame.update_movement();
        frame
    }

    /// Add already-bound actions to the device sample. A new slice replaces
    /// previous external actions. An empty slice restores device input alone.
    #[must_use]
    pub fn with_external_actions<'b>(self, actions: &'b [ExternalAction]) -> Controls<'b>
    where 'a: 'b,
    {
        let mut frame: Controls<'b> = self;
        if !frame.external.is_empty() || !actions.is_empty() {
            frame.external = actions;
            frame.update_movement();
        }
        frame
    }

    fn external_strength(&self, key: InputCode) -> f32 {
        self.external.iter().filter(|a| a.key == key && a.strength.is_finite())
            .fold(0_f32, |peak, a| peak.max(a.strength)).min(1.)
    }

    fn mix_axis(&self, axis: f32, positive: InputCode, negative: InputCode) -> f32 {
        axis.max(self.external_strength(positive)) - (-axis).max(self.external_strength(negative))
    }

    fn update_movement(&mut self) {
        use InputCode as K;
        let [mut right, mut forward, up] = if self.bindings.is_some() {
            let [x, y] = self.keyboard_motion();
            [x, y, 0.]
        } else {
            self.input.map_or([0.; 3], super::walk)
        };
        if right == 0. && forward == 0. {
            if self.controller.is_some() {
                right = self.pressure(K::key_d) - self.pressure(K::key_a);
                forward = self.pressure(K::key_w) - self.pressure(K::key_s);
            } else {
                let stick = self.stick(K::gamepad_left_stick);
                right = stick.x;
                forward = stick.y;
            }
        }
        self.movement = [
            self.mix_axis(right, K::key_d, K::key_a),
            self.mix_axis(forward, K::key_w, K::key_s),
            up,
        ];
    }

    fn pad_key(&self, key: InputCode) -> Option<InputCode> {
        self.controller.and_then(|pairs| pairs.iter().find(|(k, _)| *k == key))
            .map_or(Some(key), |(_, button)| *button)
    }

    /// Show the active device binding, falling back to the keyboard for empty slots.
    #[must_use]
    pub fn prompt(&self, key: InputCode) -> String {
        let button = self.pad_key(key).filter(|&k| k != key && self.using_gamepad());
        key_label(button.unwrap_or_else(|| self.bound_key(key)))
    }

    fn pressure(&self, key: InputCode) -> f32 {
        use InputCode as K;
        let (Some(input), Some(slot), Some(code)) = (self.input, self.pad, self.pad_key(key)) else {
            return 0.;
        };
        let pad = &input.gamepads[slot];
        for (stick, right, left, up, down) in [
            (K::gamepad_left_stick, K::gamepad_left_stick_right, K::gamepad_left_stick_left,
             K::gamepad_left_stick_up, K::gamepad_left_stick_down),
            (K::gamepad_right_stick, K::gamepad_right_stick_right, K::gamepad_right_stick_left,
             K::gamepad_right_stick_up, K::gamepad_right_stick_down),
        ] {
            if code == right {
                return self.stick(stick).x.max(0.);
            }
            if code == left {
                return (-self.stick(stick).x).max(0.);
            }
            if code == up {
                return self.stick(stick).y.max(0.);
            }
            if code == down {
                return (-self.stick(stick).y).max(0.);
            }
        }
        if code == K::gamepad_left_trigger && pad.left_trigger > 0.01 {
            pad.left_trigger
        } else if code == K::gamepad_right_trigger && pad.right_trigger > 0.01 {
            pad.right_trigger
        } else {
            f32::from(u8::from(pad.down(code)))
        }
    }

    /// Return the strongest pressure for the action across all input sources.
    #[must_use]
    pub fn strength(&self, logical: InputCode) -> f32 {
        if self.held_key(logical) { 1. } else { self.pressure(logical).max(self.external_strength(logical)) }
    }

    #[must_use]
    pub fn pressed(&self, key: InputCode) -> bool {
        self.external.iter().any(|a| a.key == key && a.pressed) || self.device_pressed(key)
    }

    fn device_pressed(&self, key: InputCode) -> bool {
        self.input.is_some_and(|input| {
            let physical = self.bound_key(key);
            input.keyboard.pressed(physical) || input.mouse.pressed(physical)
                || self.pad.zip(self.pad_key(key)).is_some_and(|(slot, k)| input.gamepads[slot].pressed(k))
        })
    }

    fn held_key(&self, key: InputCode) -> bool {
        self.input.is_some_and(|input| {
            let physical = self.bound_key(key);
            input.keyboard.down(physical) || input.mouse.down(physical)
        })
    }

    #[must_use]
    pub fn down(&self, key: InputCode) -> bool {
        self.external.iter().any(|a| a.key == key && a.down) || self.held_key(key) || self.input.is_some_and(|input| {
            self.pad.zip(self.pad_key(key)).is_some_and(|(slot, k)| input.gamepads[slot].down(k))
        })
    }

    pub(super) fn driving_prompt(&self, key: InputCode, default: &str) -> String {
        if self.controller.is_some() { self.prompt(key) } else { default.to_owned() }
    }

    pub(super) fn view_toggle(&self) -> bool {
        self.pressed(InputCode::key_c)
            || self.controller.is_none() && self.pressed(InputCode::gamepad_right_stick_press)
    }

    /// Keep steering, braking and camera controls when propulsion is unavailable.
    #[must_use]
    pub fn without_throttle(&self) -> Self {
        Self {
            throttle_enabled: false,
            ..self.clone()
        }
    }

    /// Instantaneous targets for controls displays and input inspection.
    /// For driving, sample `drive_input` and advance `Pedals` each physics tick.
    #[must_use]
    pub fn driving(&self, previous_key: &mut f32) -> (f32, f32, f32) {
        let input = self.drive_input(previous_key);
        let (gas, brake) = Pedals::default().advance(input, Pedals::TRAVEL_SECONDS);
        (input.steer, gas, brake)
    }

    /// Keep keyboard targets separate from controller pressures.
    #[must_use]
    pub fn drive_input(&self, previous_key: &mut f32) -> DriveInput {
        use InputCode as K;
        let mut drive = self.device_drive_input(previous_key);
        if !self.external.is_empty() {
            drive.enabled = self.throttle_enabled;
            drive.steer = self.mix_axis(drive.steer, K::key_d, K::key_a);
            if drive.keyboard[0] == 0. {
                drive.triggers[0] = self.mix_axis(drive.triggers[0], K::key_w, K::key_s);
            }
            drive.triggers[1] = drive.triggers[1].max(self.external_strength(K::key_space));
        }
        drive
    }

    fn device_drive_input(&self, previous_key: &mut f32) -> DriveInput {
        use InputCode as K;
        let Some(input) = self.input else {
            *previous_key = 0.;
            return DriveInput::default();
        };
        let [mut steer, key_gas] = if self.bindings.is_some() {
            let steer = super::steering_axis(
                (self.held_key(K::key_d), self.held_key(K::key_a)),
                (self.device_pressed(K::key_d), self.device_pressed(K::key_a)),
                *previous_key,
            );
            [steer, self.keyboard_motion()[1]]
        } else {
            [
                super::vehicle_steering(input, *previous_key),
                super::walk(input)[1],
            ]
        };
        *previous_key = steer;
        let keyboard = [key_gas, f32::from(u8::from(self.held_key(K::key_space)))];
        let mut throttle = 0.;
        let mut brake = 0_f32;
        if self.controller.is_some() {
            if steer == 0. {
                steer = self.pressure(K::key_d) - self.pressure(K::key_a);
            }
            if key_gas == 0. {
                let forward = self.pressure(K::key_w);
                throttle = if self.pressure(K::key_s) > 0.5 {
                    -forward
                } else {
                    forward
                };
            }
            brake = brake.max(self.pressure(K::key_space));
        } else if let Some(slot) = self.pad {
            let pad = &input.gamepads[slot];
            let pedal = |value: f32| if value <= 0.01 { 0. } else { value };
            if steer == 0. {
                steer = self.stick(K::gamepad_left_stick).x;
            }
            if key_gas == 0. {
                throttle = if pad.down(K::gamepad_left_shoulder) {
                    -pedal(pad.right_trigger)
                } else {
                    pedal(pad.right_trigger)
                };
            }
            brake = brake.max(pedal(pad.left_trigger));
        }
        DriveInput {
            steer,
            keyboard,
            triggers: [throttle, brake],
            enabled: self.throttle_enabled,
        }
    }
}

pub(super) fn mouse_look([dx, dy]: [f32; 2]) -> [f32; 2] {
    const RADIANS_PER_COUNT: f32 = std::f32::consts::TAU / 10_000.;
    [dx * RADIANS_PER_COUNT, -dy * RADIANS_PER_COUNT]
}

fn stop_captured_play(project: &dyn Preview, input: Option<&InputSystem>) -> bool {
    input.is_some_and(|i| i.keyboard.pressed(InputCode::key_escape)) && !project.handles_escape()
}

impl super::Rig {
    pub(super) fn captures_mouse(&self) -> bool {
        self.editor.debug_rect().is_none() && self.preview.as_ref().is_some_and(|p| {
            p.capture_mouse() && p.screen().is_none() && !p.has_overlay() && p.menu().is_none()
        })
    }

    pub(super) fn leave_preview(&mut self) {
        if let Some(mut project) = self.preview.take() {
            project.leave(&mut self.live);
            self.editor.show_preview(None);
        }
    }

    pub(super) fn step_preview(
        &mut self,
        renderer: &genos_render::Renderer,
        now_ms: u64,
        screen: ScreenInput,
        input: Option<&InputSystem>,
    ) -> Result<(), String> {
        if let Some(play) = self.play {
            if !self.editor.playing() {
                self.leave_preview();
                return Ok(());
            }
            if self.preview.is_none() {
                self.preview = Some(match self.settings.as_mut() {
                    Some(settings) => settings.play(&mut self.live)?,
                    None => (play.open)(&mut self.live)?,
                });
                self.preview_ms = now_ms;
            }
        }
        let captured = self.captures_mouse();
        if captured && self.play.is_some()
            && self.preview.as_ref().is_some_and(|p| stop_captured_play(p.as_ref(), input))
        {
            self.editor.run("stop")?;
            self.leave_preview();
            return Ok(());
        }
        let Some(project) = &mut self.preview else {
            return Ok(());
        };
        project.graphics_capabilities(renderer);
        let seconds = frame_seconds(&mut self.preview_ms, now_ms);
        let look = if captured {
            mouse_look(self.motion.unwrap_or_default())
        } else if project.menu().is_some() {
            self.editor.cancel_play_look();
            [0.; 2]
        } else {
            self.editor.play_look()
        };
        let mut controls = Controls::sample(seconds, input, look);
        controls.screen = screen;
        controls.menu_choice = self.editor.take_play_choice();
        if self.play.is_none()
            && project.screen().is_none()
            && !project.has_overlay()
            && controls.pressed(InputCode::key_escape)
        {
            self.leave_preview();
        } else if !self.live.loading() {
            let view = project.update(&mut self.live, controls)?;
            if project.exit_requested() {
                if self.play.is_some() {
                    self.editor.run("stop")?;
                }
                self.leave_preview();
                return Ok(());
            }
            self.editor.look_from(view.eye, view.yaw, view.pitch);
            self.editor.show_preview(Some(view.hint));
            self.editor.show_play_menu(project.menu());
            if project.screen().is_some() || project.has_overlay() || project.capture_mouse() {
                self.editor.cancel_play_look();
            }
        }
        Ok(())
    }
}

pub struct View {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub hint: String,
}

impl View {
    pub(super) fn apply_to(&self, camera: &mut genos_scene::Camera, project: &dyn Preview) {
        camera.set_pose(self.eye, self.yaw, self.pitch);
        apply_lens(camera, Some(project));
    }
}

pub(super) fn apply_lens(camera: &mut genos_scene::Camera, preview: Option<&dyn Preview>) {
    let zoom = preview.map_or(1., Preview::camera_zoom);
    camera.view_tan = genos_scene::DEFAULT_VIEW_TAN / if zoom.is_finite() { zoom.max(1.) } else { 1. };
    camera.roll = preview.map_or(0., Preview::camera_roll);
}

pub trait Preview {
    /// Elapsed project time for scripted captures. Return None until the
    /// route starts, so loading and staging frames cannot consume a shot.
    fn capture_time_ms(&self) -> Option<u32> {
        None
    }

    /// Local camera tilt in radians after update. Positive tilts the head left.
    fn camera_roll(&self) -> f32 {
        0.0
    }

    /// Whole-view magnification before any optic. A value of one restores the normal field of view.
    fn camera_zoom(&self) -> f32 {
        1.0
    }

    /// A live feed on world-space displays.
    fn monitor(&self) -> Option<genos_render::monitor::MonitorView> {
        None
    }

    /// A physical display for the current atlas, independent of the camera feed.
    fn atlas_panels(&self) -> [Option<genos_render::monitor::AtlasPanel>; 2] {
        [None; 2]
    }

    /// The optic for this frame of the live scene. Return None to lower it.
    fn scope(&self) -> Option<genos_render::scope::ScopeView> {
        None
    }

    /// Step the project simulation and pose its transient models.
    ///
    /// # Errors
    /// Return the cause if the scene can no longer support the preview.
    fn update(&mut self, live: &mut LiveScene, controls: Controls<'_>) -> Result<View, String>;

    /// Capture relative mouse motion for continuous look in Play and standalone games.
    /// Menus, overlays, full-screen pixels and focus loss suspend capture.
    fn capture_mouse(&self) -> bool {
        false
    }

    /// Keep Escape in the project while the mouse is captured in editor Play.
    /// The toolbar Stop action remains available once the project releases capture.
    fn handles_escape(&self) -> bool {
        false
    }

    /// Replace the scene and dock with opaque top-down BGRA8 pixels at
    /// `Controls::screen.size`. The project keeps receiving input and updates.
    fn screen(&self) -> Option<&[u8]> {
        None
    }

    /// True when the preview draws its own fullscreen 2D overlay over the live
    /// 3D Vulkan world and takes over pointer/keyboard input without locking the cursor.
    fn has_overlay(&self) -> bool {
        false
    }

    /// 2D rectangles and vector lines drawn over the live 3D Vulkan world.
    fn overlay(&self, _viewport: [f32; 2]) -> Option<(Vec<ScreenRect>, Vec<ScreenLine>)> {
        None
    }

    /// Draw quads over the world, including during normal play with mouse look.
    /// Set `has_overlay` to replace the host interface and take over input.
    fn overlay_quads(&self, _viewport: [f32; 2]) -> Option<Vec<ScreenQuad>> {
        None
    }

    /// Optional RGBA8888 sprite atlas referenced by [`Self::overlay_quads`].
    fn overlay_atlas(&self) -> Option<&OverlayAtlas> {
        None
    }

    /// Optional dedicated 3D Vulkan [`genos_render::World`] (e.g. an isolated studio stage)
    /// drawn instead of the scene world while active.
    fn world(&self) -> Option<&genos_render::World> {
        None
    }

    /// Number of suspended parent views below the currently displayed world.
    fn world_layer_depth(&self) -> usize {
        usize::from(self.world().is_some())
    }

    /// Optional project page in the editor Settings tree during Play.
    /// Use project-specific ids for the page and its controls.
    fn settings_page(&self) -> Option<PanelTab> {
        None
    }

    /// Consume a project control. Return false for unrelated editor actions.
    fn apply_setting(&mut self, _action: &Action) -> bool {
        false
    }

    /// Request navigation to the project page, for example from captured Play.
    fn take_settings_request(&mut self) -> bool {
        false
    }

    fn menu(&self) -> Option<PlayMenu> {
        None
    }

    /// Standalone window dimensions in pixels, or the launch size.
    fn window_size(&self) -> Option<[u32; 2]> {
        None
    }

    /// Request compositor fullscreen for standalone play.
    fn fullscreen(&self) -> bool {
        false
    }

    /// Synchronize standalone presentation to vertical refresh.
    fn vsync(&self) -> Option<bool> {
        None
    }

    /// Optional standalone frame rate ceiling.
    fn fps_limit(&self) -> Option<u32> {
        None
    }

    /// View distance in metres, or the scene default.
    fn draw_distance(&self) -> Option<u32> {
        None
    }

    /// Shadow preset from off (0) through high (3).
    fn shadow_quality(&self) -> Option<u8> {
        None
    }

    /// Texture filter sample limit for this project (4, 8 or 16).
    /// None or an unsupported value restores the launch setting.
    fn material_anisotropy(&self) -> Option<u32> {
        None
    }

    /// Refresh device-dependent graphics choices before the project handles input.
    fn graphics_capabilities(&mut self, _renderer: &genos_render::Renderer) {}

    /// Return the project's preferred AA mode. The host honours an explicit
    /// `--aa` first. Older projects can keep implementing `fxaa`.
    fn antialias(&self) -> Option<genos_render::Antialias> {
        use genos_render::Antialias;
        self.fxaa().map(|enabled| if enabled { Antialias::Fxaa } else { Antialias::Off })
    }

    /// Legacy on/off preference for FXAA.
    fn fxaa(&self) -> Option<bool> {
        None
    }

    /// Linear amplitude of the host's environment audio, from zero to one.
    /// Project-owned streams manage their own levels.
    fn environment_gain(&self) -> f32 {
        1.0
    }

    /// Per-frame softness of the scene before interface drawing, from zero to one.
    fn defocus(&self) -> f32 {
        0.0
    }

    /// Per-frame attenuation of high frequencies in the project mix, from zero to one.
    fn muffle(&self) -> f32 {
        0.0
    }

    /// Optional sound sources in the same coordinates as the preview camera.
    fn motorboat(&self) -> Option<Motorboat> {
        None
    }

    fn drive_sound(&self, _live: &LiveScene) -> Option<Drive> {
        None
    }

    fn exposed(&self) -> Option<ExposedObject> {
        None
    }

    /// End the current session after an update. Standalone games close their
    /// window and the editor stops Play. Both paths call `leave` before teardown.
    fn exit_requested(&self) -> bool {
        false
    }

    fn leave(&mut self, _live: &mut LiveScene) {}
}

/// Advance scene loading without streaming terrain around a separate world's camera.
///
/// # Errors
/// Returns the scene loading error if the next batch cannot be streamed.
pub fn pump_scene(
    live: &mut LiveScene,
    camera: &mut genos_scene::Camera,
    renderer: &mut genos_render::Renderer,
    preview: Option<&dyn Preview>,
) -> Result<(), String> {
    if live.loading() || preview.and_then(Preview::world).is_none() {
        live.pump(camera, renderer)?;
    }
    Ok(())
}

pub(super) fn apply_graphics(
    renderer: &mut genos_render::Renderer,
    preview: Option<&dyn Preview>,
    launch_filter: genos_load::Anisotropy,
    forced_aa: Option<genos_render::Antialias>,
) {
    renderer.set_world_layer_depth(preview.map_or(0, Preview::world_layer_depth));
    renderer.set_view_quality(
        preview.and_then(Preview::draw_distance).map(super::f32_of),
        preview.and_then(Preview::shadow_quality),
    );
    let mut settings = renderer.material_settings();
    let filter = preview
        .and_then(Preview::material_anisotropy)
        .and_then(|taps| genos_load::Anisotropy::LEVELS.into_iter().find(|v| v.taps() == taps))
        .unwrap_or(launch_filter);
    if filter != settings.anisotropy {
        settings.anisotropy = filter;
        renderer.set_material_settings(settings);
    }
    renderer.set_antialias(forced_aa.or_else(|| preview.and_then(Preview::antialias)).unwrap_or(genos_render::Antialias::Taa));
    let scope = preview.and_then(|project| {
        let scope = project.scope()?;
        if project.world().is_some() || project.screen().is_some() || project.has_overlay() || project.menu().is_some() {
            return None;
        }
        Some(scope)
    });
    renderer.set_monitor(preview.filter(|p| p.world().is_none()).and_then(Preview::monitor));
    renderer.set_native_scope(scope.is_some());
    renderer.set_scope(scope);
}

pub(super) fn draw_quads(
    renderer: &mut genos_render::Renderer,
    preview: Option<&dyn Preview>,
    viewport: [f32; 2],
) -> Result<(), String> {
    draw_layers(renderer, preview, viewport, None)
}

pub(super) fn draw_layers(
    renderer: &mut genos_render::Renderer,
    preview: Option<&dyn Preview>,
    viewport: [f32; 2],
    map: Option<&ClimateMap>,
) -> Result<(), String> {
    renderer.set_defocus(preview.map_or(0.0, Preview::defocus));
    renderer.set_atlas_panels(preview.map_or([None; 2], Preview::atlas_panels));
    renderer.set_overlay_atlas(preview.and_then(Preview::overlay_atlas))?;
    // Quads are drawn after gizmo strokes so that they cannot obscure the survey.
    let quads = map.map(|m| m.quads(viewport)).or_else(|| preview.and_then(|p| p.overlay_quads(viewport)));
    renderer.set_overlay_quads(quads.as_deref().unwrap_or_default());
    Ok(())
}

#[cfg(test)]
#[allow(dead_code, reason = "Use the scope picture fixture for the project optic")]
#[path = "../../crates/render/tests/scope_fixture/mod.rs"]
mod scope_fixture;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_zoom_changes_projection_without_drift_and_resets_on_exit() {
        struct Game(f32);
        impl Preview for Game {
            fn update(&mut self, _: &mut LiveScene, _: Controls<'_>) -> Result<View, String> {
                unreachable!()
            }

            fn camera_zoom(&self) -> f32 {
                self.0
            }
        }

        let mut camera = genos_scene::Camera::opening();
        let view = View { eye: genos_scene::Vec3::ZERO, yaw: 0., pitch: 0., hint: String::new() };
        let offset = |camera: &genos_scene::Camera| {
            genos_scene::viewport_uv(camera, 1., [1., 0., -6.]).unwrap()[0] - 0.5
        };
        view.apply_to(&mut camera, &Game(1.));
        let normal = offset(&camera);
        view.apply_to(&mut camera, &Game(2.));
        assert!((offset(&camera) - 2. * normal).abs() < 1e-5);
        apply_lens(&mut camera, Some(&Game(2.)));
        assert!((offset(&camera) - 2. * normal).abs() < 1e-5);
        apply_lens(&mut camera, None);
        assert!((offset(&camera) - normal).abs() < 1e-5);
    }

    #[test]
    fn isolated_slow_frames_do_not_accumulate_clock_drift() {
        let mut cursor = 0;
        let mut wall = 0;
        let mut simulated = 0.;
        for _ in 0..60 {
            for dt in [148, 16, 16, 16] {
                wall += dt;
                let seconds = frame_seconds(&mut cursor, wall);
                assert!(seconds <= 0.1);
                simulated += f64::from(seconds);
            }
            assert!((simulated - f64::from(u32::try_from(wall).unwrap()) / 1000.).abs() < 0.001);
        }
        assert_eq!(frame_seconds(&mut cursor, wall + 5000), 0.1);
        assert_eq!(frame_seconds(&mut cursor, wall + 5016), 0.016);
        assert_eq!(frame_seconds(&mut cursor, 1), 0.);
        assert_eq!(frame_seconds(&mut cursor, 17), 0.016);
    }

    #[test]
    fn external_actions_keep_logical_keys_pressure_and_device_input() {
        use genos_input::{Axis2d, InputCode as K};
        let mut input = InputSystem::new();
        input.connect_gamepad(0, true, "Xbox Wireless Controller");
        input.set_gamepad_stick(0, K::gamepad_left_stick, Axis2d { x: -0.25, y: 0. });
        input.set_mouse_button(K::mouse_left, true);
        input.set_key(K::key_g, true);
        let actions = [
            ExternalAction { key: K::key_w, strength: 0.375, pressed: false, down: false },
            ExternalAction { key: K::key_e, strength: 1., pressed: true, down: true },
            ExternalAction { key: K::key_q, strength: 0.75, pressed: false, down: true },
        ];
        let frame = Controls::sample(0.01, Some(&input), [0.3, -0.2])
            .configured(&[(K::key_w, K::key_u), (K::key_e, K::key_i)], [1.; 2])
            .with_controller(&[(K::key_a, Some(K::gamepad_left_stick_left))])
            .with_external_actions(&actions);
        assert_eq!(frame.movement, [-0.25, 0.375, 0.]);
        assert_eq!(frame.driving(&mut 0.), (-0.25, 0.375, 0.));
        assert_eq!(frame.look, [0.3, -0.2]);
        assert!(frame.down(K::mouse_left) && frame.pressed(K::key_g));
        assert!(frame.pressed(K::key_e) && frame.down(K::key_e));
        assert!(!frame.pressed(K::key_i) && !frame.down(K::key_w));
        assert!(!frame.pressed(K::key_q) && frame.down(K::key_q));
        assert_eq!(frame.strength(K::key_q), 0.75);
        let released = frame.with_external_actions(&[]);
        assert_eq!(released.movement, [-0.25, 0., 0.]);
        assert!(!released.down(K::key_e));
    }

    #[test]
    fn right_stick_bindings_keep_pressure_and_respect_the_right_deadzone() {
        use genos_input::{Axis2d, InputCode as K};
        let mut input = InputSystem::new();
        input.connect_gamepad(0, true, "Xbox Wireless Controller");
        let pad = [
            (K::key_w, Some(K::gamepad_right_stick_up)),
            (K::key_s, Some(K::gamepad_right_stick_down)),
            (K::key_a, Some(K::gamepad_right_stick_left)),
            (K::key_d, Some(K::gamepad_right_stick_right)),
        ];
        let keys = [(K::key_w, K::key_u)];
        for (x, y, expected) in [(-0.25, 0.5, [0., 0.5]), (0.75, -0.375, [0.75, -0.375])] {
            input.set_gamepad_stick(0, K::gamepad_right_stick, Axis2d { x, y });
            let frame = Controls::sample(0.01, Some(&input), [0.; 2])
                .configured_with_sticks(&keys, [1.; 2], [0.05, 0.3], 0.)
                .with_controller(&pad);
            assert_eq!(frame.movement, [expected[0], expected[1], 0.]);
            assert_eq!(frame.strength(K::key_w) - frame.strength(K::key_s), expected[1]);
            assert_eq!(frame.prompt(K::key_w), "RS up");
        }
        input.set_key(K::key_u, true);
        let frame = Controls::sample(0.01, Some(&input), [0.; 2])
            .configured(&keys, [1.; 2]).with_controller(&pad);
        assert_eq!(frame.strength(K::key_w), 1.);
    }

    #[test]
    #[ignore = "requires a Vulkan renderer"]
    fn project_graphics_apply_live_and_restore_the_editor_filter() -> Result<(), String> {
        use genos_load::Anisotropy;
        use genos_render::{Antialias, Renderer};

        struct Game(u32, bool);
        impl Preview for Game {
            fn update(&mut self, _: &mut LiveScene, _: Controls<'_>) -> Result<View, String> {
                unreachable!()
            }
            fn material_anisotropy(&self) -> Option<u32> {
                Some(self.0)
            }
            fn fxaa(&self) -> Option<bool> {
                Some(self.1)
            }
        }

        let mut renderer = Renderer::open_offscreen(64, 64)?;
        let mut launch = renderer.material_settings();
        launch.anisotropy = Anisotropy::X4;
        launch.mip_bias = 0.5;
        renderer.set_material_settings(launch);
        for (taps, fxaa, expected) in [(8, true, 8), (16, false, 16), (6, true, 4)] {
            let game = Game(taps, fxaa);
            apply_graphics(&mut renderer, Some(&game), launch.anisotropy, None);
            assert_eq!(renderer.material_settings().anisotropy.taps(), expected);
            assert_eq!(renderer.antialias(), if fxaa { Antialias::Fxaa } else { Antialias::Off });
        }
        apply_graphics(&mut renderer, Some(&Game(4, false)), launch.anisotropy, Some(Antialias::Fxaa));
        assert_eq!(renderer.antialias(), Antialias::Fxaa);
        apply_graphics(&mut renderer, None, launch.anisotropy, None);
        assert_eq!(renderer.material_settings(), launch);
        assert_eq!(renderer.antialias(), Antialias::Taa);
        Ok(())
    }

    #[test]
    #[ignore = "requires a Vulkan renderer"]
    fn project_scope_follows_aim_and_leaves_the_menu_and_editor_clear() -> Result<(), String> {
        use genos_render::{scope::ScopeView, Renderer};

        #[derive(Default)]
        struct Game {
            optic: Option<ScopeView>,
            studio: Option<genos_render::World>,
            menu: Option<PlayMenu>,
        }
        impl Preview for Game {
            fn update(&mut self, _: &mut LiveScene, _: Controls<'_>) -> Result<View, String> {
                unreachable!()
            }
            fn scope(&self) -> Option<ScopeView> {
                self.optic
            }
            fn world(&self) -> Option<&genos_render::World> {
                self.studio.as_ref()
            }
            fn menu(&self) -> Option<PlayMenu> {
                self.menu.clone()
            }
        }

        let mut renderer = Renderer::open_offscreen(320, 240)?;
        let filter = renderer.material_settings().anisotropy;
        let camera = genos_scene::Camera::new(0., 0., 0.);
        let chart = scope_fixture::wall_world(&camera);
        let mut applied_scope = |preview: Option<&dyn Preview>| {
            apply_graphics(&mut renderer, preview, filter, None);
            renderer.draw(&chart, &camera, false)?;
            Ok::<_, String>((renderer.scope().copied(), renderer.native_scope_active()))
        };
        let optic = scope_fixture::acog_view([0.; 3], genos_scene::ScopeSettings::default());
        let mut game = Game { optic: Some(optic), ..Game::default() };
        assert_eq!(applied_scope(Some(&game))?, (Some(optic), true));
        game.menu = Some(PlayMenu { title: "Pause".into(), status: String::new(), choices: vec![], enabled: false });
        assert_eq!(applied_scope(Some(&game))?, (None, false));
        game.menu = None;
        assert_eq!(applied_scope(Some(&game))?, (Some(optic), true));
        game.studio = Some(scope_fixture::dark_world());
        assert_eq!(applied_scope(Some(&game))?, (None, false));
        game.studio = None;
        assert_eq!(applied_scope(Some(&game))?, (Some(optic), true));
        game.optic = Some(scope_fixture::acog_view([0.004, 0., 0.015], optic.settings));
        assert_eq!(applied_scope(Some(&game))?, (game.optic, true));
        game.optic = Some(scope_fixture::acog_view([0.02, 0., 0.015], optic.settings));
        assert_eq!(applied_scope(Some(&game))?, (game.optic, false));
        game.optic = None;
        assert_eq!(applied_scope(Some(&game))?, (None, false));
        game.optic = Some(optic);
        assert_eq!(applied_scope(Some(&game))?, (Some(optic), true));
        assert_eq!(applied_scope(None)?, (None, false));
        Ok(())
    }

    #[test]
    fn captured_play_can_pass_escape_to_a_project_menu() {
        struct Game(bool);
        impl Preview for Game {
            fn update(&mut self, _: &mut LiveScene, _: Controls<'_>) -> Result<View, String> {
                unreachable!()
            }

            fn handles_escape(&self) -> bool {
                self.0
            }
        }
        let mut keys = InputSystem::new();
        keys.set_key(InputCode::key_escape, true);
        assert!(stop_captured_play(&Game(false), Some(&keys)));
        assert!(!stop_captured_play(&Game(true), Some(&keys)));
        assert!(Controls::sample(0.016, Some(&keys), [0.; 2]).pressed(InputCode::key_escape));
        keys.begin_frame();
        assert!(!stop_captured_play(&Game(false), Some(&keys)));
    }

    #[test]
    fn stick_calibration_is_local_to_the_project_frame() {
        use genos_input::{Axis2d, InputCode as K};
        let mut input = InputSystem::new();
        input.connect_gamepad(0, true, "Xbox Controller");
        input.set_gamepad_stick(0, K::gamepad_left_stick, Axis2d { x: 0.2, y: 0.05 });
        input.set_gamepad_stick(0, K::gamepad_right_stick, Axis2d { x: 0.05, y: 0.2 });
        let sample = || Controls::sample(0.1, Some(&input), [0.5, -0.5]);
        let tuned = sample().configured_with_sticks(&[], [2., 1.], [0.25, 0.], 0.5);
        assert_eq!(tuned.movement, [0.; 3]);
        assert_eq!(tuned.driving(&mut 0.).0, 0.);
        assert!((tuned.look[0] - 1.007).abs() < 0.00001);
        assert!((tuned.look[1] + 0.48).abs() < 0.00001);
        let reversed = sample().configured_with_sticks(&[], [1.; 2], [0., 0.25], 2.);
        assert_eq!(reversed.movement, [0.2, 0.05, 0.]);
        assert_eq!(reversed.look, [0.5, -0.5]);
        assert_eq!(sample().movement, [0.2, 0., 0.]);
    }

    #[test]
    fn mapped_trigger_press_tracks_threshold_crossings_and_disconnect() {
        use InputCode as K;
        let mut input = InputSystem::new();
        input.connect_gamepad(0, true, "Xbox Wireless Controller");
        let pad = [(K::key_m, Some(K::gamepad_right_trigger))];
        let sample = |i: &InputSystem| {
            let c = Controls::sample(0.01, Some(i), [0.; 2]).with_controller(&pad);
            (c.pressed(K::key_m), c.down(K::key_m), c.prompt(K::key_m))
        };
        input.set_gamepad_trigger(0, K::gamepad_right_trigger, 0.7);
        assert_eq!(sample(&input), (true, true, "RT".into()));
        input.begin_frame();
        input.set_gamepad_button(0, K::gamepad_right_trigger, true);
        assert_eq!(sample(&input), (false, true, "RT".into()));
        input.connect_gamepad(0, false, "");
        assert_eq!(sample(&input), (false, false, "M".into()));
    }

    #[test]
    fn configured_controls_keep_the_source_frame_and_joysticks_independent() {
        use InputCode as K;
        let mut input = InputSystem::new();
        input.set_key(K::key_i, true);
        input.set_key(K::key_g, true);
        let keys = [(K::key_w, K::key_g), (K::key_m, K::key_i)];
        let frame = Controls::sample(0.01, Some(&input), [0.1, 0.2]).configured(&keys, [2., -1.]);
        assert!(frame.pressed(K::key_m));
        assert_eq!(frame.look, [0.2, -0.2]);
        assert_eq!(frame.movement, [0., 1., 0.]);
        assert_eq!(frame.driving(&mut 0.).1, 1.);
        input.set_key(K::key_g, false);
        let raw = Controls::sample(0.01, Some(&input), [0.; 2]);
        assert_eq!(key_label(raw.bound_key(K::key_m)), "M");
        assert!(!raw.pressed(K::key_m));
        let frame = raw.configured(&keys, [1.; 2]);
        assert_eq!(frame.movement, [0.; 3]);
        assert_eq!(frame.driving(&mut 0.).1, 0.);
    }

    #[test]
    fn viewport_controls_distinguish_presses_from_holds_and_yield_to_text_input() {
        let mut input = InputSystem::new();
        input.set_key(InputCode::key_w, true);
        input.set_key(InputCode::key_a, true);
        let first = Controls::new(16, Some(&input), [0.25, -0.1]);
        assert!(first.pressed(InputCode::key_w));
        assert_eq!(first.movement, [-1., 1., 0.]);
        assert_eq!(first.look, [0.25, -0.1]);
        input.begin_frame();
        let held = Controls::new(500, Some(&input), [0.; 2]);
        assert!(held.down(InputCode::key_w));
        assert!(!held.pressed(InputCode::key_w));
        assert!(held.seconds <= 0.1);
        let typing = Controls::new(16, None, [0.25, -0.1]);
        assert_eq!(typing.movement, [0.; 3]);
        assert_eq!(typing.look, [0.; 2]);
        assert!(!typing.down(InputCode::key_w));
    }

    #[test]
    fn controller_drives_only_from_triggers_and_releases_on_disconnect() {
        use genos_input::{Axis2d, InputCode as K};
        let mut input = InputSystem::new();
        input.connect_gamepad(0, true, "virtual joystick");
        input.connect_gamepad(1, true, "Microsoft Xbox Series S|X Controller");
        // Linux joydev may report -32767 instead of -32768 at rest.
        input.set_gamepad_trigger(1, K::gamepad_left_trigger, 1. / 65536.);
        input.set_gamepad_trigger(1, K::gamepad_right_trigger, 1. / 65536.);
        input.set_gamepad_stick(1, K::gamepad_left_stick, Axis2d { x: -0.25, y: 0.5 });
        input.set_gamepad_stick(1, K::gamepad_right_stick, Axis2d { x: 0.5, y: -0.3 });
        input.set_gamepad_button(1, K::gamepad_face_west, true);
        let frame = Controls::new(50, Some(&input), [0.; 2]);
        let stick_look = frame.look;
        let frame = frame.configured(&[], [2., -1.]);
        assert_eq!(frame.look, stick_look);
        assert!(frame.using_gamepad() && frame.pressed(K::gamepad_face_west));
        assert_eq!(frame.movement, [-0.25, 0.5, 0.]);
        assert!(frame.look[0] > 0. && frame.look[1] < 0.);
        let mut key = 0.;
        assert_eq!(frame.driving(&mut key), (-0.25, 0., 0.));
        input.begin_frame();
        input.set_gamepad_trigger(1, K::gamepad_right_trigger, 0.625);
        let frame = Controls::new(50, Some(&input), [0.; 2]);
        assert!(!frame.pressed(K::gamepad_face_west));
        assert_eq!(frame.driving(&mut key), (-0.25, 0.625, 0.));
        assert_eq!(frame.without_throttle().driving(&mut key), (-0.25, 0., 0.));
        input.set_gamepad_button(1, K::gamepad_left_shoulder, true);
        let sample = |i: &InputSystem| Controls::new(50, Some(i), [0.; 2]).driving(&mut 0.);
        assert_eq!(sample(&input), (-0.25, -0.625, 0.));
        input.set_gamepad_trigger(1, K::gamepad_left_trigger, 0.25);
        assert_eq!(sample(&input), (-0.25, 0., 0.25));
        let coasting = Controls::new(50, Some(&input), [0.; 2]).without_throttle();
        assert_eq!(coasting.driving(&mut key), (-0.25, 0., 0.25));
        assert_eq!(
            Controls::new(50, None, [0.; 2]).driving(&mut key),
            (0., 0., 0.)
        );
        input.connect_gamepad(1, false, "");
        assert_eq!(sample(&input), (0., 0., 0.));
    }
}
