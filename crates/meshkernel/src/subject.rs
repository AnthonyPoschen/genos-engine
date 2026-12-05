//! The one subject a model is built from. Faces change with age and wear:
//! wrinkles, bags, folds and sag on a person, dents, scratches and wear on
//! a hard surface. A model built from references of different subjects
//! blends their ages and ends up with creases nobody owns. The subject
//! record names the single primary reference (a matched front and side
//! set of one subject) every feature target comes from; other pictures may
//! inform age-independent structure only, and age- or wear-dependent
//! detail is a deliberate late layer, never copied by accident.

use genos_json::{object, string, Value};

use crate::Mesh;

/// Detail that depends on age or wear, to add last and on purpose.
const LATE_DETAIL: [&str; 17] = [
    "wrinkle", "fold", "bag", "sag", "crease", "crow", "furrow", "line", "jowl", "scar", "pore",
    "dent", "scratch", "wear", "chip", "rust", "scuff",
];

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Subject {
    /// Age (a number or a range such as `20-25`) or, for objects, condition.
    pub age: String,
    pub build: String,
    /// The reference picture (or set) every feature target comes from.
    pub primary_ref: String,
    pub source: String,
    pub licence: String,
    pub notes: String,
}

impl Subject {
    /// The record as JSON.
    #[must_use]
    pub fn to_value(&self) -> Value {
        object([
            ("age", string(&self.age)),
            ("build", string(&self.build)),
            ("primary_ref", string(&self.primary_ref)),
            ("source", string(&self.source)),
            ("licence", string(&self.licence)),
            ("notes", string(&self.notes)),
        ])
    }

    /// Read a saved record.
    #[must_use]
    pub fn from_value(value: &Value) -> Self {
        let text = |k: &str| {
            value
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        };
        Self {
            age: text("age"),
            build: text("build"),
            primary_ref: text("primary_ref"),
            source: text("source"),
            licence: text("licence"),
            notes: text("notes"),
        }
    }
}

/// Detail names that depend on age or wear.
#[must_use]
pub fn late_details<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    names
        .into_iter()
        .filter(|n| {
            let lower = n.to_lowercase();
            LATE_DETAIL.iter().any(|w| lower.contains(w))
        })
        .map(str::to_owned)
        .collect()
}

impl Mesh {
    /// Whether `reference` is the subject's primary reference. With no
    /// subject recorded nothing is flagged: `None`.
    #[must_use]
    pub fn is_primary_reference(&self, reference: &str) -> Option<bool> {
        self.subject.as_ref().map(|s| {
            let base = |p: &str| p.rsplit('/').next().unwrap_or(p).to_owned();
            s.primary_ref
                .split(',')
                .any(|p| base(p.trim()) == base(reference))
        })
    }
}
