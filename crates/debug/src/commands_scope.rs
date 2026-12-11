//! The weapon optic commands' catalogue entries (`docs/systems/scopes.md`).

use super::{spec, CommandSpec};

/// The weapon optic settings (`docs/systems/scopes.md`).
pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "get_scope_settings",
            "The weapon optic settings (text form): enabled, quality (low or high), distortion and fringe (0 to 2), exit_pupil (on/off), reticle_brightness and periphery (0 to 1); and view, what the renderer draws while the eye looks through an optic (kind, magnification, base_tan, render_tan, lens_eye_m, reticle_tan, lens_push_bytes, render_targets 0). docs/systems/scopes.md.",
        ),
        spec(
            "set_scope_settings",
            "Partial weapon optic update. Keys are enabled, quality, distortion, fringe, exit_pupil, reticle_brightness, periphery. A text field overlays key=value lines. Writes the scene. genos-editor --scope KEY=VALUE sets the same value at launch.",
        ),
    ]
}

