//! Inspect uses an ordered array per object kind. A higher layer can replace
//! one whole page without carrying unrelated controls from a lower layer.
use super::{
    config::{bound_widget, fields, text, widget},
    Editor, Range, Registry, Submenu,
};
use crate::window::{target::Target, tools::LightMode};
use genos_json::{array, bool as flag, float, object, string, Value};
use std::collections::BTreeMap;

const KINDS: &[&str] = &["light", "floor", "solid", "wall", "model"];

#[derive(Clone, Copy)]
enum Control {
    Mode,
    Slider(f64),
    Rows,
}

impl Control {
    fn widget(self) -> &'static str {
        match self {
            Self::Mode => "segmented",
            Self::Slider(_) => "slider",
            Self::Rows => "rows",
        }
    }
}

const SPECIAL: &[(&str, &str, Control)] = &[
    ("light.mode", "Mode", Control::Mode),
    ("light.brightness", "Brightness", Control::Slider(4.)),
    ("light.warmth", "Warmth", Control::Slider(1.)),
    ("object.details", "Details", Control::Rows),
    ("object.links", "Links", Control::Rows),
    ("object.tuning", "Tuning", Control::Rows),
];

pub(in crate::window) struct InspectRow {
    pub bind: String,
    pub widget: String,
    pub submenu: Option<Submenu>,
    pub label: Option<String>,
    pub range: Option<Range>,
    pub target: Target,
    pub mode: Option<LightMode>,
}

pub(super) fn ids() -> impl Iterator<Item = &'static str> {
    SPECIAL.iter().map(|row| row.0)
}

fn special(id: &str) -> Option<(&'static str, Control)> {
    let (_, label, control) = SPECIAL.iter().find(|row| row.0 == id)?;
    Some((label, *control))
}

impl Editor {
    pub(super) fn inspect_binding(&self, id: &str) -> Option<Value> {
        let (label, control) = special(id)?;
        let reason = if id.starts_with("light.") && !self.light_selected() {
            Some("select a light")
        } else if self.selection.is_none() {
            Some("select an object")
        } else if id == "object.links" && self.kind_of(self.selection) != Some("model") {
            Some("select a model")
        } else if id == "object.tuning"
            && !self
                .tuning
                .iter()
                .any(|s| self.selection.is_some_and(|h| s.targets(h)))
        {
            Some("no active tuning session for this object")
        } else {
            None
        };
        let ty = match control {
            Control::Mode => "choice",
            Control::Slider(_) => "number",
            Control::Rows => "rows",
        };
        let mut row = object([
            ("id", string(id)),
            ("label", string(label)),
            ("type", string(ty)),
            ("surface", string("inspect")),
            ("widgets", array(vec![string(control.widget())])),
            ("available", flag(reason.is_none())),
            ("reason", reason.map_or(Value::Null, string)),
            ("readable", flag(false)),
            ("writable", flag(false)),
        ]);
        if let Value::Object(fields) = &mut row {
            match control {
                Control::Mode => fields.push((
                    "choices".into(),
                    array(vec![
                        object([
                            ("label", string("White")),
                            ("value", string(LightMode::White.name())),
                        ]),
                        object([
                            ("label", string("RGB")),
                            ("value", string(LightMode::Rgb.name())),
                        ]),
                    ]),
                )),
                Control::Slider(max) => fields.extend([
                    ("min".into(), float(0.)),
                    ("max".into(), float(max)),
                    ("step".into(), float(0.)),
                ]),
                Control::Rows => (),
            }
        }
        Some(row)
    }
}

fn supports(kind: &str, id: &str) -> bool {
    match id {
        "light.mode"
        | "light.brightness"
        | "light.warmth"
        | "selection.azimuth"
        | "selection.elevation"
        | "selection.time_of_day"
        | "selection.latitude"
        | "selection.day_of_year"
        | "selection.follow_clock" => kind == "light",
        "selection.half_x" | "selection.half_z" => matches!(kind, "floor" | "wall"),
        "selection.base" => kind == "wall",
        "selection.size" | "selection.shape" => kind == "solid",
        "selection.absorption" | "selection.height" => matches!(kind, "wall" | "solid"),
        _ => true,
    }
}

impl InspectRow {
    fn parse(v: &Value, kind: &str, registry: &Registry) -> Result<Self, String> {
        fields(
            v,
            &[
                "bind", "widget", "label", "min", "max", "step", "when", "submenu",
            ],
        )?;
        let bind = text(v, "bind")?.ok_or("missing bind")?;
        if !supports(kind, &bind) {
            return Err(format!("{bind} does not apply to {kind}"));
        }
        let (target, mode) = if let Some(when) = v.get("when") {
            let mode = match text(when, "mode")?.as_deref() {
                None => None,
                Some(_) if kind != "light" => return Err("when.mode only applies to lights".into()),
                Some("white") => Some(LightMode::White),
                Some("rgb") => Some(LightMode::Rgb),
                Some(_) => return Err("when.mode must be white or rgb".into()),
            };
            let mut selectors = fields(when, &[])?.to_vec();
            selectors.retain(|(key, _)| key != "mode");
            (Target::parse(Some(&Value::Object(selectors)))?, mode)
        } else {
            (Target::default(), None)
        };
        let mut label = text(v, "label")?;
        let (widget, range) = if let Some((title, special)) = special(&bind) {
            let bounds = match special {
                Control::Slider(max) => Some(Range {
                    min: 0.,
                    max,
                    step: 0.,
                }),
                Control::Mode => {
                    label.get_or_insert_with(|| title.to_owned());
                    None
                }
                Control::Rows if label.is_some() => {
                    return Err(format!(
                        "{bind} expands into multiple rows with their own labels"
                    ));
                }
                Control::Rows => None,
            };
            let default = special.widget();
            let control = widget(v, &bind, default, bounds)?;
            if control.0 != default {
                return Err(format!("{bind} requires {default}"));
            }
            control
        } else if bind == "selection.color" && kind == "light" {
            widget(v, &bind, "color", None)?
        } else {
            bound_widget(v, &bind, registry)?
        };
        Ok(Self {
            bind,
            submenu: Submenu::parse(v, &widget)?,
            widget,
            label,
            range,
            target,
            mode,
        })
    }
}

pub(super) fn parse(
    v: &Value,
    registry: &Registry,
) -> Result<BTreeMap<String, Vec<InspectRow>>, String> {
    let mut inspectors = BTreeMap::new();
    for (kind, value) in fields(v, KINDS).map_err(|err| format!("inspectors {err}"))? {
        let items = value
            .as_array()
            .ok_or_else(|| format!("inspectors.{kind} needs an array"))?;
        if items.len() > 64 {
            return Err(format!("inspectors.{kind} accepts at most 64 rows"));
        }
        let mut rows = Vec::with_capacity(items.len());
        for (i, item) in items.iter().enumerate() {
            rows.push(
                InspectRow::parse(item, kind, registry)
                    .map_err(|err| format!("inspectors.{kind}[{i}] {err}"))?,
            );
        }
        inspectors.insert(kind.clone(), rows);
    }
    Ok(inspectors)
}
