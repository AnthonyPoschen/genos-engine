//! Triangles per level of detail against a budget.
//!
//! An object whose name ends `_lod<N>` is level N; every other object is
//! level 0. The triangle count of an object is the fan of its faces, as the
//! topology check counts it.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::Model;

/// One level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Level {
    pub lod: u32,
    pub objects: usize,
    pub triangles: usize,
}

/// The levels, lowest first, and the budget they were graded against.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Budget {
    pub levels: Vec<Level>,
    /// Level 0's triangle budget.
    pub budget: Option<usize>,
}

fn lod_of(name: &str) -> u32 {
    name.rsplit_once("_lod")
        .and_then(|(_, n)| n.parse().ok())
        .unwrap_or(0)
}

#[must_use]
pub fn check(model: &Model, budget: Option<usize>) -> Budget {
    let owner: BTreeMap<u64, u64> = model
        .objects
        .iter()
        .flat_map(|(&id, o)| o.vertices.iter().map(move |&v| (v, id)))
        .collect();
    let mut levels: BTreeMap<u32, (BTreeSet<u64>, usize)> = BTreeMap::new();
    for corners in model.faces.values() {
        let object = corners.first().and_then(|v| owner.get(v)).copied();
        let lod = object
            .and_then(|id| model.objects.get(&id))
            .map_or(0, |o| lod_of(&o.name));
        let entry = levels.entry(lod).or_default();
        entry.1 += corners.len().saturating_sub(2);
        entry.0.insert(object.unwrap_or(0));
    }
    Budget {
        levels: levels
            .into_iter()
            .map(|(lod, (objects, triangles))| Level {
                lod,
                objects: objects.len(),
                triangles,
            })
            .collect(),
        budget,
    }
}

impl Budget {
    /// Compact failures: level 0 over the budget, or a level with more triangles than the one before it.
    #[must_use]
    pub fn failures(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let (Some(limit), Some(first)) = (self.budget, self.levels.iter().find(|l| l.lod == 0)) {
            if first.triangles > limit {
                out.push(format!(
                    "LOD0 {} triangles over the budget of {limit}",
                    first.triangles
                ));
            }
        }
        for pair in self.levels.windows(2) {
            if pair[1].triangles >= pair[0].triangles {
                out.push(format!(
                    "LOD{} has {} triangles, not fewer than LOD{}'s {}",
                    pair[1].lod, pair[1].triangles, pair[0].lod, pair[0].triangles
                ));
            }
        }
        out
    }
}
