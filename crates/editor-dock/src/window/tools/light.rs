//! Per-light inspector state belongs to the open document. Only the resulting
//! linear RGB gets written to the scene.
use super::{black_light, field_value, px, Editor, FieldValue, Preview, SceneHandle};
use genos_json::{string, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::window) enum LightMode {
    White,
    Rgb,
}

impl LightMode {
    pub(in crate::window) fn name(self) -> &'static str {
        match self {
            Self::White => "white",
            Self::Rgb => "rgb",
        }
    }
}

#[derive(Default)]
pub(in crate::window) struct Controls {
    mode: Option<LightMode>,
    last: Option<(FieldValue, Preview)>,
}

// Invert the existing warmth control for colors it can represent. The green
// channel is the neutral level and red and blue move in opposite directions.
fn white_warmth([r, g, b]: [f32; 3]) -> Option<f64> {
    if r == 0. && g == 0. && b == 0. {
        return Some(0.5);
    }
    if g <= 0. {
        return None;
    }
    let warmth = r / g - 0.5;
    ((-0.0001..=1.0001).contains(&warmth) && (r / g + b / g - 2.).abs() < 0.0001)
        .then(|| f64::from(warmth.clamp(0., 1.)))
}

impl Preview {
    fn gain(&self) -> f32 {
        px(self.sliders[0].value).unwrap_or(1.)
    }

    // A white light can start from a saturated RGB lamp. Use a neutral base so
    // even a pure blue lamp can be warmed all the way to the other end.
    pub(in crate::window) fn prepare_white(&mut self, rgb: [f32; 3]) {
        let gain = self.gain();
        let white = if white_warmth(rgb).is_some() {
            rgb[1]
        } else {
            rgb.into_iter().fold(0., f32::max)
        };
        let level = if gain > 0. && white > 0. {
            white / gain
        } else {
            1.
        };
        self.basis = Some(FieldValue::Color([level.to_bits(); 3]));
        self.sliders[0].edited = true;
    }

    pub(in crate::window) fn picker_color(&self, rgb: [f32; 3]) -> [f32; 3] {
        if self.gain() == 0. {
            return rgb;
        }
        if !self.sliders[1].edited {
            if let Some(FieldValue::Color(base)) = self.basis {
                return base.map(f32::from_bits);
            }
        }
        let gain = self.gain();
        rgb.map(|channel| channel / gain)
    }
}

impl Editor {
    pub(in crate::window) fn light_rgb(&self, h: SceneHandle) -> Result<[f32; 3], String> {
        if let Ok(FieldValue::Color(bits)) = field_value(&self.scene, h, "color") {
            return Ok(bits.map(f32::from_bits));
        }
        Err("The light is no longer available".into())
    }

    pub(in crate::window) fn light_mode(&self, h: SceneHandle) -> LightMode {
        if let Some(mode) = self.tools.lights.get(&h).and_then(|state| state.mode) {
            return mode;
        }
        if self.light_rgb(h).ok().and_then(white_warmth).is_some() {
            LightMode::White
        } else {
            LightMode::Rgb
        }
    }

    pub(in crate::window) fn light_mode_json(&self, h: Option<SceneHandle>) -> Value {
        h.filter(|_| self.kind_of(h) == Some("light"))
            .map_or(Value::Null, |h| string(self.light_mode(h).name()))
    }

    pub(in crate::window) fn set_light_mode(&mut self, h: SceneHandle, mode: LightMode) {
        self.tools.lights.entry(h).or_default().mode = Some(mode);
    }

    pub(in crate::window) fn inspector_light(&self, h: SceneHandle) -> Preview {
        if self.workspace.inline == Some(h) {
            if let Some(active) = self.tool_preview() {
                return active;
            }
        }
        let current = field_value(&self.scene, h, "color").ok();
        if let Some((_, controls)) = self
            .tools
            .lights
            .get(&h)
            .and_then(|state| state.last.as_ref())
            .filter(|(value, _)| Some(*value) == current)
        {
            return controls.clone();
        }
        let mut controls = self.light_controls(h);
        if let Some(FieldValue::Color(bits)) = current {
            if let Some(warmth) = white_warmth(bits.map(f32::from_bits)) {
                controls.sliders[1].value = warmth;
            }
        }
        controls
    }

    pub(in crate::window) fn begin_light_gesture(
        &mut self,
        h: SceneHandle,
        controls: Preview,
    ) -> Result<(), String> {
        let mode = self.light_mode(h);
        self.open_tool(&super::ToolChoice::LightSettings)?;
        if let Some(active) = &mut self.tools.active {
            active.preview = controls;
        }
        self.set_light_mode(h, mode);
        self.workspace.inline = Some(h);
        Ok(())
    }

    pub(in crate::window) fn preview_color(
        &mut self,
        h: SceneHandle,
        rgb: [f32; 3],
        brightness: f64,
    ) -> Result<(), String> {
        let session = self.tools.session()?;
        if session.primary != h || !session.preview.choice.built_in() {
            return Err("The active preview belongs to another control".into());
        }
        let mut preview = session.preview.clone();
        let basis = FieldValue::Color(rgb.map(f32::to_bits));
        preview.basis = Some(basis);
        let power = &mut preview.sliders[0];
        power.value = if black_light(&basis) {
            0.
        } else if brightness == 0. {
            1.
        } else {
            brightness
        };
        power.edited = true;
        preview.sliders[1].value = white_warmth(rgb).unwrap_or(0.5);
        preview.sliders[1].edited = false;
        self.update_preview(preview)
    }

    pub(in crate::window) fn finish_inspector_light(
        &mut self,
        h: SceneHandle,
    ) -> Result<(), String> {
        let controls = match self.keep_light() {
            Ok(controls) => controls,
            Err(error) => {
                self.finish_tool(false)?;
                return Err(error);
            }
        };
        if let Ok(value) = field_value(&self.scene, h, "color") {
            self.tools.lights.entry(h).or_default().last = Some((value, controls));
        }
        Ok(())
    }
}
