//! Live tuning on engine values. An agent exposes values of a light, a
//! material or any object field; the session snapshots them, anyone changes
//! them live (each change is a recorded change with its author), and the
//! session ends one of two ways. Lock-in folds the session's changes into one
//! recorded change, so one undo reverses all of it. Discard writes the
//! originals back and drops the session's changes from the record, so the
//! scene is as it was.

use genos_json::Value;
use genos_scene::SceneHandle;

use super::record::{Author, Entry};
use super::selection::Line;
use super::{Editor, FieldValue, FieldWrite, Step};

/// What a press on a tuning row does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RowAct {
    /// Open the selected light's built-in controls.
    LightSettings,
    /// Fold the session into one change.
    Lock(String),
    /// Put the originals back.
    Discard(String),
    /// Drag the value: left and right change it.
    Drag { session: String, object: String, field: String },
}

/// A value moves this much per pixel of drag.
pub(crate) const DRAG_STEP: f64 = 0.02;

/// The row label for a tuned field: short enough for the panel's label column.
fn row_label(field: &str) -> &str {
    match field {
        "elevation" => "Altitude",
        "atmosphere_per_km" => "Haze /km",
        "cloud_base_m" => "Base m",
        "cloud_cover" => "Clouds",
        "time_of_day" => "Time",
        "azimuth" => "Azimuth",
        "latitude" => "Latitude",
        "day_of_year" => "Day",
        "follow_clock" => "Clock",
        other => other,
    }
}

/// A number with at most two decimals, and text that is not one unchanged.
fn short(text: &str) -> String {
    text.parse::<f64>().map_or_else(|_| text.to_string(), |n| format!("{n:.2}").trim_end_matches('0').trim_end_matches('.').to_string())
}

/// What one pixel of drag moves `field`: degrees for a sun's angles, hours
/// for the time of day, and the default step for anything else.
pub(crate) fn drag_step(field: &str) -> f64 {
    match field {
        "azimuth" | "elevation" | "latitude" | "day_of_year" => 0.5,
        "atmosphere_per_km" => 0.002,
        "cloud_base_m" => 10.,
        "cloud_cover" => 0.005,
        "time_of_day" => 0.05,
        _ => DRAG_STEP,
    }
}

/// One value a session exposes.
#[derive(Clone, Debug)]
pub(crate) struct Tuned {
    object: String,
    pub(super) field: String,
    pub(super) handle: SceneHandle,
    /// The bits and the text from before the session.
    pub(super) original: FieldValue,
    pub(super) original_text: String,
}

impl Tuned {
    pub(super) fn snapshot(editor: &Editor, handle: SceneHandle, field: &str) -> Result<Self, String> {
        let object = editor.row_name(handle)?;
        let original = super::field_value(&editor.scene, handle, field)
            .map_err(|_| format!("{object} has no field {field}"))?;
        let original_text = editor.scene.get_field(handle, field).map_err(|err| err.to_string())?;
        Ok(Self { object, field: field.to_string(), handle, original, original_text })
    }
}

/// A named, open set of values.
#[derive(Clone, Debug)]
pub(crate) struct Session {
    name: String,
    values: Vec<Tuned>,
}

impl Session {
    pub(super) fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn targets(&self, handle: SceneHandle) -> bool {
        self.values.iter().any(|value| value.handle == handle)
    }

    pub(super) fn values(&self) -> &[Tuned] {
        &self.values
    }
}

impl Editor {
    /// Open session `name` on `(object, field)` pairs, remembering the values as they stand.
    ///
    /// # Errors
    ///
    /// The name is taken, a pair is empty, an object has no row, or a field is not one of its fields.
    pub fn tune_open(&mut self, name: &str, pairs: &[(String, String)]) -> Result<(), String> {
        if name.is_empty() || pairs.is_empty() {
            return Err("a tuning session needs a name and values".into());
        }
        if self.tuning.iter().any(|session| session.name == name) {
            return Err(format!("tuning session {name} is already open"));
        }
        let mut values = Vec::new();
        for (object, field) in pairs {
            let handle = self.row_named(object)?;
            self.check_tool_edit(handle, field)?;
            values.push(Tuned::snapshot(self, handle, field)?);
        }
        self.tuning.push(Session { name: name.to_string(), values });
        Ok(())
    }

    /// Change one exposed value live. The change is recorded with the current author.
    ///
    /// # Errors
    ///
    /// No such session, the value is not in it, or the write failed.
    pub fn tune_set(&mut self, name: &str, object: &str, field: &str, value: &str) -> Result<(), String> {
        let session = self.session(name)?;
        let tuned = session
            .values
            .iter()
            .find(|tuned| tuned.object == object && tuned.field == field)
            .ok_or_else(|| format!("{object} {field} is not in tuning session {name}"))?;
        let handle = self.resolve_handle(tuned.handle, object)?;
        self.tuning_tag = Some(name.to_string());
        let result = self.write_fields(vec![(handle, field.to_string(), value.to_string())]);
        self.tuning_tag = None;
        result
    }

    /// Fold the session's changes into one recorded change and close it.
    ///
    /// # Errors
    ///
    /// No such session.
    pub fn tune_lock(&mut self, name: &str) -> Result<(), String> {
        self.session(name)?;
        let mut folded: Vec<FieldWrite> = Vec::new();
        for entry in self.undo.iter().filter(|entry| entry.session() == Some(name)) {
            let Step::Fields(writes) = entry.step() else { continue };
            for write in writes {
                match folded.iter_mut().find(|old| old.name == write.name && old.field == write.field) {
                    Some(old) => {
                        old.after = write.after;
                        old.handle = write.handle;
                    }
                    None => folded.push(write.clone()),
                }
            }
        }
        self.undo.retain(|entry| entry.session() != Some(name));
        self.redo.retain(|entry| entry.session() != Some(name));
        self.tuning.retain(|session| session.name != name);
        if !folded.is_empty() {
            self.record(Step::Fields(folded));
        }
        Ok(())
    }

    /// Write the originals back and close the session, leaving no trace in the record.
    ///
    /// # Errors
    ///
    /// No such session, or an object is gone.
    pub fn tune_discard(&mut self, name: &str) -> Result<(), String> {
        let session = self.session(name)?.clone();
        for tuned in &session.values {
            self.check_tool_edit(self.resolve_handle(tuned.handle, &tuned.object)?, &tuned.field)?;
        }
        for tuned in &session.values {
            let write = FieldWrite {
                name: tuned.object.clone(),
                handle: tuned.handle,
                field: tuned.field.clone(),
                before: tuned.original,
                after: tuned.original,
            };
            self.apply_field(&write, tuned.original)?;
        }
        self.undo.retain(|entry| entry.session() != Some(name));
        self.redo.retain(|entry| entry.session() != Some(name));
        self.tuning.retain(|open| open.name != name);
        self.rebuild();
        Ok(())
    }

    /// Keep session ownership so each inspector can show its own tuning rows.
    pub(super) fn tuning_lines(&self) -> impl Iterator<Item = (&Session, Line)> {
        self.tuning.iter().flat_map(|session| {
            let mut lines = Vec::new();
            let mut head = Line::new("Tune", session.name.clone());
            head.act = None;
            lines.push(head);
            let one_object = session.values.iter().all(|tuned| tuned.object == session.values[0].object);
            for tuned in &session.values {
                let current = self.scene.get_field(tuned.handle, &tuned.field).unwrap_or_default();
                let change = format!("{} was {}", short(&current), short(&tuned.original_text));
                let shown = if one_object { change } else { format!("{}: {change}", tuned.object) };
                let mut line = Line::new(row_label(&tuned.field), shown);
                if current.parse::<f64>().is_ok() {
                    line.act = Some(RowAct::Drag {
                        session: session.name.clone(),
                        object: tuned.object.clone(),
                        field: tuned.field.clone(),
                    });
                }
                lines.push(line);
            }
            let mut lock = Line::new("Lock in", session.name.clone());
            lock.act = Some(RowAct::Lock(session.name.clone()));
            let mut discard = Line::new("Discard", session.name.clone());
            discard.act = Some(RowAct::Discard(session.name.clone()));
            lines.push(lock);
            lines.push(discard);
            lines.into_iter().map(move |line| (session, line))
        })
    }

    /// The number a drag row starts from.
    pub(super) fn tuned_number(&self, object: &str, field: &str) -> Option<f64> {
        let handle = self.row_named(object).ok()?;
        self.scene.get_field(handle, field).ok()?.parse().ok()
    }

    fn session(&self, name: &str) -> Result<&Session, String> {
        self.tuning.iter().find(|session| session.name == name).ok_or_else(|| format!("no tuning session {name}"))
    }

    pub(super) fn drive_tune(&mut self, action: &str, value: &Value) -> Result<(), String> {
        let text = |key: &str| {
            value.get(key).and_then(Value::as_str).map(str::to_string).ok_or_else(|| format!("{action} needs {key}"))
        };
        let name = text("name")?;
        match action {
            "tune_open" => {
                let list = value.get("values").and_then(Value::as_array).ok_or("tune_open needs values")?;
                let mut pairs = Vec::new();
                for item in list {
                    let get = |key: &str| {
                        item.get(key).and_then(Value::as_str).map(str::to_string).ok_or_else(|| format!("a value needs {key}"))
                    };
                    pairs.push((get("object")?, get("field")?));
                }
                self.tune_open(&name, &pairs)
            }
            "tune_set" => {
                let number = super::field_text(value)?;
                self.tune_set(&name, &text("object")?, &text("field")?, &number)
            }
            "tune_lock" => self.tune_lock(&name),
            _ => self.tune_discard(&name),
        }
    }

    /// The open sessions for `inspect`: each value with its original, its current text and who last changed it.
    pub(super) fn tuning_json(&self) -> Value {
        let sessions = self
            .tuning
            .iter()
            .map(|session| {
                let values = session
                    .values
                    .iter()
                    .map(|tuned| {
                        let current = self.scene.get_field(tuned.handle, &tuned.field).unwrap_or_default();
                        let by = self
                            .undo
                            .iter()
                            .rev()
                            .filter(|entry| entry.session() == Some(session.name.as_str()))
                            .find(|entry| {
                                matches!(entry.step(), Step::Fields(writes)
                                    if writes.iter().any(|w| w.name == tuned.object && w.field == tuned.field))
                            })
                            .map(Entry::author);
                        genos_json::object([
                            ("object", genos_json::string(tuned.object.clone())),
                            ("field", genos_json::string(tuned.field.clone())),
                            ("original", genos_json::string(tuned.original_text.clone())),
                            ("current", genos_json::string(current)),
                            ("by", genos_json::string(by.map_or("nobody", Author::name).to_string())),
                        ])
                    })
                    .collect();
                genos_json::object([
                    ("name", genos_json::string(session.name.clone())),
                    ("values", genos_json::array(values)),
                ])
            })
            .collect();
        genos_json::array(sessions)
    }
}
