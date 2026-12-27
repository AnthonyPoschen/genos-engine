//! Per-stroke weighted mesh choices. The loader resolves the opaque asset IDs.
use super::Grass;
use genos_json::{array, int, object, Value};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Clone, Debug)]
pub(super) struct Palette {
    entries: Vec<(Arc<str>, u32)>,
    total: u64,
}

fn validate(mesh: &str, weight: u32) -> Result<(), String> {
    if mesh.trim().is_empty() {
        return Err("expected a nonempty grass mesh ID".into());
    }
    if weight == 0 {
        return Err("grass mesh weight must be positive".into());
    }
    Ok(())
}

/// Read the optional weighted mesh list on a grass stroke.
///
/// # Errors
/// Rejects empty mesh names and non-positive or non-integer weights.
pub fn parse_mix(stroke: &Value) -> Result<Vec<(String, u32)>, String> {
    let Some(value) = stroke.get("mix") else {
        return Ok(Vec::new());
    };
    value
        .as_array()
        .ok_or("expected grass mix array")?
        .iter()
        .map(|entry| {
            let id = entry
                .get("mesh")
                .and_then(Value::as_str)
                .ok_or("expected grass mesh ID")?;
            let weight = entry
                .get("weight")
                .and_then(Value::as_u64)
                .and_then(|w| u32::try_from(w).ok())
                .ok_or("expected unsigned grass mesh weight")?;
            validate(id, weight)?;
            Ok((id.to_owned(), weight))
        })
        .collect()
}

impl Palette {
    pub(super) fn new(mix: Vec<(String, u32)>) -> Result<Self, String> {
        let mut entries = Vec::with_capacity(mix.len());
        let mut total = 0_u64;
        for (mesh, weight) in mix {
            validate(&mesh, weight)?;
            total = total
                .checked_add(u64::from(weight))
                .ok_or("grass mesh weight overflow")?;
            entries.push((Arc::from(mesh), weight));
        }
        Ok(Self { entries, total })
    }

    pub(super) fn pick(&self, hash: u32) -> Option<Arc<str>> {
        // Scale the entire 32-bit range so even large weights are reachable.
        let mut pick = (u128::from(hash) * u128::from(self.total)) >> 32;
        for (mesh, weight) in &self.entries {
            if pick < u128::from(*weight) {
                return Some(Arc::clone(mesh));
            }
            pick -= u128::from(*weight);
        }
        None
    }

    pub(super) fn to_json(&self) -> Value {
        array(
            self.entries
                .iter()
                .map(|(id, weight)| {
                    object([
                        ("mesh", Value::String(id.to_string())),
                        ("weight", int(i64::from(*weight))),
                    ])
                })
                .collect(),
        )
    }
}

impl Grass {
    /// Weighted mesh IDs for this stroke. Unpainted indices and default
    /// tufts both return an empty list.
    #[must_use]
    pub fn mix(&self, index: usize) -> Vec<(String, u32)> {
        self.mixes
            .get(&index)
            .into_iter()
            .flat_map(|p| p.entries.iter())
            .map(|(id, weight)| (id.to_string(), *weight))
            .collect()
    }

    /// Each referenced mesh ID once, including paint outside the resident area.
    pub fn mesh_ids(&self) -> impl Iterator<Item = &str> {
        self.mixes
            .values()
            .flat_map(|mix| mix.entries.iter().map(|(id, _)| id.as_ref()))
            .collect::<BTreeSet<_>>()
            .into_iter()
    }
}
