use super::{
    inspect,
    registry::{Kind, Range},
    InspectRow, Registry, Submenu,
};
use crate::window::{
    px,
    target::{Objects, Target},
    tools::{self, Template},
};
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
    pub tools: Vec<Template>,
    pub objects: Objects,
    pub inspectors: BTreeMap<String, Vec<InspectRow>>,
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
    pub submenu: Option<Submenu>,
    pub panel: Panel,
    pub height: f32,
    pub accent: Option<Rgb>,
    pub visible: bool,
    pub settings: bool,
    pub target: Target,
    pub range: Option<Range>,
}

pub(super) fn fields<'a>(v: &'a Value, allowed: &[&str]) -> Result<&'a [(String, Value)], String> {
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

pub(super) fn text(v: &Value, k: &str) -> Result<Option<String>, String> {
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

pub(super) fn widget(
    v: &Value,
    bind: &str,
    default: &str,
    bounds: Option<Range>,
) -> Result<(String, Option<Range>), String> {
    let widget = text(v, "widget")?.unwrap_or_else(|| default.into());
    if widget != default && (widget != "readout" || matches!(default, "button" | "rows")) {
        return Err(format!("{bind} does not support {widget}. Try {default}"));
    }
    let range = match (bounds, widget.as_str()) {
        (Some(r), "slider") => Some(parse_range(v, r)?),
        _ if ["min", "max", "step"]
            .iter()
            .any(|key| v.get(key).is_some()) =>
        {
            return Err("only sliders have a range".into());
        }
        _ => None,
    };
    Ok((widget, range))
}

pub(super) fn bound_widget(
    v: &Value,
    bind: &str,
    registry: &Registry,
) -> Result<(String, Option<Range>), String> {
    let binding = registry
        .get(bind)
        .ok_or_else(|| format!("unknown UI binding {bind}. Query editor.ui bindings"))?;
    let bounds = if let Kind::Slider(r) = binding.kind {
        Some(r)
    } else {
        None
    };
    widget(v, bind, binding.kind.widget(), bounds)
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
                "when", "min", "max", "step", "surface", "submenu",
            ],
        )?;
        let bind = text(v, "bind")?.ok_or("missing bind")?;
        let target = Target::parse(v.get("when"))?;
        let (widget, range) = if bind == "selection.color"
            && v.get("widget").and_then(Value::as_str) == Some("color")
        {
            if target.kind.as_deref().is_some_and(|kind| kind != "light") {
                return Err("the color widget requires a light".into());
            }
            widget(v, &bind, "color", None)?
        } else {
            bound_widget(v, &bind, registry)?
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
            submenu: Submenu::parse(v, &widget)?,
            widget,
            panel: Panel::parse(v, 160.)?,
            height: size(v, "height", min, 512.)?.unwrap_or(min + 4.),
            accent: v.get("accent").map(rgb).transpose()?,
            visible,
            settings,
            target,
            range,
        })
    }
}

impl Layout {
    pub(super) fn parse(v: &Value, registry: &Registry) -> Result<Self, String> {
        fields(
            v,
            &[
                "theme",
                "panels",
                "components",
                "inspectors",
                "tools",
                "objects",
            ],
        )?;
        let mut result = Self {
            tools: tools::templates(v.get("tools"))?,
            objects: Objects::parse(v.get("objects"))?,
            ..Self::default()
        };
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
        result.inspectors = inspect::parse(required(v, "inspectors")?, registry)?;
        for row in result.inspectors.values().flatten() {
            if let Some(key) = row.bind.strip_prefix("setting.") {
                result.keys.push(key.to_owned());
            }
        }
        result.keys.sort();
        result.keys.dedup();
        Ok(result)
    }
}
