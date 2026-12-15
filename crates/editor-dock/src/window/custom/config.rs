use super::{
    registry::{Kind, Range},
    Registry,
};
use crate::window::px;
use genos_json::Value;
use std::collections::BTreeMap;

pub(in crate::window) type Rgb = [f32; 3];
pub(in crate::window) type Theme = [Rgb; 8];
const COLORS: [&str; 8] = [
    "background",
    "surface",
    "hover",
    "line",
    "text",
    "muted",
    "accent",
    "on_accent",
];
const PANELS: [(&str, f32); 8] = [
    ("toolbar", 276.),
    ("find", 390.),
    ("selection", 278.),
    ("inspect", 360.),
    ("preview", 320.),
    ("ask", 350.),
    ("move", 365.),
    ("settings", 284.),
];

#[derive(Default)]
pub(in crate::window) struct Layout {
    pub theme: Theme,
    pub panels: BTreeMap<String, Panel>,
    pub components: Vec<Component>,
    pub keys: Vec<String>,
}

#[derive(Clone, Copy, Default)]
pub(in crate::window) struct Panel {
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub width: Option<f32>,
}

pub(in crate::window) struct Component {
    pub id: String,
    pub bind: String,
    pub label: Option<String>,
    pub widget: String,
    pub panel: Panel,
    pub height: f32,
    pub accent: Option<Rgb>,
    pub visible: bool,
    pub settings: bool,
    pub scene: Option<String>,
    pub kind: Option<String>,
    pub range: Option<Range>,
}

fn fields<'a>(v: &'a Value, allowed: &[&str]) -> Result<&'a [(String, Value)], String> {
    let Value::Object(list) = v else {
        return Err("expected an object".into());
    };
    if let Some((k, _)) = list
        .iter()
        .find(|(k, _)| !allowed.is_empty() && !allowed.contains(&k.as_str()))
    {
        return Err(format!("unknown key {k} (expected {})", allowed.join(", ")));
    }
    Ok(list)
}

fn required<'a>(v: &'a Value, k: &str) -> Result<&'a Value, String> {
    v.get(k).ok_or_else(|| format!("missing {k}"))
}

fn rgb(v: &Value) -> Result<Rgb, String> {
    let hex = v
        .as_str()
        .and_then(|s| s.strip_prefix('#'))
        .filter(|s| s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or("expected #RRGGBB")?;
    let mut color = [0.; 3];
    for (i, c) in color.iter_mut().enumerate() {
        *c = f32::from(u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|e| e.to_string())?)
            / 255.;
    }
    Ok(color)
}

fn text(v: &Value, k: &str) -> Result<Option<String>, String> {
    v.get(k)
        .map(|item| {
            item.as_str()
                .filter(|s| {
                    !s.trim().is_empty() && s.len() <= 160 && !s.chars().any(char::is_control)
                })
                .map(str::to_owned)
                .ok_or_else(|| format!("{k} must be a short nonempty string"))
        })
        .transpose()
}
fn number(v: &Value, k: &str) -> Result<Option<f64>, String> {
    v.get(k)
        .map(|item| item.as_f64().ok_or_else(|| format!("{k} must be a number")))
        .transpose()
}
fn size(v: &Value, k: &str, min: f32, max: f32) -> Result<Option<f32>, String> {
    number(v, k)?
        .map(|n| {
            let val = px(n)?;
            if (min..=max).contains(&val) {
                Ok(val)
            } else {
                Err(format!("{k} must be between {min} and {max} px"))
            }
        })
        .transpose()
}
impl Panel {
    fn parse(v: &Value, min: f32) -> Result<Self, String> {
        Ok(Self {
            x: size(v, "x", 0., 32768.)?,
            y: size(v, "y", 0., 32768.)?,
            width: size(v, "width", min, 16384.)?,
        })
    }
}

fn parse_range(v: &Value, bounds: Range) -> Result<Range, String> {
    let min = number(v, "min")?.unwrap_or(bounds.min);
    let max = number(v, "max")?.unwrap_or(bounds.max);
    let step = number(v, "step")?.unwrap_or(bounds.step);
    if min >= max
        || min < bounds.min
        || max > bounds.max
        || step < 0.
        || step > max - min
        || (step > 0. && (max - min) / step > 1e12)
    {
        return Err(format!(
            "invalid range or step. Stay within {} to {}",
            bounds.min, bounds.max
        ));
    }
    if bounds.step > 0.
        && ((bounds.snap(min) - min).abs() > 1e-7
            || (bounds.snap(max) - max).abs() > 1e-7
            || step < bounds.step
            || (step / bounds.step - (step / bounds.step).round()).abs() > 1e-7)
    {
        return Err(format!("align range and step to {}", bounds.step));
    }
    Ok(Range { min, max, step })
}

impl Component {
    fn parse(id: &str, v: &Value, registry: &Registry) -> Result<Self, String> {
        if id.is_empty()
            || id.len() > 64
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err(
                "use 1–64 letters, digits, dots, dashes or underscores for the component ID".into(),
            );
        }
        fields(
            v,
            &[
                "bind", "widget", "label", "visible", "x", "y", "width", "height", "accent",
                "when", "min", "max", "step", "surface",
            ],
        )?;
        let bind = text(v, "bind")?.ok_or("missing bind")?;
        let binding = registry
            .get(&bind)
            .ok_or_else(|| format!("unknown UI binding {bind}. Query editor.ui bindings"))?;
        let default = binding.kind.widget();
        let widget = text(v, "widget")?.unwrap_or_else(|| default.into());
        if widget != default && !(widget == "readout" && default != "button") {
            return Err(format!("{bind} does not support {widget}. Try {default}"));
        }
        let range = match (&binding.kind, widget.as_str()) {
            (Kind::Slider(r), "slider") => Some(parse_range(v, *r)?),
            _ if ["min", "max", "step"]
                .iter()
                .any(|key| v.get(key).is_some()) =>
            {
                return Err("only sliders have a range".into())
            }
            _ => None,
        };
        let (scene, kind) = if let Some(when) = v.get("when") {
            fields(when, &["scene", "kind"])?;
            (text(when, "scene")?, text(when, "kind")?)
        } else {
            (None, None)
        };
        let visible = v.get("visible").map_or(Ok(true), |val| {
            val.as_bool().ok_or("visible needs a boolean")
        })?;
        let settings = match text(v, "surface")?.as_deref() {
            None | Some("viewport") => false,
            Some("settings") => true,
            _ => return Err("surface must be viewport or settings".into()),
        };
        let min = if range.is_some() { 60. } else { 42. };
        Ok(Self {
            id: id.to_owned(),
            bind,
            label: text(v, "label")?,
            widget,
            panel: Panel::parse(v, 160.)?,
            height: size(v, "height", min, 512.)?.unwrap_or(min + 4.),
            accent: v.get("accent").map(rgb).transpose()?,
            visible,
            settings,
            scene,
            kind,
            range,
        })
    }
}

impl Layout {
    pub(super) fn parse(v: &Value, registry: &Registry) -> Result<Self, String> {
        fields(v, &["theme", "panels", "components"])?;
        let mut result = Self::default();
        let colors = required(v, "theme")?;
        fields(colors, &COLORS)?;
        for (i, key) in COLORS.iter().enumerate() {
            result.theme[i] =
                rgb(required(colors, key)?).map_err(|e| format!("theme.{key} {e}"))?;
        }
        for (name, panel) in fields(required(v, "panels")?, &[])? {
            let (_, min) = PANELS
                .iter()
                .find(|(k, _)| k == name)
                .ok_or_else(|| format!("unknown panel {name}"))?;
            fields(panel, &["x", "y", "width"])?;
            result.panels.insert(
                name.clone(),
                Panel::parse(panel, *min).map_err(|e| format!("panels.{name} {e}"))?,
            );
        }
        let list = fields(required(v, "components")?, &[])?;
        if list.len() > 64 {
            return Err("at most 64 components".into());
        }
        for (id, v) in list {
            let c =
                Component::parse(id, v, registry).map_err(|e| format!("components.{id} {e}"))?;
            if let Some(key) = c.bind.strip_prefix("setting.").filter(|_| c.visible) {
                result.keys.push(key.to_owned());
            }
            result.components.push(c);
        }
        result.keys.sort();
        result.keys.dedup();
        Ok(result)
    }
}
