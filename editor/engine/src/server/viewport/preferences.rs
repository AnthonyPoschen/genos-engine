mod file;
#[cfg(test)]
mod tests;

pub(crate) use file::config_path;
use genos_render::{Antialias, ViewMode};
use genos_scene::{
    AnimQuality, AnimationSettings, DebugSettings, FogSettings, FpsCounterSettings, HdrSettings,
    LightingPreset, LightingSettings, ReflectionSettings, Scene, ScopeQuality, ScopeSettings,
};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Setting {
    View,
    Antialias,
    Preset,
    Sky,
    Emissive,
    Reflections,
    Water,
    Bloom,
    Fog,
    ScopeEnabled,
    ScopeQuality,
    ScopeTemporal,
    ScopeParallax,
    ScopeDistortion,
    ScopeFringe,
    ScopeExitPupil,
    ScopeReticleBrightness,
    ScopePeriphery,
    ScopeDirt,
    ScopeCoating,
    Fps,
    FpsHz,
    Lights,
    Clamp,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    Toggle,
    Slider,
    Choice,
}

pub(super) struct Control {
    pub label: &'static str,
    pub value: usize,
    pub max: usize,
    pub text: String,
    pub kind: Kind,
}

impl Setting {
    pub const SCENE: &'static [Self] = &[Self::View, Self::Preset, Self::Sky];
    const AA: &[Antialias] = &[Antialias::Off, Antialias::Fxaa, Antialias::Taa2x, Antialias::Taa4x, Antialias::Taa, Antialias::Fsr, Antialias::Dlaa];
    fn aa_modes() -> impl Iterator<Item = Antialias> {
        Self::AA.iter().copied().filter(|mode| mode.installed())
    }
    pub const FEATURES: &'static [Self] = &[
        Self::Antialias,
        Self::Emissive,
        Self::Reflections,
        Self::Water,
        Self::Bloom,
        Self::Fog,
    ];
    pub const SCOPE: &'static [Self] = &[
        Self::ScopeEnabled,
        Self::ScopeQuality,
        Self::ScopeTemporal,
        Self::ScopeParallax,
        Self::ScopeDistortion,
        Self::ScopeFringe,
        Self::ScopeExitPupil,
        Self::ScopeReticleBrightness,
        Self::ScopePeriphery,
        Self::ScopeDirt,
        Self::ScopeCoating,
    ];
    pub const PERF: &'static [Self] = &[Self::Fps, Self::FpsHz, Self::Lights];
    pub const LIMITS: &'static [Self] = &[Self::Clamp];

    pub fn all() -> impl Iterator<Item = Self> {
        [
            Self::SCENE,
            Self::FEATURES,
            Self::SCOPE,
            Self::PERF,
            Self::LIMITS,
        ]
        .into_iter()
        .flatten()
        .copied()
    }

    fn views() -> impl Iterator<Item = ViewMode> {
        ViewMode::ALL
            .into_iter()
            .filter(|mode| *mode != ViewMode::Light)
    }

    pub(super) fn definition(self) -> (&'static str, &'static str, Scale) {
        use Scale::{Multiplier, Ratio, Toggle};
        match self {
            Self::Antialias => ("aa", "Antialiasing", Scale::Antialias),
            Self::View => ("view", "View", Scale::View),
            Self::Preset => ("lighting_preset", "Preset", Scale::Preset),
            Self::Sky => ("sky", "Sky", Toggle),
            Self::Emissive => ("lighting_emissive", "Emissive", Toggle),
            Self::Reflections => ("reflections_enabled", "Reflections", Toggle),
            Self::Water => ("reflection_water", "Water", Toggle),
            Self::Bloom => ("bloom", "Bloom", Toggle),
            Self::Fog => ("fog_on", "Fog", Toggle),
            Self::ScopeEnabled => ("scope_enabled", "Scope lens", Toggle),
            Self::ScopeQuality => ("scope_quality", "Scope quality", Scale::Quality),
            Self::ScopeTemporal => ("scope_temporal", "Scope lens history", Toggle),
            Self::ScopeParallax => ("scope_parallax", "Scope parallax", Toggle),
            Self::ScopeDistortion => ("scope_distortion", "Scope distortion", Multiplier),
            Self::ScopeFringe => ("scope_fringe", "Scope colour fringe", Multiplier),
            Self::ScopeExitPupil => ("scope_exit_pupil", "Scope shadow", Toggle),
            Self::ScopeReticleBrightness => {
                ("scope_reticle_brightness", "Reticle brightness", Ratio)
            }
            Self::ScopePeriphery => ("scope_periphery", "Scope periphery", Ratio),
            Self::ScopeDirt => ("scope_dirt", "Scope glass dirt", Ratio),
            Self::ScopeCoating => ("scope_coating", "Scope coating", Ratio),
            Self::Fps => ("fps_enabled", "FPS counter", Toggle),
            Self::FpsHz => ("fps_rate_hz", "FPS update rate", Scale::Hz),
            Self::Lights => ("light_gizmos", "Lights", Toggle),
            Self::Clamp => ("limit_clamp", "Clamp to limits", Toggle),
        }
    }

    pub fn option(self, index: usize) -> String {
        let scale = self.definition().2;
        let step = index.min(scale.range().1);
        match scale {
            Scale::Antialias => match Self::aa_modes().nth(step).unwrap_or_default() {
                Antialias::Taa => "taa8x",
                mode @ (Antialias::Off | Antialias::Fxaa | Antialias::Taa2x | Antialias::Taa4x
                    | Antialias::Fsr | Antialias::Dlaa) => mode.name(),
            }.into(),
            Scale::View => Self::views().nth(step).unwrap_or_default().name().into(),
            Scale::Preset => LightingPreset::all()
                .get(step)
                .map_or("scene", |preset| preset.name())
                .into(),
            Scale::Quality => [ScopeQuality::Low, ScopeQuality::High][step].name().into(),
            Scale::Multiplier => format!("{}.{}", step / 10, step % 10),
            Scale::Ratio => format!("{}.{:02}", step / 20, step % 20 * 5),
            Scale::Hz => (step + 1).to_string(),
            Scale::Toggle => ["off", "on"][step].into(),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Scale {
    Toggle,
    View,
    Antialias,
    Preset,
    Quality,
    Multiplier,
    Ratio,
    Hz,
}

impl Scale {
    fn range(self) -> (Kind, usize) {
        match self {
            Self::Antialias => (Kind::Choice, Setting::aa_modes().count() - 1),
            Self::View => (Kind::Choice, Setting::views().count() - 1),
            Self::Preset => (Kind::Choice, LightingPreset::all().len()),
            Self::Quality => (Kind::Choice, 1),
            Self::Multiplier | Self::Ratio => (Kind::Slider, 20),
            Self::Hz => (Kind::Slider, 29),
            Self::Toggle => (Kind::Toggle, 1),
        }
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "each switch controls a separate editor preference"
)]
#[derive(PartialEq)]
struct Display {
    view: ViewMode,
    aa: Antialias,
    preset: Option<LightingPreset>,
    sky: bool,
    emissive: bool,
    reflections: ReflectionSettings,
    bloom: bool,
    fog: bool,
    scope: ScopeSettings,
    fps: FpsCounterSettings,
    lights: bool,
    clamp: bool,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            view: ViewMode::default(),
            aa: Antialias::Taa,
            preset: None,
            sky: true,
            emissive: LightingSettings::preset(LightingPreset::Fallback).emissive,
            reflections: ReflectionSettings::default(),
            bloom: HdrSettings::default().bloom,
            fog: FogSettings::default().enabled,
            scope: ScopeSettings::default(),
            fps: FpsCounterSettings::default(),
            lights: DebugSettings::default().light_gizmos,
            clamp: AnimationSettings::preset(AnimQuality::High).limits,
        }
    }
}

impl Display {
    fn index(&self, setting: Setting) -> usize {
        let tick = |number: f32, divisor: f32| {
            (0_u8..=20)
                .position(|i| f32::from(i) / divisor >= number)
                .unwrap_or(20)
        };
        match setting {
            Setting::Antialias => Setting::aa_modes().position(|v| v == self.aa).unwrap_or(0),
            Setting::View => Setting::views().position(|v| v == self.view).unwrap_or(0),
            Setting::Preset => LightingPreset::all()
                .iter()
                .position(|v| Some(*v) == self.preset)
                .unwrap_or(LightingPreset::all().len()),
            Setting::Sky => self.sky.into(),
            Setting::Emissive => self.emissive.into(),
            Setting::Reflections => self.reflections.enabled.into(),
            Setting::Water => self.reflections.water.into(),
            Setting::Bloom => self.bloom.into(),
            Setting::Fog => self.fog.into(),
            Setting::ScopeEnabled => self.scope.enabled.into(),
            Setting::ScopeQuality => (self.scope.quality == ScopeQuality::High).into(),
            Setting::ScopeTemporal => self.scope.temporal.into(),
            Setting::ScopeParallax => self.scope.parallax.into(),
            Setting::ScopeDistortion => tick(self.scope.distortion, 10.),
            Setting::ScopeFringe => tick(self.scope.fringe, 10.),
            Setting::ScopeExitPupil => self.scope.exit_pupil.into(),
            Setting::ScopeReticleBrightness => tick(self.scope.reticle_brightness, 20.),
            Setting::ScopePeriphery => tick(self.scope.periphery, 20.),
            Setting::ScopeDirt => tick(self.scope.dirt, 20.),
            Setting::ScopeCoating => tick(self.scope.coating, 20.),
            Setting::Fps => self.fps.enabled.into(),
            Setting::FpsHz => (1_u8..=30)
                .position(|v| f32::from(v) >= self.fps.rate_hz)
                .unwrap_or(29),
            Setting::Lights => self.lights.into(),
            Setting::Clamp => self.clamp.into(),
        }
    }

    fn edit(&mut self, setting: Setting, value: &str) -> Result<(), String> {
        let (key, _, scale) = setting.definition();
        let steps_per_unit = match scale {
            Scale::Multiplier => Some(10.),
            Scale::Ratio => Some(20.),
            Scale::Hz => Some(1.),
            Scale::Antialias | Scale::View | Scale::Preset | Scale::Quality | Scale::Toggle => None,
        };
        if let Some(step) = steps_per_unit {
            let scaled = value.parse::<f32>().map_err(|_| "expected a number")? * step;
            if scaled.fract() != 0.0 {
                return Err("value lies between slider steps".into());
            }
        }
        let enabled = || genos_scene::parse_enabled(value);
        match setting {
            Setting::Antialias => self.aa = Antialias::parse(value)?,
            Setting::View => {
                self.view = ViewMode::parse(value)
                    .filter(|v| *v != ViewMode::Light)
                    .ok_or("unknown view")?;
            }
            Setting::Preset => {
                self.preset = match value {
                    "scene" => None,
                    _ => Some(LightingPreset::parse(value).ok_or("unknown lighting preset")?),
                };
            }
            Setting::Sky => self.sky = enabled()?,
            Setting::Emissive => self.emissive = enabled()?,
            Setting::Reflections => self.reflections.set_key("enabled", value)?,
            Setting::Water => self.reflections.set_key("water", value)?,
            Setting::Bloom => self.bloom = enabled()?,
            Setting::Fog => self.fog = enabled()?,
            Setting::ScopeEnabled
            | Setting::ScopeQuality
            | Setting::ScopeTemporal
            | Setting::ScopeParallax
            | Setting::ScopeDistortion
            | Setting::ScopeFringe
            | Setting::ScopeExitPupil
            | Setting::ScopeReticleBrightness
            | Setting::ScopePeriphery
            | Setting::ScopeDirt
            | Setting::ScopeCoating => self
                .scope
                .set_key(key.trim_start_matches("scope_"), value)?,
            Setting::Fps => self.fps.set_key("enabled", value)?,
            Setting::FpsHz => self.fps.set_key("rate_hz", value)?,
            Setting::Lights => self.lights = enabled()?,
            Setting::Clamp => self.clamp = enabled()?,
        }
        Ok(())
    }
}

pub(super) struct Preferences {
    path: Option<PathBuf>,
    display: Display,
    warning: Option<String>,
}

impl Preferences {
    pub fn load(path: Option<PathBuf>) -> Self {
        let mut preferences = Self {
            path,
            display: Display::default(),
            warning: None,
        };
        if let Some(path) = &preferences.path {
            match file::read(path) {
                Ok((display, _)) => preferences.display = display,
                Err(error) => preferences.warning = Some(format!("Cannot read settings: {error}")),
            }
        }
        preferences
    }

    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    pub fn fps(&self) -> FpsCounterSettings {
        self.display.fps
    }

    pub fn antialias(&self) -> Antialias {
        self.display.aa
    }

    pub fn view(&self) -> ViewMode {
        self.display.view
    }

    pub fn control(&self, setting: Setting) -> Control {
        let (_, label, scale) = setting.definition();
        let value = self.display.index(setting);
        let (kind, max) = scale.range();
        let mut text = setting.option(value);
        if setting == Setting::FpsHz {
            text.push_str(" Hz");
        } else if matches!(setting, Setting::ScopeDistortion | Setting::ScopeFringe) {
            text.push('x');
        }
        Control {
            label,
            value,
            max,
            text,
            kind,
        }
    }

    pub fn set(&mut self, setting: Setting, index: usize) -> Result<bool, String> {
        let (key, _, scale) = setting.definition();
        if index > scale.range().1 {
            return Err("Invalid settings choice".into());
        }
        if self.display.index(setting) == index {
            return Ok(false);
        }
        let value = setting.option(index);
        self.display.edit(setting, &value)?;
        self.save(Some((key, &value)))?;
        Ok(true)
    }

    pub fn reset(&mut self) -> Result<(), String> {
        let defaults = Display::default();
        if self.display == defaults {
            return Ok(());
        }
        self.display = defaults;
        self.save(None)
    }

    fn save(&mut self, change: Option<(&str, &str)>) -> Result<(), String> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let result = file::save(path, change)
            .map_err(|e| format!("Settings apply for this session only: {e}"));
        self.warning = result.as_ref().err().cloned();
        result
    }

    /// Keep the scene lighting unless this client explicitly selected a preset.
    pub fn apply(&self, scene: &mut Scene) {
        let display = &self.display;
        if let Some(preset) = display.preset.filter(|p| *p != scene.lighting.preset) {
            scene.lighting = LightingSettings::preset(preset);
        }
        if !display.sky {
            scene.sky = None;
        }
        scene.lighting.emissive = display.emissive;
        scene.reflections.enabled = display.reflections.enabled;
        scene.reflections.water = display.reflections.water;
        scene.hdr.bloom = display.bloom;
        scene.fog.enabled = display.fog;
        scene.scope = display.scope;
        scene.fps_counter = display.fps;
        scene.debug.light_gizmos = display.lights;
        scene.animation.limits = display.clamp;
    }
}
