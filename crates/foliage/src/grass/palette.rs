//! Per-stroke weighted mesh choices. The loader resolves the opaque asset IDs.
use super::Grass;
use genos_json::{array, int, object, Value};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Clone, Debug)]
pub(super) struct Palette {
    entries: Vec<(Arc<str>, u32, [f32; 2])>,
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
    pub(super) fn subset(&self, grass: bool) -> Self {
        let entries: Vec<_> = self
            .entries
            .iter()
            .filter(|(mesh, _, _)| mesh.starts_with("grass:") == grass)
            .cloned()
            .collect();
        let total = entries.iter().map(|(_, w, _)| u64::from(*w)).sum();
        Self { entries, total }
    }

    pub(super) fn combined(layers: &[super::TerrainLayer], height: f32) -> Result<Self, String> {
        let mut entries = Vec::new();
        let mut total = 0;
        for layer in layers {
            for entry in &layer.palette.entries {
                if !(entry.2[1] * height).is_finite() {
                    return Err("terrain scale exceeds maximum height".into());
                }
                total += u64::from(entry.1);
                entries.push(entry.clone());
            }
        }
        Ok(Self { entries, total })
    }
    pub(super) fn entries(&self) -> impl Iterator<Item = (&str, u32, [f32; 2])> {
        self.entries.iter().map(|(id, w, s)| (id.as_ref(), *w, *s))
    }

    pub(super) fn new(
        mix: Vec<(String, u32)>,
        scales: Vec<[f32; 2]>,
        max_height: f32,
    ) -> Result<Self, String> {
        if !scales.is_empty() && scales.len() != mix.len() {
            return Err("expected one scale pair per mesh entry".into());
        }
        let mut ranges = scales.into_iter();
        let mut entries = Vec::with_capacity(mix.len());
        let mut total = 0_u64;
        for (mesh, weight) in mix {
            validate(&mesh, weight)?;
            total = total
                .checked_add(u64::from(weight))
                .ok_or("grass mesh weight overflow")?;
            let scale = ranges.next().unwrap_or([1., 1.]);
            if !(scale[0] > 0. && scale[0] <= scale[1] && (scale[1] * max_height).is_finite()) {
                return Err("expected positive ascending grass scale range".into());
            }
            entries.push((Arc::from(mesh), weight, scale));
        }
        Ok(Self { entries, total })
    }

    pub(super) fn meshes(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(id, _, _)| id.as_ref())
    }

    // Inclusive/exclusive ranges of the seeded mesh roll. Used to skip
    // grass-only candidates when building the persistent planting.
    pub(super) fn ranges(&self, keep: impl Fn(&str) -> bool) -> Vec<std::ops::Range<u64>> {
        let mut weight = 0u64;
        let bound = |w: u64| {
            u64::try_from((u128::from(w) << 32).div_ceil(u128::from(self.total)))
                .unwrap_or(u64::MAX)
        };
        self.entries()
            .filter_map(|(id, w, _)| {
                let start = weight;
                weight += u64::from(w);
                keep(id).then(|| bound(start)..bound(weight))
            })
            .collect()
    }

    pub(super) fn pick(&self, hash: u32) -> Option<(Arc<str>, f32)> {
        self.pick_with_max(hash)
            .map(|(mesh, scale, _)| (mesh, scale))
    }

    pub(super) fn pick_with_max(&self, hash: u32) -> Option<(Arc<str>, f32, f32)> {
        // Scale the entire 32-bit range so even large weights are reachable.
        let mut pick = (u128::from(hash) * u128::from(self.total)) >> 32;
        for (mesh, weight, [low, high]) in &self.entries {
            if pick < u128::from(*weight) {
                let [a, b, _, _] = super::mix(hash).to_le_bytes();
                let t = f32::from(u16::from_le_bytes([a, b])) / 65535.;
                return Some((Arc::clone(mesh), low + t * (high - low), *high));
            }
            pick -= u128::from(*weight);
        }
        None
    }

    pub(super) fn to_json(&self) -> Value {
        array(
            self.entries
                .iter()
                .map(|(id, weight, scale)| {
                    let mut entry = object([
                        ("mesh", Value::String(id.to_string())),
                        ("weight", int(i64::from(*weight))),
                    ]);
                    if scale.map(f32::to_bits) != [1_f32.to_bits(); 2] {
                        if let Value::Object(fields) = &mut entry {
                            fields.push(("scale".into(), super::zone::json(*scale)));
                        }
                    }
                    entry
                })
                .collect(),
        )
    }
}

pub(super) fn scales(value: &Value) -> Result<Vec<[f32; 2]>, String> {
    value
        .get("mix")
        .and_then(Value::as_array)
        .unwrap_or_default()
        .iter()
        .map(|entry| entry.get("scale").map_or(Ok([1., 1.]), super::zone::pair))
        .collect()
}
impl Grass {
    #[must_use]
    pub fn scales(&self, index: usize) -> Vec<[f32; 2]> {
        self.mixes
            .get(&index)
            .into_iter()
            .flat_map(|p| p.entries.iter().map(|e| e.2))
            .collect()
    }

    /// Weighted mesh IDs for this stroke. Unpainted indices and default
    /// tufts both return an empty list.
    #[must_use]
    pub fn mix(&self, index: usize) -> Vec<(String, u32)> {
        self.mixes
            .get(&index)
            .into_iter()
            .flat_map(|p| p.entries.iter())
            .map(|(id, weight, _)| (id.to_string(), *weight))
            .collect()
    }

    /// Each referenced mesh ID once, including paint outside the resident area.
    pub fn mesh_ids(&self) -> impl Iterator<Item = &str> {
        self.mixes
            .values()
            .flat_map(Palette::meshes)
            .collect::<BTreeSet<_>>()
            .into_iter()
    }

    /// Meshes used for procedural ground or canopy, excluding authored sites.
    pub fn procedural_mesh_ids(&self) -> impl Iterator<Item = &str> {
        self.mixes
            .iter()
            .filter(|(id, _)| !self.is_plant_layer(**id))
            .flat_map(|(_, palette)| palette.meshes())
            .collect::<BTreeSet<_>>()
            .into_iter()
    }
}
