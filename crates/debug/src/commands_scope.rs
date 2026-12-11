//! The weapon optic commands' catalogue entries (`docs/systems/scopes.md`).

use super::{spec, CommandSpec};

/// The weapon optic settings (`docs/systems/scopes.md`).
pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "get_scope_settings",
            "The weapon optic settings (text form): enabled, quality (low: bicubic lens; high: bicubic, colour fringe and the lens history), temporal and parallax (on/off), distortion and fringe (0 to 2), exit_pupil (on/off), reticle_brightness, periphery, dirt and coating (0 to 1); and view, what the renderer draws while the eye looks through an optic (kind, magnification, base_tan, render_tan (the 1x tangent: the lens magnifies the frame), lens_eye_m, reticle_tan, lens_push_bytes, lens_history, render_targets 0). docs/systems/scopes.md.",
        ),
        spec(
            "set_scope_settings",
            "Partial weapon optic update. Keys are enabled, quality, temporal, parallax, distortion, fringe, exit_pupil, reticle_brightness, periphery, dirt, coating. A text field overlays key=value lines. Writes the scene. genos-editor --scope KEY=VALUE sets the same value at launch.",
        ),
    ]
}

