//! An asset reference: a project path plus an asset key (ADR 0047).
//!
//! In JSON a reference is `{"path": "...", "key": "..."}`. A plain string is
//! read as a path with no key, which is how references were written before
//! keys existed.

use genos_json::{object, string, Value};

use crate::key::Key;
use crate::Kind;

/// A path from the project root, and the key of the asset it named when it was written.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AssetRef {
    pub path: String,
    pub key: Option<Key>,
}

impl AssetRef {
    #[must_use]
    pub fn new(path: impl Into<String>, key: Option<Key>) -> AssetRef {
        AssetRef { path: path.into(), key }
    }

    /// A path written with no key.
    #[must_use]
    pub fn path(path: impl Into<String>) -> AssetRef {
        AssetRef::new(path, None)
    }

    /// `{"path", "key"}`, or `{"path"}` when there is no key.
    #[must_use]
    pub fn to_json(&self) -> Value {
        match &self.key {
            Some(key) => object([("path", string(self.path.clone())), ("key", string(key.as_str()))]),
            None => object([("path", string(self.path.clone()))]),
        }
    }

    /// Read `{"path", "key"}` or a plain path string.
    ///
    /// # Errors
    /// The value is neither, the path is empty, or the key is not a key.
    pub fn from_json(value: &Value) -> Result<AssetRef, String> {
        if let Some(path) = value.as_str() {
            return checked(AssetRef::path(path));
        }
        if let Value::Object(pairs) = value {
            if let Some((name, _)) = pairs.iter().find(|(name, _)| name != "path" && name != "key") {
                return Err(format!("a reference has path and key; it has no field {name}"));
            }
            let path = value.get("path").and_then(Value::as_str).ok_or("a reference needs path: a project path")?;
            let key = match value.get("key") {
                None | Some(Value::Null) => None,
                Some(k) => Some(Key::parse(k.as_str().ok_or("a reference key is text")?)?),
            };
            return checked(AssetRef::new(path, key));
        }
        Err("a reference is {\"path\", \"key\"} or a path".into())
    }
}

fn checked(reference: AssetRef) -> Result<AssetRef, String> {
    let bad = reference.path.is_empty()
        || reference.path.starts_with('/')
        || reference.path.contains('\\')
        || reference.path.split('/').any(|part| part.is_empty() || part == "." || part == "..");
    if bad {
        Err(format!("{:?} is not a project path: give it from the project root, with / between parts and no . or ..", reference.path))
    } else {
        Ok(reference)
    }
}

/// One reference an asset holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    /// Where the reference is in the referrer, for example `slots[weapon].options[m4].mesh`.
    pub field: String,
    pub target: AssetRef,
    /// A path found in a script's string; listed only when asked for.
    pub weak: bool,
    /// The kinds the field takes; empty takes any file.
    pub expects: Vec<Kind>,
}

impl Edge {
    #[must_use]
    pub fn new(field: impl Into<String>, target: AssetRef) -> Edge {
        Edge { field: field.into(), target, weak: false, expects: Vec::new() }
    }

    /// The same edge, taking only `kinds`.
    #[must_use]
    pub fn expecting(mut self, kinds: &[Kind]) -> Edge {
        self.expects = kinds.to_vec();
        self
    }
}
