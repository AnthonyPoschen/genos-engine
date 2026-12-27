//! Weight filtering shared by the split and ordered neck passes.
use crate::{layer_gaps::Mesh, skin::Weights, Result};
use std::collections::HashSet;
/// # Errors
/// Rejects a rigid part referencing vertices outside the mesh.
pub fn rigid(mesh: &Mesh) -> Result<HashSet<u64>> {
    let mut ids = HashSet::new();
    for part in mesh.parts.keys().filter(|key| {
        [
            "helmet",
            "eyewear",
            "eyeball_l",
            "eyeball_r",
            "ear",
            "plate_front",
            "plate_back",
            "carrier_front",
            "carrier_back",
            "back",
        ]
        .iter()
        .any(|prefix| key.starts_with(prefix))
    }) {
        ids.extend(mesh.direct(part)?.iter().map(|&i| mesh.ids[i]));
    }
    Ok(ids)
}
#[must_use]
pub fn top(w: &Weights) -> Vec<(String, f64)> {
    let mut sorted: Vec<_> = w
        .iter()
        .filter(|(_, v)| **v > 1e-7)
        .map(|(k, v)| (k.clone(), *v))
        .collect();
    sorted.sort_by(|a, b| b.1.total_cmp(&a.1));
    sorted.truncate(4);
    let total = sorted.iter().map(|p| p.1).sum::<f64>();
    for pair in &mut sorted {
        pair.1 /= total;
    }
    sorted
}
