//! Heat-haze settings. The pass warps `scene_lin` from world-space sources.
//!
//! Empty source lists skip the pass, so an existing picture stays unchanged.
//! `enabled` defaults on. A game writes sources; this value only scales them.

use std::fmt::Write as _;

use crate::EngineSettings;

/// Live heat-haze knobs on [`crate::Scene`].
#[derive(Clone, Debug, PartialEq)]
pub struct HeatSettings {
    /// Off skips the distortion pass.
    pub enabled: bool,
    /// Multiplies every source strength. Zero skips the pass.
    pub strength: f32,
    /// Tint pixels the cone covers. The warp still runs.
    pub debug: bool,
}

impl Default for HeatSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            strength: 1.0,
            debug: false,
        }
    }
}

impl HeatSettings {
    /// One line per key.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "enabled={}", on_off(self.enabled));
        let _ = writeln!(out, "strength={}", num(self.strength));
        let _ = writeln!(out, "debug={}", on_off(self.debug));
        out
    }

    /// Parse the text form. Unknown keys fail.
    ///
    /// # Errors
    ///
    /// Returns an error on a bad line, an unknown key, or a value that does not match.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut settings = Self::default();
        for raw in text.split(['\n', ';']) {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("use key=value, got {line}"));
            };
            settings.set_key(key.trim(), value.trim())?;
        }
        Ok(settings)
    }

    /// Overlay one key.
    ///
    /// # Errors
    ///
    /// Returns an error on an unknown key or a value that does not match.
    pub fn set_key(&mut self, key: &str, value: &str) -> Result<(), String> {
        match key.trim() {
            "enabled" => self.enabled = parse_on(value)?,
            "strength" => self.strength = parse_f32("strength", value)?.max(0.0),
            "debug" => self.debug = parse_on(value)?,
            _ => return Err(format!("unknown heat setting {key}")),
        }
        Ok(())
    }

    /// The pass runs when it is on and the global strength is above zero.
    #[must_use]
    pub fn dispatches(&self) -> bool {
        self.enabled && self.strength > 0.0
    }
}

impl EngineSettings for HeatSettings {
    fn to_text(&self) -> String {
        Self::to_text(self)
    }

    fn parse(text: &str) -> Result<Self, String> {
        Self::parse(text)
    }

    fn set_key(&mut self, key: &str, value: &str) -> Result<(), String> {
        Self::set_key(self, key, value)
    }
}

fn on_off(value: bool) -> &'static str {
    if value {
        "on"
    } else {
        "off"
    }
}

fn num(value: f32) -> String {
    let mut text = format!("{value:.6}");
    while text.contains('.') && text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text.is_empty() || text == "-" {
        "0".to_string()
    } else {
        text
    }
}

fn parse_on(value: &str) -> Result<bool, String> {
    match value.trim() {
        "on" | "true" | "1" => Ok(true),
        "off" | "false" | "0" => Ok(false),
        _ => Err(format!("expected on or off, got {value}")),
    }
}

fn parse_f32(key: &str, value: &str) -> Result<f32, String> {
    let parsed = value
        .parse::<f32>()
        .map_err(|_| format!("{key} is a number, got {value}"))?;
    if parsed.is_finite() {
        Ok(parsed)
    } else {
        Err(format!("{key} is a number, got {value}"))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a test aborts when a fixture fails")]
mod tests {
    use super::*;

    #[test]
    fn text_round_trips_and_zero_strength_skips_the_pass() {
        let mut settings = HeatSettings::default();
        assert!(settings.dispatches());
        settings.set_key("strength", "0").unwrap();
        assert!(!settings.dispatches());
        settings.set_key("enabled", "off").unwrap();
        settings.set_key("debug", "on").unwrap();
        let parsed = HeatSettings::parse(&settings.to_text()).unwrap();
        assert_eq!(parsed, settings);
        assert!(HeatSettings::parse("enabled=maybe").is_err());
    }
}
