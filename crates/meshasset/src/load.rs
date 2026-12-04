//! An asset as text and back. The text is what `read` returns, so a saved
//! asset and a read one are the same thing. Loading replays it as the
//! commands that would have built it, so a file gets the same field checks
//! as an edit and cannot build anything a command would refuse.

use genos_docstore::Editable;
use genos_json::{encode, parse, Value};

use crate::model::MeshAsset;

const SECTIONS: [(&str, &str); 5] = [("parts", "set_part"), ("lods", "set_lod"), ("slots", "set_slot"), ("clips", "set_clip"), ("collision", "set_shape")];

impl MeshAsset {
    /// The asset as JSON text.
    #[must_use]
    pub fn to_text(&self) -> String {
        encode(&self.to_json())
    }

    /// Build an asset from the text `to_text` wrote.
    ///
    /// # Errors
    /// Names the section and place that was refused, and why.
    pub fn from_text(text: &str) -> Result<Self, String> {
        Self::from_json(&parse(text)?)
    }

    /// Build an asset from the JSON `read` returns.
    ///
    /// # Errors
    /// Names the section and place that was refused, and why.
    pub fn from_json(value: &Value) -> Result<Self, String> {
        let Value::Object(pairs) = value else { return Err("a mesh asset is an object".into()) };
        if let Some((key, _)) = pairs.iter().find(|(key, _)| !["parts", "lods", "slots", "rig", "clips", "collision"].contains(&key.as_str())) {
            return Err(format!("a mesh asset has no section {key}"));
        }
        let mut asset = Self::default();
        let list = |name: &str| -> Result<&[Value], String> {
            match value.get(name) {
                None => Ok(&[]),
                Some(v) => v.as_array().ok_or_else(|| format!("{name} is a list")),
            }
        };
        for (section, command) in SECTIONS {
            for (at, item) in list(section)?.iter().enumerate() {
                let mut request = command_of(command, item).map_err(|e| format!("{section}[{at}]: {e}"))?;
                if section == "collision" {
                    request = shape_command(request);
                }
                asset.run(&request).map_err(|e| format!("{section}[{at}]: {e}"))?;
            }
        }
        let bones = list("rig")?;
        if !bones.is_empty() {
            let bones: Vec<Value> = bones.iter().map(without_nulls).collect();
            let request = Value::Object(vec![("command".into(), Value::String("set_rig".into())), ("bones".into(), Value::Array(bones))]);
            asset.run(&request).map_err(|e| format!("rig: {e}"))?;
        }
        Ok(asset)
    }
}

/// `item` as the command `command`, without the nulls that stand for "absent".
fn command_of(command: &str, item: &Value) -> Result<Value, String> {
    let Value::Object(pairs) = without_nulls(item) else { return Err("is an object".into()) };
    let mut request = vec![("command".to_owned(), Value::String(command.to_owned()))];
    request.extend(pairs);
    Ok(Value::Object(request))
}

/// A shape's `static` field is derived from `bone`; it is not a command field.
fn shape_command(request: Value) -> Value {
    if let Value::Object(pairs) = request {
        Value::Object(pairs.into_iter().filter(|(k, _)| k != "static").collect())
    } else {
        request
    }
}

fn without_nulls(value: &Value) -> Value {
    if let Value::Object(pairs) = value {
        Value::Object(pairs.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), v.clone())).collect())
    } else {
        value.clone()
    }
}
