//! Live tunables for the gizmo session.
//!
//! The three surfaces from the settings principles: this struct, the
//! `editor_gizmo_settings` command, and `--set` on `debug/gizmos`. It is not
//! a field of `Scene` yet, so it does not collide with the editor session
//! that restores `Scene` keys.

use genos_json::{self, Value};

#[derive(Clone, Debug)]
pub struct GizmoSettings {
    pub handle_px: f32,
    pub pick_px: f32,
    pub snap_translation: f32,
    pub snap_rotation_deg: f32,
    pub snap_scale: f32,
    pub snap_scalar: f32,
    /// True draws the x-ray stroke list. False marks the triangles for a
    /// depth test. The stroke list is still produced either way.
    pub xray: bool,
}

impl Default for GizmoSettings {
    fn default() -> Self {
        Self {
            handle_px: 80.0,
            pick_px: 10.0,
            snap_translation: 0.0,
            snap_rotation_deg: 0.0,
            snap_scale: 0.0,
            snap_scalar: 0.0,
            xray: true,
        }
    }
}

impl GizmoSettings {
    #[must_use]
    pub fn to_text(&self) -> String {
        format!(
            "handle_px={}\npick_px={}\nsnap_translation={}\nsnap_rotation_deg={}\nsnap_scale={}\nsnap_scalar={}\nxray={}\n",
            self.handle_px,
            self.pick_px,
            self.snap_translation,
            self.snap_rotation_deg,
            self.snap_scale,
            self.snap_scalar,
            if self.xray { "on" } else { "off" }
        )
    }

    /// Replace every key. Unknown keys fail.
    ///
    /// # Errors
    ///
    /// A line is not `key=value`, or a value does not parse.
    pub fn parse(&mut self, text: &str) -> Result<(), String> {
        let mut next = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("gizmo setting {line} needs key=value"));
            };
            next.set_key(key.trim(), value.trim())?;
        }
        *self = next;
        Ok(())
    }

    /// Overlay one key.
    ///
    /// # Errors
    ///
    /// The key is unknown or the value does not parse.
    pub fn set_key(&mut self, key: &str, value: &str) -> Result<(), String> {
        match key {
            "handle_px" => self.handle_px = positive(key, value)?,
            "pick_px" => self.pick_px = positive(key, value)?,
            "snap_translation" => self.snap_translation = non_negative(key, value)?,
            "snap_rotation_deg" => self.snap_rotation_deg = non_negative(key, value)?,
            "snap_scale" => self.snap_scale = non_negative(key, value)?,
            "snap_scalar" => self.snap_scalar = non_negative(key, value)?,
            "xray" => {
                self.xray = match value {
                    "on" | "true" | "1" => true,
                    "off" | "false" | "0" => false,
                    _ => return Err(format!("xray is on or off, got {value}")),
                }
            }
            _ => return Err(format!("unknown gizmo setting {key}")),
        }
        Ok(())
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        genos_json::object([
            ("handle_px", num(self.handle_px)),
            ("pick_px", num(self.pick_px)),
            ("snap_translation", num(self.snap_translation)),
            ("snap_rotation_deg", num(self.snap_rotation_deg)),
            ("snap_scale", num(self.snap_scale)),
            ("snap_scalar", num(self.snap_scalar)),
            ("xray", genos_json::bool(self.xray)),
            ("text", genos_json::string(self.to_text())),
        ])
    }
}

fn positive(key: &str, value: &str) -> Result<f32, String> {
    let number = non_negative(key, value)?;
    if number < 1.0 {
        return Err(format!("{key} is at least 1, got {value}"));
    }
    Ok(number)
}

fn non_negative(key: &str, value: &str) -> Result<f32, String> {
    let number = value
        .parse::<f32>()
        .map_err(|_| format!("{key} needs a number, got {value}"))?;
    if !number.is_finite() || number < 0.0 {
        return Err(format!("{key} is zero or more, got {value}"));
    }
    Ok(number)
}

fn num(value: f32) -> Value {
    genos_json::float(f64::from(value))
}
