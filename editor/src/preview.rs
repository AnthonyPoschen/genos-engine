//! Project controls for the editor's opening terrain scene.
use genos_input::{InputCode, InputSystem};
use genos_scene::Vec3;

pub use genos_audio::environment::Motorboat;
pub use genos_editor_dock::{ExposedObject, ObjectExposure};
pub use genos_scene_program::LiveScene;

pub type OpenPreview = fn(&mut LiveScene) -> Result<Box<dyn Preview>, String>;

pub struct Controls<'a> {
    /// Elapsed time, capped so a hitch cannot advance a whole journey.
    pub seconds: f32,
    /// Right, forward and up. Opposing inputs cancel.
    pub movement: [f32; 3],
    input: Option<&'a InputSystem>,
}

impl<'a> Controls<'a> {
    pub(super) fn new(elapsed_ms: u64, input: Option<&'a InputSystem>) -> Self {
        Self {
            seconds: std::time::Duration::from_millis(elapsed_ms.min(100)).as_secs_f32(),
            movement: input.map_or([0.; 3], super::walk),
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

    /// Optional sound sources in the same coordinates as the preview camera.
    fn motorboat(&self) -> Option<Motorboat> {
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
        let first = Controls::new(16, Some(&input));
        assert!(first.pressed(InputCode::key_w));
        assert_eq!(first.movement, [-1., 1., 0.]);
        input.begin_frame();
        let held = Controls::new(500, Some(&input));
        assert!(held.down(InputCode::key_w));
        assert!(!held.pressed(InputCode::key_w));
        assert!(held.seconds <= 0.1);
        let typing = Controls::new(16, None);
        assert_eq!(typing.movement, [0.; 3]);
        assert!(!typing.down(InputCode::key_w));
    }
}
