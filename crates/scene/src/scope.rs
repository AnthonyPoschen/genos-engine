//! Weapon optic settings (`docs/systems/scopes.md`).
//!
//! One value on `Scene`: a game, MCP (`get_scope_settings`,
//! `set_scope_settings`) and the debug menu read and write it through
//! [`EngineSettings`]. The optic's own data (magnification, eye relief,
//! reticle) is in the weapon's `.weapon` document, not here.

use crate::EngineSettings;

/// How the lens reconstructs the magnified image (ADR 0052).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeQuality {
    /// A bicubic (Catmull-Rom) sample of the 1x frame per lens pixel, and no
    /// colour fringe. No history. The GTX 1060 tier.
    Low,
    /// The bicubic sample, a colour fringe, and (with `temporal`) a lens
    /// history that adds jittered frames while the view is steady.
    High,
}

impl ScopeQuality {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::High => "high",
        }
    }

    /// `low` or `high`.
    ///
    /// # Errors
    /// Any other word.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "low" => Ok(Self::Low),
            "high" => Ok(Self::High),
            _ => Err(format!("quality is low or high, got {value}")),
        }
    }
}

/// The lens effects a person or a game can turn.
#[derive(Clone, Copy, Debug, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "each switch is its own settings key and debug-menu knob")]
pub struct ScopeSettings {
    /// Off: no lens is drawn; the optic is its mesh.
    pub enabled: bool,
    pub quality: ScopeQuality,
    /// At high quality: jitter the frame by a sub-pixel step and add the
    /// frames into a lens history while the view is steady.
    pub temporal: bool,
    /// The reticle's parallax against a target away from the optic's
    /// parallax-free distance, from the eye's offset and the depth.
    pub parallax: bool,
    /// Scale of the optic's own edge distortion, 0 to 2.
    pub distortion: f32,
    /// Scale of the colour fringe at the lens edge, 0 to 2.
    pub fringe: f32,
    /// The exit pupil: the scope shadow when the eye is off the axis or not at
    /// the eye relief.
    pub exit_pupil: bool,
    /// The illuminated reticle's brightness, 0 (etched black only) to 1.
    pub reticle_brightness: f32,
    /// How much the world outside the eyepiece is dimmed (and, at high
    /// quality, blurred), 0 to 1. The world there is 1x; 0 shows it as it is.
    pub periphery: f32,
    /// Dirt on the glass: a faint haze in patches, 0 to 1.
    pub dirt: f32,
    /// The coating's coloured reflection at the glass edge, 0 to 1.
    pub coating: f32,
}

impl Default for ScopeSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            quality: ScopeQuality::High,
            temporal: true,
            parallax: true,
            distortion: 1.0,
            fringe: 1.0,
            exit_pupil: true,
            reticle_brightness: 0.7,
            periphery: 0.0,
            dirt: 0.3,
            coating: 0.5,
        }
    }
}

const KEYS: [&str; 11] =
    ["enabled", "quality", "temporal", "parallax", "distortion", "fringe", "exit_pupil", "reticle_brightness", "periphery", "dirt", "coating"];

fn on_off(value: bool) -> &'static str {
    if value {
        "on"
    } else {
        "off"
    }
}

fn switch(key: &str, value: &str) -> Result<bool, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Ok(true),
        "0" | "false" | "off" | "no" => Ok(false),
        _ => Err(format!("{key} is on or off, got {value}")),
    }
}

fn ranged(key: &str, value: &str, most: f32) -> Result<f32, String> {
    let v: f32 = value.trim().parse().map_err(|_| format!("{key} needs a number, got {value}"))?;
    if !v.is_finite() || !(0.0..=most).contains(&v) {
        return Err(format!("{key} is 0 to {most}, got {value}"));
    }
    Ok(v)
}

impl ScopeSettings {
    /// The key names, in `to_text` order.
    #[must_use]
    pub fn keys() -> &'static [&'static str] {
        &KEYS
    }

    /// `key=value` lines, every key.
    #[must_use]
    pub fn to_text(&self) -> String {
        format!(
            "enabled={}\nquality={}\ntemporal={}\nparallax={}\ndistortion={:?}\nfringe={:?}\nexit_pupil={}\nreticle_brightness={:?}\nperiphery={:?}\ndirt={:?}\ncoating={:?}\n",
            on_off(self.enabled),
            self.quality.name(),
            on_off(self.temporal),
            on_off(self.parallax),
            self.distortion,
            self.fringe,
            on_off(self.exit_pupil),
            self.reticle_brightness,
            self.periphery,
            self.dirt,
            self.coating
        )
    }

    /// The defaults with each `key=value` line of `text` set.
    ///
    /// # Errors
    /// A line with no `=`, an unknown key, or a value out of range.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut out = Self::default();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let (key, value) = line.split_once('=').ok_or_else(|| format!("scope line needs key=value, got {line}"))?;
            out.set_key(key.trim(), value)?;
        }
        Ok(out)
    }

    /// Set one key.
    ///
    /// # Errors
    /// An unknown key or a value out of range.
    pub fn set_key(&mut self, key: &str, value: &str) -> Result<(), String> {
        match key {
            "enabled" => self.enabled = switch(key, value)?,
            "quality" => self.quality = ScopeQuality::parse(value)?,
            "temporal" => self.temporal = switch(key, value)?,
            "parallax" => self.parallax = switch(key, value)?,
            "distortion" => self.distortion = ranged(key, value, 2.0)?,
            "fringe" => self.fringe = ranged(key, value, 2.0)?,
            "exit_pupil" => self.exit_pupil = switch(key, value)?,
            "reticle_brightness" => self.reticle_brightness = ranged(key, value, 1.0)?,
            "periphery" => self.periphery = ranged(key, value, 1.0)?,
            "dirt" => self.dirt = ranged(key, value, 1.0)?,
            "coating" => self.coating = ranged(key, value, 1.0)?,
            _ => return Err(format!("no scope setting {key}; keys are {}", KEYS.join(", "))),
        }
        Ok(())
    }
}

impl EngineSettings for ScopeSettings {
    fn to_text(&self) -> String {
        ScopeSettings::to_text(self)
    }

    fn parse(text: &str) -> Result<Self, String> {
        ScopeSettings::parse(text)
    }

    fn set_key(&mut self, key: &str, value: &str) -> Result<(), String> {
        ScopeSettings::set_key(self, key, value)
    }
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]
mod tests {
    use super::*;

    #[test]
    fn the_text_form_round_trips_and_a_bad_value_is_refused() {
        let mut s = ScopeSettings::default();
        s.set_key("quality", "low").expect("valid");
        s.set_key("periphery", "0.25").expect("valid");
        s.set_key("exit_pupil", "off").expect("valid");
        s.set_key("temporal", "off").expect("valid");
        s.set_key("dirt", "0.5").expect("valid");
        let back = ScopeSettings::parse(&s.to_text()).expect("valid");
        assert_eq!(back, s);
        assert!(s.set_key("distortion", "3").is_err());
        assert!(s.set_key("zoom", "4").is_err());
    }
}
