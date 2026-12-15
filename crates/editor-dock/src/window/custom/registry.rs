//! Descriptions and dispatch share the exact row IDs used by the live panel.
use super::{Editor, Registry};
use crate::window::{tools::ToolChoice, Author};
use genos_json::{array, bool as flag, float, object, string, Value};
use genos_ui::{Action, PanelRow, SliderStep};

const SURFACES: &[&str] = &["ask", "find", "settings", "inspect", "move"];
const COMMANDS: &[&str] = &["undo", "redo", "light_settings"];
const TEXT: &[&str] = &[
    "scene.name",
    "selection.name",
    "selection.kind",
    "selection.color",
    "selection.rotation",
    "selection.scale",
    "selection.shape",
    "asset.path",
];
// A slider range is also the allowed write range. Narrow it on individual components.
const FIELDS: &[(&str, f64, f64, f64)] = &[
    ("x", -10000., 10000., 0.),
    ("y", -10000., 10000., 0.),
    ("z", -10000., 10000., 0.),
    ("height", 0.001, 10000., 0.),
    ("base", -10000., 10000., 0.),
    ("size", 0.001, 10000., 0.),
    ("half_x", 0.001, 10000., 0.),
    ("half_z", 0.001, 10000., 0.),
    ("absorption", 0., 1., 0.),
    ("azimuth", 0., 360., 0.),
    ("elevation", -90., 90., 0.),
    ("time_of_day", 0., 24., 0.),
    ("latitude", -90., 90., 0.),
    ("day_of_year", 1., 366., 1.),
    ("follow_clock", 0., 1., 1.),
];

#[derive(Clone, Copy, Debug)]
pub(in crate::window) struct Range {
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl Range {
    pub fn snap(self, n: f64) -> f64 {
        let n = if self.step > 0. {
            self.min + ((n - self.min) / self.step).round() * self.step
        } else {
            n
        };
        n.clamp(self.min, self.max)
    }
}

#[derive(Clone)]
pub(in crate::window) enum Kind {
    Text,
    Button,
    Toggle,
    Slider(Range),
    Choice(Vec<SliderStep>),
}

impl Kind {
    pub fn widget(&self) -> &'static str {
        match self {
            Self::Text => "readout",
            Self::Button => "button",
            Self::Toggle => "toggle",
            Self::Slider(_) => "slider",
            Self::Choice(_) => "choice",
        }
    }
}

#[derive(Clone, Copy)]
enum Target {
    Read,
    Slide(u32),
    Select(u32),
    Toggle(u32),
    Press(u32),
    Field(&'static str),
    Open(&'static str),
    Run(&'static str),
}

#[derive(Clone)]
pub(in crate::window) struct Binding {
    pub kind: Kind,
    pub value: Value,
    pub label: String,
    pub reason: Option<String>,
    target: Target,
}

impl Binding {
    fn new(label: &str, kind: Kind, value: Value, target: Target) -> Self {
        Self {
            label: label.to_owned(),
            kind,
            value,
            target,
            reason: None,
        }
    }

    pub(super) fn row(key: &str, row: PanelRow) -> Self {
        let label = if row.label.is_empty() {
            key
        } else {
            &row.label
        };
        if let Some(s) = row.slider {
            let kind = if s.steps.is_empty() {
                Kind::Slider(Range {
                    min: s.min,
                    max: s.max,
                    step: s.step,
                })
            } else {
                let mut steps = s.steps;
                if key == "lighting_preset" {
                    steps.retain(|s| !s.name.eq_ignore_ascii_case("custom"));
                }
                Kind::Choice(steps)
            };
            return Self::new(label, kind, float(s.value), Target::Slide(s.id));
        }
        if let Some(d) = row.dropdown {
            return Self::new(
                label,
                Kind::Choice(d.choices),
                float(d.value),
                Target::Select(d.id),
            );
        }
        if let Some(check) = row.checks.first() {
            return Self::new(
                if check.text.is_empty() {
                    label
                } else {
                    &check.text
                },
                Kind::Toggle,
                flag(check.on),
                Target::Toggle(check.id),
            );
        }
        if let Some(button) = row.buttons.first() {
            return Self::new(
                &button.text,
                Kind::Button,
                Value::Null,
                Target::Press(button.id),
            );
        }
        Self::new(key, Kind::Text, string(row.label), Target::Read)
    }

    pub fn display(&self) -> String {
        match &self.value {
            Value::String(s) => s.clone(),
            Value::Bool(b) => if *b { "On" } else { "Off" }.to_owned(),
            Value::Null => String::new(),
            Value::Number(_) | Value::Array(_) | Value::Object(_) => {
                let number = self.value.as_f64().unwrap_or_default();
                if let Kind::Choice(choices) = &self.kind {
                    return choices
                        .iter()
                        .find(|c| (c.value - number).abs() < 1e-6)
                        .map_or_else(|| "Custom".to_owned(), |c| c.name.clone());
                }
                format!("{number:.3}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            }
        }
    }

    pub(super) fn describe(&self, id: &str) -> Value {
        let mut widgets = vec![string(self.kind.widget())];
        if id == "selection.color" {
            widgets.push(string("color"));
        } else if !matches!(self.kind, Kind::Button | Kind::Text) {
            widgets.push(string("readout"));
        }
        let ty = match &self.kind {
            Kind::Button => "action",
            Kind::Toggle => "boolean",
            Kind::Slider(_) => "number",
            Kind::Choice(_) => "choice",
            Kind::Text => "string",
        };
        let mut fields = vec![
            ("id".into(), string(id)),
            ("label".into(), string(&self.label)),
            ("type".into(), string(ty)),
            ("available".into(), flag(self.reason.is_none())),
            (
                "reason".into(),
                self.reason.as_ref().map_or(Value::Null, string),
            ),
            ("readable".into(), flag(!matches!(self.kind, Kind::Button))),
            (
                "writable".into(),
                flag(!matches!(self.target, Target::Read)),
            ),
            ("value".into(), self.value.clone()),
            ("widgets".into(), array(widgets)),
        ];
        match &self.kind {
            Kind::Slider(r) => fields.extend([
                ("min".into(), float(r.min)),
                ("max".into(), float(r.max)),
                ("step".into(), float(r.step)),
            ]),
            Kind::Choice(steps) => fields.extend([
                ("submenu_widget".into(), string("choice")),
                (
                    "choices".into(),
                    array(
                        steps
                            .iter()
                            .map(|s| {
                                object([("label", string(&s.name)), ("value", float(s.value))])
                            })
                            .collect(),
                    ),
                ),
            ]),
            Kind::Text if id == "selection.color" => fields.extend([
                ("submenu_widget".into(), string("color")),
                (
                    "inspector_widgets".into(),
                    object([("light", array(vec![string("color"), string("readout")]))]),
                ),
            ]),
            Kind::Text | Kind::Button | Kind::Toggle => (),
        }
        Value::Object(fields)
    }

    fn check(&self, value: &Value) -> Result<(), String> {
        if let Some(reason) = &self.reason {
            return Err(reason.clone());
        }
        match &self.kind {
            Kind::Text => Err("read-only binding".into()),
            Kind::Button if value.is_null() => Ok(()),
            Kind::Toggle if value.as_bool().is_some() => Ok(()),
            Kind::Choice(choices)
                if value.as_f64().is_some_and(|n| {
                    choices.iter().any(|c| (c.value - n).abs() < f64::EPSILON)
                }) =>
            {
                Ok(())
            }
            Kind::Slider(r)
                if value.as_f64().is_some_and(|n| {
                    (r.min..=r.max).contains(&n) && (r.snap(n) - n).abs() < 1e-7
                }) =>
            {
                Ok(())
            }
            Kind::Button | Kind::Toggle | Kind::Slider(_) | Kind::Choice(_) => Err(
                "invalid value for this binding. Query bindings for type, bounds, step and choices"
                    .into(),
            ),
        }
    }
}

pub(super) fn base() -> Registry {
    let mut bindings = Registry::new();
    for &id in TEXT {
        bindings.insert(
            id.to_owned(),
            Binding::new(id, Kind::Text, Value::Null, Target::Read),
        );
    }
    for &(field, min, max, step) in FIELDS {
        let kind = if field == "follow_clock" {
            Kind::Toggle
        } else {
            Kind::Slider(Range { min, max, step })
        };
        bindings.insert(
            format!("selection.{field}"),
            Binding::new(field, kind, Value::Null, Target::Field(field)),
        );
    }
    for &name in SURFACES.iter().chain(COMMANDS) {
        let target = if SURFACES.contains(&name) {
            Target::Open(name)
        } else {
            Target::Run(name)
        };
        bindings.insert(
            format!("editor.{name}"),
            Binding::new(name, Kind::Button, Value::Null, target),
        );
    }
    bindings
}

impl Editor {
    pub(in crate::window) fn binding(&self, id: &str) -> Option<Binding> {
        self.binding_for(id, self.selection)
    }

    pub(in crate::window) fn binding_for(&self, id: &str, selection: Option<crate::window::SceneHandle>) -> Option<Binding> {
        let mut binding = self.custom.registry.get(id)?.clone();
        let text = |s: Option<&str>| s.map_or(Value::Null, string);
        match id {
            "scene.name" => binding.value = string(self.scene_name()),
            "asset.path" => binding.value = text(self.assets.selected_path()),
            "selection.name" => {
                binding.value = selection
                    .and_then(|h| self.row_name(h).ok())
                    .map_or(Value::Null, string);
            }
            "selection.kind" => binding.value = text(self.kind_of(selection)),
            "editor.light_settings" if self.kind_of(selection) != Some("light") => {
                binding.reason = Some("select a light".into());
            }
            "editor.move" if selection.is_none() => {
                binding.reason = Some("select an object".into());
            }
            "editor.inspect"
                if selection.is_none()
                    && self.assets.selected_path().is_none()
                    && self.tuning.is_empty() =>
            {
                binding.reason = Some("select an object or asset".into());
            }
            _ => {
                if let Some(field) = id.strip_prefix("selection.") {
                    let raw = selection.and_then(|h| self.scene.get_field(h, field).ok());
                    binding.value = match &binding.kind {
                        Kind::Text => text(raw.as_deref()),
                        Kind::Button | Kind::Toggle | Kind::Slider(_) | Kind::Choice(_) => raw
                            .and_then(|s| s.parse::<f64>().ok())
                            .map_or(Value::Null, |n| {
                                if matches!(binding.kind, Kind::Toggle) {
                                    flag(n != 0.)
                                } else {
                                    float(n)
                                }
                            }),
                    };
                }
            }
        }
        if binding.value.is_null() && !matches!(binding.kind, Kind::Button) {
            binding.reason = Some(format!("{id} is unavailable for the current selection"));
        }
        if self.tools.active() && !matches!(binding.target, Target::Read) {
            binding.reason = Some("finish the active preview first".into());
        }
        Some(binding)
    }

    pub(in crate::window) fn write_binding(
        &mut self,
        id: &str,
        value: &Value,
    ) -> Result<(), String> {
        let binding = self.binding(id).ok_or_else(|| self.custom.unbound(id))?;
        binding.check(value)?;
        let n = value.as_f64().unwrap_or_default();
        let on = value.as_bool().unwrap_or_default();
        let action = match binding.target {
            Target::Field(field) => {
                let h = self.selection.ok_or("select an object")?;
                let raw = if field == "follow_clock" {
                    u8::from(on).to_string()
                } else {
                    n.to_string()
                };
                return self.human_edit(|editor| editor.write_fields(vec![(h, field.into(), raw)]));
            }
            Target::Open(name) => return self.show_surface(name),
            Target::Run("light_settings") => return self.begin_preview(&ToolChoice::LightSettings),
            Target::Run(name) => return self.run(name),
            Target::Read => return Err("read-only binding".into()),
            Target::Slide(id) => Action::Slide { id, value: n },
            Target::Select(id) => Action::Select { id, value: n },
            Target::Toggle(id) => Action::Toggle { id, on },
            Target::Press(id) => Action::Press(id),
        };
        self.custom.actions.push(action);
        Ok(())
    }

    pub(super) fn agent_write(&mut self, id: &str, value: &Value) -> Result<(), String> {
        if self.holding() {
            return Err("editor changes are on hold".into());
        }
        self.batch = self.batch.saturating_add(1);
        self.as_author(Author::Agent, |editor| editor.write_binding(id, value))
    }
}
