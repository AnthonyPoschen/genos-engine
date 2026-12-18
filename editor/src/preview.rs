//! Project controls for an immediate preview or the editor's Play button.
use genos_input::{InputCode, InputSystem};
use genos_scene::Vec3;

pub use genos_audio::environment::{Drive, Motorboat};
pub use genos_editor_dock::{ExposedObject, ObjectExposure, PlayMenu};
pub use genos_scene_program::LiveScene;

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

pub struct Controls<'a> {
    /// Elapsed time, capped so a hitch cannot advance a whole journey.
    pub seconds: f32,
    /// Right, forward and up. Opposing inputs cancel.
    pub movement: [f32; 3],
    /// Right and up in radians since the last frame of a viewport right drag.
    pub look: [f32; 2],
    /// Zero-based item clicked in the project menu this frame.
    pub menu_choice: Option<usize>,
    input: Option<&'a InputSystem>,
}

impl<'a> Controls<'a> {
    fn new(elapsed_ms: u64, input: Option<&'a InputSystem>, look: [f32; 2]) -> Self {
        Self {
            seconds: std::time::Duration::from_millis(elapsed_ms.min(100)).as_secs_f32(),
            movement: input.map_or([0.; 3], super::walk),
            look: if input.is_some() { look } else { [0.; 2] },
            menu_choice: None,
            input,
        }
    }

    #[must_use]
    pub fn pressed(&self, key: InputCode) -> bool {
        self.input.is_some_and(|input| input.keyboard.pressed(key))
    }

    #[must_use]
    pub fn down(&self, key: InputCode) -> bool {
        self.input.is_some_and(|input| input.keyboard.down(key))
    }
}

impl super::Rig {
    pub(super) fn leave_preview(&mut self) {
        if let Some(mut project) = self.preview.take() {
            project.leave(&mut self.live);
            self.editor.show_preview(None);
        }
    }

    pub(super) fn step_preview(&mut self, now_ms: u64, input: Option<&InputSystem>) -> Result<(), String> {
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
        let Some(project) = &mut self.preview else {
            return Ok(());
        };
        let elapsed = now_ms.saturating_sub(self.preview_ms);
        self.preview_ms = now_ms;
        let mut controls = Controls::new(elapsed, input, self.editor.play_look());
        controls.menu_choice = self.editor.take_play_choice();
        if self.play.is_none() && controls.pressed(InputCode::key_escape) {
            self.leave_preview();
        } else if !self.live.loading() {
            let view = project.update(&mut self.live, controls)?;
            self.editor.look_from(view.eye, view.yaw, view.pitch);
            self.editor.show_preview(Some(view.hint));
            self.editor.show_play_menu(project.menu());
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

    fn menu(&self) -> Option<PlayMenu> {
        None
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

    fn leave(&mut self, _live: &mut LiveScene) {}
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
