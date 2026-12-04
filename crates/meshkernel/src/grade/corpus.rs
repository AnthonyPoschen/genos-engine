//! A labelled corpus: meshes, the regions named on each, and which fault
//! kinds each region is known to have or known to be clean of.
//!
//! The format knows nothing about subjects. A manifest is JSON:
//!
//! ```json
//! {"entries": [{
//!   "id": "hd-b11", "subject": "head", "doc": "hd-b11.json",
//!   "note": "ball eyes, sausage lips, muzzle",
//!   "regions": {"whole": {}, "eye_l": {"parts": ["eye_l"]},
//!               "mouth": {"center": [0, -0.06, 0.1], "radius": 0.03}},
//!   "labels": [{"region": "eye_l", "faults": ["lid_missing"], "clean": []}],
//!   "reference": {"eye_line": 0.5}
//! }]}
//! ```
//!
//! A fault kind is a free word (`banding`, `detached`, `lid_missing`); a
//! check claims kinds and is tested only on regions labelled with them, as
//! having one (a positive) or listed clean of all it claims (a negative).
//! `"clean": ["*"]` marks a control clean of everything. A region that is
//! neither is not evidence either way, so it is left out rather than guessed.

use std::collections::{BTreeMap, BTreeSet};

use genos_json::Value;

use super::Region;
use crate::Mesh;

/// What is known about one region.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Label {
    pub region: String,
    pub faults: BTreeSet<String>,
    pub clean: BTreeSet<String>,
    pub note: String,
}

impl Label {
    /// Has at least one of `kinds`.
    #[must_use]
    pub fn has_any(&self, kinds: &[String]) -> bool {
        kinds.iter().any(|k| self.faults.contains(k))
    }

    /// Known clean of every one of `kinds`.
    #[must_use]
    pub fn clean_of(&self, kinds: &[String]) -> bool {
        self.clean.contains("*") && self.faults.is_empty()
            || kinds.iter().all(|k| self.clean.contains(k))
    }
}

/// One mesh in the corpus.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    /// What kind of thing it is (`head`, `hard_surface`, `car`, ...), for
    /// per-subject tables.
    pub subject: String,
    /// Where it came from: a saved document path, or `synthetic: <how>`.
    pub source: String,
    pub note: String,
    pub mesh: Mesh,
    pub regions: BTreeMap<String, Region>,
    pub labels: Vec<Label>,
    /// Measurements off the reference this mesh was built against (an eye
    /// line, a wheelbase ratio), by the `reference_key` checks read them by.
    pub reference: BTreeMap<String, f64>,
}

impl Entry {
    /// A synthetic entry with a `whole` region.
    #[must_use]
    pub fn synthetic(id: &str, subject: &str, how: &str, mesh: Mesh) -> Self {
        Self {
            id: id.to_owned(),
            subject: subject.to_owned(),
            source: format!("synthetic: {how}"),
            note: how.to_owned(),
            mesh,
            regions: BTreeMap::from([("whole".to_owned(), Region::whole())]),
            labels: Vec::new(),
            reference: BTreeMap::new(),
        }
    }

    #[must_use]
    pub fn region(mut self, name: &str, region: Region) -> Self {
        self.regions.insert(name.to_owned(), region);
        self
    }

    /// Label `region` with the faults it has and the kinds it is clean of.
    #[must_use]
    pub fn label(mut self, region: &str, faults: &[&str], clean: &[&str]) -> Self {
        self.labels.push(Label {
            region: region.to_owned(),
            faults: faults.iter().map(|s| (*s).to_owned()).collect(),
            clean: clean.iter().map(|s| (*s).to_owned()).collect(),
            note: String::new(),
        });
        self
    }
}

/// A JSON object of numbers, as a map; anything else is empty.
#[must_use]
pub fn numbers(v: Option<&Value>) -> BTreeMap<String, f64> {
    match v {
        Some(Value::Object(pairs)) => pairs
            .iter()
            .filter_map(|(k, n)| n.as_f64().map(|n| (k.clone(), n)))
            .collect(),
        _ => BTreeMap::new(),
    }
}

fn words(v: Option<&Value>) -> BTreeSet<String> {
    v.and_then(Value::as_array).map_or_else(BTreeSet::new, |a| {
        a.iter()
            .filter_map(|w| w.as_str().map(str::to_owned))
            .collect()
    })
}

/// One manifest entry that could not be loaded, and why (a missing document
/// is normal off the box that made the corpus).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub id: String,
    pub why: String,
}

/// Load a manifest, reading each `doc` relative to `root`.
///
/// # Errors
/// The manifest itself is malformed.
pub fn load_manifest(
    text: &str,
    root: &std::path::Path,
) -> Result<(Vec<Entry>, Vec<Skipped>), String> {
    let v = genos_json::parse(text)?;
    let mut entries = Vec::new();
    let mut skipped = Vec::new();
    for e in v
        .get("entries")
        .and_then(Value::as_array)
        .ok_or("a manifest lists entries")?
    {
        let field = |key: &str| e.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
        let id = field("id");
        let doc = field("doc");
        let path = root.join(&doc);
        let mut mesh = match std::fs::read_to_string(&path)
            .map_err(|err| format!("{}: {err}", path.display()))
            .and_then(|t| Mesh::load_text(&t))
        {
            Ok(m) => m,
            Err(why) => {
                skipped.push(Skipped { id, why });
                continue;
            }
        };
        let mut regions = BTreeMap::from([("whole".to_owned(), Region::whole())]);
        if let Some(Value::Object(pairs)) = e.get("regions") {
            for (name, r) in pairs {
                regions.insert(
                    name.clone(),
                    Region::from_value(r).map_err(|err| format!("{id} {name}: {err}"))?,
                );
            }
        }
        // Name a part from an existing region's vertices, so a carved
        // feature can be labelled for an attachment check that measures a part.
        if let Some(Value::Object(pairs)) = e.get("parts_from") {
            for (part, from) in pairs {
                let from = from
                    .as_str()
                    .ok_or_else(|| format!("{id} parts_from.{part} is a region name"))?;
                let region = regions
                    .get(from)
                    .ok_or_else(|| format!("{id} parts_from.{part}: no region {from}"))?;
                let ids: Vec<u64> = region
                    .vertices(&mesh)
                    .map_err(|err| format!("{id} parts_from.{part}: {err}"))?
                    .into_iter()
                    .collect();
                mesh.add_part(part, None, &ids, &[])
                    .map_err(|err| format!("{id} parts_from.{part}: {err}"))?;
            }
        }
        let labels = e
            .get("labels")
            .and_then(Value::as_array)
            .unwrap_or(&[])
            .iter()
            .map(|l| Label {
                region: l
                    .get("region")
                    .and_then(Value::as_str)
                    .unwrap_or("whole")
                    .to_owned(),
                faults: words(l.get("faults")),
                clean: words(l.get("clean")),
                note: l
                    .get("note")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            })
            .collect();
        entries.push(Entry {
            id,
            subject: field("subject"),
            source: path.display().to_string(),
            note: field("note"),
            mesh,
            regions,
            labels,
            reference: numbers(e.get("reference")),
        });
    }
    Ok((entries, skipped))
}
