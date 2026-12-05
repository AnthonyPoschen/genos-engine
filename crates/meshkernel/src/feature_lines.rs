//! Feature lines: edges that carry a crease on purpose, such as a lip
//! parting line laid by `outline_patch`, a groove pressed by the knife, or
//! a crease marked by hand. They are saved with the document, so a later
//! `surface_quality` with `exclude_intended` can leave them, and the
//! vertices beside them, out of its roughness and bump counts: an intended
//! line is detail, not damage.

use std::collections::BTreeSet;

use genos_json::{array, int, Value};

use crate::Mesh;

fn pair(a: u64, b: u64) -> [u64; 2] {
    if a < b {
        [a, b]
    } else {
        [b, a]
    }
}

impl Mesh {
    /// Mark `edges` (vertex id pairs, either order) as intended feature lines.
    pub fn mark_feature_edges(&mut self, edges: impl IntoIterator<Item = [u64; 2]>) {
        self.feature_lines.extend(
            edges
                .into_iter()
                .filter(|e| e[0] != e[1])
                .map(|e| pair(e[0], e[1])),
        );
    }

    /// Mark the chain `path` (consecutive vertices) as a feature line.
    pub fn mark_feature_path(&mut self, path: &[u64]) {
        self.mark_feature_edges(path.windows(2).map(|w| [w[0], w[1]]).collect::<Vec<_>>());
    }

    /// The feature-line edges whose vertices still exist.
    #[must_use]
    pub fn live_feature_edges(&self) -> Vec<[u64; 2]> {
        self.feature_lines
            .iter()
            .filter(|e| e.iter().all(|v| self.model.vertices.contains_key(v)))
            .copied()
            .collect()
    }

    /// The vertices on feature lines and their immediate neighbours.
    #[must_use]
    pub fn feature_zone(&self) -> BTreeSet<u64> {
        let on: BTreeSet<u64> = self.live_feature_edges().into_iter().flatten().collect();
        let mut zone = on.clone();
        for corners in self.model.faces.values() {
            if corners.iter().any(|v| on.contains(v)) {
                zone.extend(corners.iter().copied());
            }
        }
        zone
    }
}

/// The feature lines as saved: a list of `[a, b]`.
#[must_use]
pub fn features_value(mesh: &Mesh) -> Value {
    let id = |v: u64| int(i64::try_from(v).unwrap_or(i64::MAX));
    array(
        mesh.feature_lines
            .iter()
            .map(|e| array(vec![id(e[0]), id(e[1])]))
            .collect(),
    )
}

/// Read saved feature lines, if any.
///
/// # Errors
/// An entry that is not two vertex ids.
pub fn features_from(value: &Value, mesh: &mut Mesh) -> Result<(), String> {
    let Some(list) = value.get("feature_lines").and_then(Value::as_array) else {
        return Ok(());
    };
    for entry in list {
        let ids: Vec<u64> = entry
            .as_array()
            .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_u64).collect());
        let [a, b] = ids[..] else {
            return Err("a feature line is [vertex, vertex]".into());
        };
        mesh.mark_feature_edges([[a, b]]);
    }
    Ok(())
}
