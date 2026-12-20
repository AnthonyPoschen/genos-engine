//! Project controls for an immediate preview or the editor's Play button.
use genos_input::{InputCode, InputSystem};
use genos_scene::Vec3;

pub use genos_audio::environment::{Drive, Motorboat};
pub use genos_editor_dock::{ExposedObject, ObjectExposure, PlayMenu};
pub use genos_render::{OverlayAtlas, ScreenLine, ScreenQuad, ScreenRect};
pub use genos_scene_program::LiveScene;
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

pub struct Controls<'a> {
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
    pad: Option<usize>,
}

impl<'a> Controls<'a> {
    fn new(elapsed_ms: u64, input: Option<&'a InputSystem>, look: [f32; 2]) -> Self {
        let seconds = std::time::Duration::from_millis(elapsed_ms.min(100)).as_secs_f32();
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
            seconds,
            movement: input.map_or([0.; 3], super::walk),
            look: if input.is_some() { look } else { [0.; 2] },
            menu_choice: None,
            screen: ScreenInput::default(),
            input,
            pad,
        };
        let left = controls.stick(InputCode::gamepad_left_stick);
        if controls.movement[0] == 0. && controls.movement[1] == 0. {
            controls.movement[0] = left.x;
            controls.movement[1] = left.y;
        }
        let right = controls.stick(InputCode::gamepad_right_stick);
        controls.look[0] += right.x * 2.8 * seconds;
        controls.look[1] += right.y * 2.0 * seconds;
        controls
    }

    fn stick(&self, key: InputCode) -> genos_input::Axis2d {
        self.pad
            .zip(self.input)
            .and_then(|(slot, input)| input.gamepads[slot].axis2d(key))
            .unwrap_or_default()
    }

    #[must_use]
    pub fn using_gamepad(&self) -> bool {
        self.pad
            .zip(self.input)
            .is_some_and(|(slot, input)| input.gamepads[slot].view.id == input.active_id())
    }

    #[must_use]
    pub fn pressed(&self, key: InputCode) -> bool {
        self.input.is_some_and(|input| {
            input.keyboard.pressed(key)
                || self
                    .pad
                    .is_some_and(|slot| input.gamepads[slot].pressed(key))
        })
    }

    #[must_use]
    pub fn down(&self, key: InputCode) -> bool {
        self.input.is_some_and(|input| {
            input.keyboard.down(key) || self.pad.is_some_and(|slot| input.gamepads[slot].down(key))
        })
    }

    pub(super) fn driving(&self, previous_key: &mut f32) -> (f32, f32, f32) {
        use InputCode as K;
        let Some(input) = self.input else {
            *previous_key = 0.;
            return (0., 0., 0.);
        };
        *previous_key = super::vehicle_steering(input, *previous_key);
        let mut steer = *previous_key;
        let mut throttle = super::walk(input)[1];
        let mut brake = if self.down(K::key_space) { 1_f32 } else { 0. };
        if let Some(slot) = self.pad {
            let pad = &input.gamepads[slot];
            let pedal = |value: f32| if value <= 0.01 { 0. } else { value };
            if steer == 0. {
                steer = self.stick(K::gamepad_left_stick).x;
            }
            if throttle == 0. {
                throttle = if pad.down(K::gamepad_left_shoulder) {
                    -pedal(pad.right_trigger)
                } else {
                    pedal(pad.right_trigger)
                };
            }
            brake = brake.max(pedal(pad.left_trigger));
        }
        (steer, if brake > 0. { 0. } else { throttle }, brake)
    }
}

pub(super) fn mouse_look([dx, dy]: [f32; 2]) -> [f32; 2] {
    [dx * 0.008, -dy * 0.008]
}

fn stop_captured_play(project: &dyn Preview, input: Option<&InputSystem>) -> bool {
    input.is_some_and(|i| i.keyboard.pressed(InputCode::key_escape)) && !project.handles_escape()
}

impl super::Rig {
    pub(super) fn captures_mouse(&self) -> bool {
        self.preview.as_ref().is_some_and(|p| {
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
                self.preview = Some((play.open)(&mut self.live)?);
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
        let elapsed = now_ms.saturating_sub(self.preview_ms);
        self.preview_ms = now_ms;
        let look = if captured {
            mouse_look(self.motion.unwrap_or_default())
        } else if project.menu().is_some() {
            self.editor.cancel_play_look();
            [0.; 2]
        } else {
            self.editor.play_look()
        };
        let mut controls = Controls::new(elapsed, input, look);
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

pub trait Preview {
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

    fn menu(&self) -> Option<PlayMenu> {
        None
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

pub(super) fn draw_quads(
    renderer: &mut genos_render::Renderer,
    preview: Option<&dyn Preview>,
    viewport: [f32; 2],
) -> Result<(), String> {
    renderer.set_defocus(preview.map_or(0.0, Preview::defocus));
    renderer.set_overlay_atlas(preview.and_then(Preview::overlay_atlas))?;
    let quads = preview.and_then(|p| p.overlay_quads(viewport));
    renderer.set_overlay_quads(quads.as_deref().unwrap_or_default());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
        input.set_gamepad_button(1, K::gamepad_left_shoulder, true);
        let sample = |i: &InputSystem| Controls::new(50, Some(i), [0.; 2]).driving(&mut 0.);
        assert_eq!(sample(&input), (-0.25, -0.625, 0.));
        input.set_gamepad_trigger(1, K::gamepad_left_trigger, 0.25);
        assert_eq!(sample(&input), (-0.25, 0., 0.25));
        assert_eq!(
            Controls::new(50, None, [0.; 2]).driving(&mut key),
            (0., 0., 0.)
        );
        input.connect_gamepad(1, false, "");
        assert_eq!(sample(&input), (0., 0., 0.));
    }
}
