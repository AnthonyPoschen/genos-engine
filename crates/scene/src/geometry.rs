//! Virtualized geometry settings (`docs/plans/nanite-virtualized-geometry-plan.md`).
//!
//! One value on [`crate::Scene`]: a game, MCP (`get_geometry_settings`,
//! `set_geometry_settings`) and the debug menu read and write it through
//! [`crate::EngineSettings`].

/// Rasterization path for virtualized geometry clusters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RasterPath {
    /// Split clusters automatically between hardware and software rasterizers
    /// using [`GeometrySettings::sw_raster_tri_px`].
    #[default]
    Auto,
    /// Hardware rasterization via indirect draw calls.
    Indirect,
    /// Hardware rasterization via mesh shaders when supported.
    Mesh,
    /// Software compute rasterization for all clusters.
    Software,
}

impl RasterPath {
    /// Text form of this raster path.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Indirect => "indirect",
            Self::Mesh => "mesh",
            Self::Software => "software",
        }
    }

    /// Parse `auto`, `indirect`, `mesh`, or `software`.
    ///
    /// # Errors
    ///
    /// Returns an error when `value` is not one of the four raster paths.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "indirect" => Ok(Self::Indirect),
            "mesh" => Ok(Self::Mesh),
            "software" => Ok(Self::Software),
            _ => Err(format!(
                "raster_path is auto, indirect, mesh, or software, got {value}"
            )),
        }
    }
}

/// Quality tier for virtualized geometry budgets and screen-space error.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GeometryPreset {
    /// 2.0 px error target, 128 MiB cluster pool, 262,144 instances.
    Low,
    /// 1.25 px error target, 256 MiB cluster pool, 524,288 instances.
    Medium,
    /// 1.0 px error target, 512 MiB cluster pool, 1,048,576 instances.
    #[default]
    High,
}

impl GeometryPreset {
    /// Text form of this preset.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    /// Parse `low`, `medium`, or `high`.
    ///
    /// # Errors
    ///
    /// Returns an error when `value` is not one of the three presets.
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "low" => Ok(Self::Low),
            "medium" | "med" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            _ => Err(format!("preset is low, medium, or high, got {value}")),
        }
    }
}

/// Virtualized geometry knobs on [`crate::Scene`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeometrySettings {
    /// Screen-space geometric error threshold in pixels (Low 2.0, Medium 1.25, High 1.0).
    pub lod_error_px: f32,
    /// Additive LOD bias applied to projected error (0.0 by default).
    pub lod_bias: f32,
    /// Hierarchical-Z occlusion culling (on by default).
    pub hiz: bool,
    /// Cluster DAG LOD selection (on by default).
    pub cluster_lod: bool,
    /// Maximum resident cluster pool size in MiB (Low 128, Medium 256, High 512).
    pub max_resident_cluster_mb: u32,
    /// Hardware/software rasterization path selection.
    pub raster_path: RasterPath,
    /// Pixel-area threshold for the hardware vs. software rasterizer split.
    pub sw_raster_tri_px: f32,
    /// Per-frame streaming upload ceiling in MiB.
    pub stream_upload_budget_mb: u32,
    /// Maximum GPU-scene instance capacity (Low 262,144, Medium 524,288, High 1,048,576).
    pub max_instances: u32,
}

impl Default for GeometrySettings {
    fn default() -> Self {
        Self::preset(GeometryPreset::High)
    }
}

const KEYS: [&str; 9] = [
    "lod_error_px",
    "lod_bias",
    "hiz",
    "cluster_lod",
    "max_resident_cluster_mb",
    "raster_path",
    "sw_raster_tri_px",
    "stream_upload_budget_mb",
    "max_instances",
];

fn on_off(value: bool) -> &'static str {
    if value {
        "on"
    } else {
        "off"
    }
}

fn parse_switch(key: &str, value: &str) -> Result<bool, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Ok(true),
        "0" | "false" | "off" | "no" => Ok(false),
        _ => Err(format!("{key} is on or off, got {value}")),
    }
}

fn parse_finite_f32(key: &str, value: &str) -> Result<f32, String> {
    let parsed: f32 = value
        .trim()
        .parse()
        .map_err(|_| format!("{key} needs a number, got {value}"))?;
    if !parsed.is_finite() {
        return Err(format!("{key} must be finite, got {value}"));
    }
    Ok(parsed)
}

fn parse_positive_f32(key: &str, value: &str) -> Result<f32, String> {
    let parsed = parse_finite_f32(key, value)?;
    if parsed <= 0.0 {
        return Err(format!("{key} must be greater than 0, got {value}"));
    }
    Ok(parsed)
}

fn parse_non_negative_f32(key: &str, value: &str) -> Result<f32, String> {
    let parsed = parse_finite_f32(key, value)?;
    if parsed < 0.0 {
        return Err(format!("{key} must be 0 or greater, got {value}"));
    }
    Ok(parsed)
}

fn parse_positive_u32(key: &str, value: &str) -> Result<u32, String> {
    let parsed: u32 = value
        .trim()
        .parse()
        .map_err(|_| format!("{key} needs a whole number, got {value}"))?;
    if parsed == 0 {
        return Err(format!("{key} must be greater than 0, got {value}"));
    }
    Ok(parsed)
}

impl GeometrySettings {
    /// Build settings for a quality preset.
    #[must_use]
    pub const fn preset(preset: GeometryPreset) -> Self {
        let (lod_error_px, max_resident_cluster_mb, max_instances) = match preset {
            GeometryPreset::Low => (2.0, 128, 262_144),
            GeometryPreset::Medium => (1.25, 256, 524_288),
            GeometryPreset::High => (1.0, 512, 1_048_576),
        };
        Self {
            lod_error_px,
            lod_bias: 0.0,
            hiz: true,
            cluster_lod: true,
            max_resident_cluster_mb,
            raster_path: RasterPath::Auto,
            sw_raster_tri_px: 32.0,
            stream_upload_budget_mb: 16,
            max_instances,
        }
    }

    /// The key names, in `to_text` order.
    #[must_use]
    pub const fn keys() -> &'static [&'static str] {
        &KEYS
    }

    /// `key=value` lines, every key.
    #[must_use]
    pub fn to_text(&self) -> String {
        format!(
            "lod_error_px={:?}\nlod_bias={:?}\nhiz={}\ncluster_lod={}\nmax_resident_cluster_mb={}\nraster_path={}\nsw_raster_tri_px={:?}\nstream_upload_budget_mb={}\nmax_instances={}\n",
            self.lod_error_px,
            self.lod_bias,
            on_off(self.hiz),
            on_off(self.cluster_lod),
            self.max_resident_cluster_mb,
            self.raster_path.as_str(),
            self.sw_raster_tri_px,
            self.stream_upload_budget_mb,
            self.max_instances,
        )
    }

    /// Defaults with each `key=value` line of `text` overlaid.
    ///
    /// # Errors
    ///
    /// Returns an error on a line without `=`, an unknown key, or an invalid value.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut out = Self::default();
        for raw in text.split(['\n', ';']) {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| format!("geometry line needs key=value, got {line}"))?;
            out.set_key(key.trim(), value)?;
        }
        Ok(out)
    }

    /// Set one key.
    ///
    /// # Errors
    ///
    /// Returns an error on an unknown key or an invalid value.
    pub fn set_key(&mut self, key: &str, value: &str) -> Result<(), String> {
        match key.trim() {
            "preset" => *self = Self::preset(GeometryPreset::parse(value)?),
            "lod_error_px" => self.lod_error_px = parse_positive_f32("lod_error_px", value)?,
            "lod_bias" => self.lod_bias = parse_finite_f32("lod_bias", value)?,
            "hiz" => self.hiz = parse_switch("hiz", value)?,
            "cluster_lod" => self.cluster_lod = parse_switch("cluster_lod", value)?,
            "max_resident_cluster_mb" => {
                self.max_resident_cluster_mb =
                    parse_positive_u32("max_resident_cluster_mb", value)?;
            }
            "raster_path" => self.raster_path = RasterPath::parse(value)?,
            "sw_raster_tri_px" => {
                self.sw_raster_tri_px = parse_non_negative_f32("sw_raster_tri_px", value)?;
            }
            "stream_upload_budget_mb" => {
                self.stream_upload_budget_mb =
                    parse_positive_u32("stream_upload_budget_mb", value)?;
            }
            "max_instances" => self.max_instances = parse_positive_u32("max_instances", value)?,
            other => {
                return Err(format!(
                    "no geometry setting {other}; keys are {}",
                    KEYS.join(", ")
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]
mod tests {
    use super::*;
    use crate::EngineSettings;

    #[test]
    fn presets_match_documented_budgets() {
        let low = GeometrySettings::preset(GeometryPreset::Low);
        assert_eq!(low.lod_error_px, 2.0);
        assert_eq!(low.lod_bias, 0.0);
        assert!(low.hiz);
        assert!(low.cluster_lod);
        assert_eq!(low.max_resident_cluster_mb, 128);
        assert_eq!(low.raster_path, RasterPath::Auto);
        assert_eq!(low.sw_raster_tri_px, 32.0);
        assert_eq!(low.stream_upload_budget_mb, 16);
        assert_eq!(low.max_instances, 262_144);

        let medium = GeometrySettings::preset(GeometryPreset::Medium);
        assert_eq!(medium.lod_error_px, 1.25);
        assert_eq!(medium.max_resident_cluster_mb, 256);
        assert_eq!(medium.max_instances, 524_288);

        let high = GeometrySettings::preset(GeometryPreset::High);
        assert_eq!(high.lod_error_px, 1.0);
        assert_eq!(high.max_resident_cluster_mb, 512);
        assert_eq!(high.max_instances, 1_048_576);
        assert_eq!(GeometrySettings::default(), high);
    }

    #[test]
    fn text_form_round_trips_all_keys() {
        let mut settings = GeometrySettings::preset(GeometryPreset::Medium);
        settings.set_key("lod_error_px", "1.5").expect("lod_error_px");
        settings.set_key("lod_bias", "-0.25").expect("lod_bias");
        settings.set_key("hiz", "off").expect("hiz");
        settings.set_key("cluster_lod", "false").expect("cluster_lod");
        settings
            .set_key("max_resident_cluster_mb", "384")
            .expect("max_resident_cluster_mb");
        settings.set_key("raster_path", "software").expect("raster_path");
        settings
            .set_key("sw_raster_tri_px", "16.5")
            .expect("sw_raster_tri_px");
        settings
            .set_key("stream_upload_budget_mb", "32")
            .expect("stream_upload_budget_mb");
        settings
            .set_key("max_instances", "750000")
            .expect("max_instances");

        let text = EngineSettings::to_text(&settings);
        let parsed = <GeometrySettings as EngineSettings>::parse(&text).expect("round-trip");
        assert_eq!(parsed, settings);
    }

    #[test]
    fn raster_path_and_preset_parse_all_variants() {
        for path in [
            RasterPath::Auto,
            RasterPath::Indirect,
            RasterPath::Mesh,
            RasterPath::Software,
        ] {
            assert_eq!(RasterPath::parse(path.as_str()).expect("raster path"), path);
        }
        assert!(RasterPath::parse("ray").is_err());

        for preset in [
            GeometryPreset::Low,
            GeometryPreset::Medium,
            GeometryPreset::High,
        ] {
            assert_eq!(
                GeometryPreset::parse(preset.as_str()).expect("preset"),
                preset
            );
        }
        assert!(GeometryPreset::parse("ultra").is_err());
    }

    #[test]
    fn set_key_rejects_invalid_and_unknown_values() {
        let mut s = GeometrySettings::default();
        assert!(s.set_key("lod_error_px", "0").is_err());
        assert!(s.set_key("lod_error_px", "-1.0").is_err());
        assert!(s.set_key("lod_error_px", "NaN").is_err());
        assert!(s.set_key("lod_error_px", "inf").is_err());
        assert!(s.set_key("lod_bias", "NaN").is_err());
        assert!(s.set_key("lod_bias", "-inf").is_err());
        assert!(s.set_key("hiz", "maybe").is_err());
        assert!(s.set_key("cluster_lod", "2").is_err());
        assert!(s.set_key("max_resident_cluster_mb", "0").is_err());
        assert!(s.set_key("max_resident_cluster_mb", "-4").is_err());
        assert!(s.set_key("raster_path", "hardware").is_err());
        assert!(s.set_key("sw_raster_tri_px", "-0.1").is_err());
        assert!(s.set_key("sw_raster_tri_px", "NaN").is_err());
        assert!(s.set_key("stream_upload_budget_mb", "0").is_err());
        assert!(s.set_key("max_instances", "0").is_err());
        assert!(s.set_key("unknown_knob", "1").is_err());
        assert!(GeometrySettings::parse("not_a_pair").is_err());
        assert_eq!(s, GeometrySettings::default());
    }
}
