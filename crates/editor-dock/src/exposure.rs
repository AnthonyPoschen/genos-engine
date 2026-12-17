use std::collections::BTreeSet;

use genos_json::{array, object, string, Value};

/// The fields a game selects for one object in `editor.context`.
#[derive(Clone, Debug)]
pub struct ObjectExposure {
    id: String,
    fields: Vec<String>,
}

/// A single read of the selected fields for [`crate::Editor::agent_context_with_objects`].
pub struct ExposedObject {
    id: String,
    kind: String,
    details: Value,
}

impl ObjectExposure {
    /// Validate the game's `{"id":"east","fields":["open"]}` against the object's fields.
    ///
    /// # Errors
    /// The id is blank, the field list is empty, or an entry is invalid, unknown or repeated.
    pub fn parse(config: &Value, available_fields: &[&str]) -> Result<Self, String> {
        if !matches!(config, Value::Object(pairs) if pairs.len() == 2) {
            return Err("expose takes only id and fields".into());
        }
        let id = config
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or("expose needs a nonempty string id")?;
        let names = config
            .get("fields")
            .and_then(Value::as_array)
            .filter(|names| !names.is_empty())
            .ok_or("expose needs a nonempty fields array")?;
        let mut fields = Vec::new();
        for name in names {
            let field = name.as_str().ok_or("expose fields must be strings")?;
            if !available_fields.contains(&field) {
                return Err(format!("unknown expose field {field} for {id}"));
            }
            if fields.iter().any(|other| other == field) {
                return Err(format!("duplicate expose field {field} for {id}"));
            }
            fields.push(field.to_owned());
        }
        Ok(Self {
            id: id.to_owned(),
            fields,
        })
    }

    /// Read only the selected fields, in the order the game lists them.
    #[must_use]
    pub fn snapshot(&self, kind: &str, mut read: impl FnMut(&str) -> Value) -> ExposedObject {
        let fields = self
            .fields
            .iter()
            .map(|name| (name.clone(), read(name)))
            .collect();
        ExposedObject {
            id: self.id.clone(),
            kind: kind.to_owned(),
            details: Value::Object(fields),
        }
    }
}

impl ExposedObject {
    pub(crate) fn list(objects: impl IntoIterator<Item = Self>) -> Result<Value, String> {
        let mut ids = BTreeSet::new();
        let mut rows = Vec::new();
        for entry in objects {
            if entry.kind.trim().is_empty() {
                return Err(format!("missing object kind for {}", entry.id));
            }
            if !ids.insert(entry.id.clone()) {
                return Err(format!("duplicate exposed object id {}", entry.id));
            }
            rows.push(object([
                ("id", string(entry.id)),
                ("kind", string(entry.kind)),
                ("details", entry.details),
            ]));
        }
        Ok(array(rows))
    }
}
