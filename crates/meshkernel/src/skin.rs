//! Bones and skin weights.

use std::collections::{BTreeMap, BTreeSet};

use genos_meshcheck::model::{Bone, Influence};

use crate::vec3::{length, sub, V3};
use crate::Mesh;

/// The most bones one vertex may name (the source format's four).
pub const MAX_INFLUENCES: usize = 4;

/// Distance from `p` to the segment `a`-`b`.
fn to_segment(p: V3, a: V3, b: V3) -> f64 {
    let ab = sub(b, a);
    let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    let ap = sub(p, a);
    let t = if len2 < 1e-18 { 0.0 } else { ((ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / len2).clamp(0.0, 1.0) };
    length(sub(p, [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t]))
}

impl Mesh {
    /// Add a bone at rest. Its segment runs to `tail`, or to its children when it has none.
    ///
    /// # Errors
    /// The name is empty or taken, or the parent is not a bone.
    pub fn add_bone(&mut self, name: &str, parent: Option<&str>, position: V3, tail: Option<V3>) -> Result<(), String> {
        if name.is_empty() || self.model.bones.iter().any(|b| b.name == name) {
            return Err(format!("bone {name:?} is empty or already there"));
        }
        if let Some(parent) = parent {
            if !self.model.bones.iter().any(|b| b.name == parent) {
                return Err(format!("parent bone {parent} does not exist"));
            }
        }
        self.model.bones.push(Bone { name: name.to_owned(), parent: parent.map(str::to_owned), position, tail });
        Ok(())
    }

    /// Give bone `name` the parent `parent`, or make it a root with `None`.
    /// The rest positions stay; a clip turns it about its new parent from
    /// then on.
    ///
    /// # Errors
    /// Either bone is unknown, or the parent is the bone or one of its
    /// descendants.
    pub fn set_bone_parent(&mut self, name: &str, parent: Option<&str>) -> Result<(), String> {
        let parent_of = |bone: &str| self.model.bones.iter().find(|b| b.name == bone).map(|b| b.parent.clone());
        if parent_of(name).is_none() {
            return Err(format!("bone {name} does not exist"));
        }
        if let Some(parent) = parent {
            let mut at = Some(parent.to_owned());
            for _ in 0..=self.model.bones.len() {
                let Some(bone) = at else { break };
                if bone == name {
                    return Err(format!("{parent} is {name} or below it; a bone cannot be its own ancestor"));
                }
                at = parent_of(&bone).ok_or_else(|| format!("bone {bone} does not exist"))?;
            }
        }
        if let Some(bone) = self.model.bones.iter_mut().find(|b| b.name == name) {
            bone.parent = parent.map(str::to_owned);
        }
        Ok(())
    }

    /// Move bone `name` to a new rest `position` (and optional `tail`).
    ///
    /// # Errors
    /// The bone does not exist.
    pub fn move_bone(&mut self, name: &str, position: V3, tail: Option<V3>) -> Result<(), String> {
        let Some(bone) = self.model.bones.iter_mut().find(|b| b.name == name) else {
            return Err(format!("bone {name} does not exist"));
        };
        bone.position = position;
        if let Some(tail) = tail {
            bone.tail = Some(tail);
        }
        Ok(())
    }

    /// Set the weights of vertices to `influences` (bone, weight).
    ///
    /// # Errors
    /// A vertex or bone does not exist, there are none or more than
    /// [`MAX_INFLUENCES`], a weight is negative, or they do not sum to 1.
    pub fn set_weights(&mut self, vertices: &[u64], influences: &[(String, f64)]) -> Result<(), String> {
        for id in vertices {
            self.position(*id)?;
        }
        if influences.is_empty() || influences.len() > MAX_INFLUENCES {
            return Err(format!("give 1 to {MAX_INFLUENCES} influences"));
        }
        let mut seen = BTreeSet::new();
        for (bone, weight) in influences {
            if !self.model.bones.iter().any(|b| &b.name == bone) {
                return Err(format!("bone {bone} does not exist"));
            }
            if !seen.insert(bone) || weight.is_nan() || *weight < 0.0 {
                return Err(format!("the weight for {bone} is repeated or negative"));
            }
        }
        let total: f64 = influences.iter().map(|(_, w)| w).sum();
        if (total - 1.0).abs() > 1e-6 {
            return Err(format!("the weights sum to {total}, not 1"));
        }
        for id in vertices {
            let list = influences.iter().map(|(bone, weight)| Influence { bone: bone.clone(), weight: *weight }).collect();
            self.model.weights.insert(*id, list);
        }
        Ok(())
    }

    /// Weight vertices to the `count` nearest bones (by distance to the
    /// bone's segment), each by one over the squared distance, to sum to 1.
    /// `vertices` empty means every vertex a face uses. The heaviest bone is
    /// then always the nearest, so the skin check's nearest-bone test passes.
    ///
    /// # Errors
    /// The mesh has no bones, `count` is not 1 to [`MAX_INFLUENCES`], or a vertex does not exist.
    pub fn auto_weights(&mut self, vertices: &[u64], count: usize) -> Result<usize, String> {
        if self.model.bones.is_empty() {
            return Err("the mesh has no bones".into());
        }
        if count == 0 || count > MAX_INFLUENCES {
            return Err(format!("count is 1 to {MAX_INFLUENCES}"));
        }
        let ids: Vec<u64> = if vertices.is_empty() {
            self.model.faces.values().flatten().copied().collect::<BTreeSet<_>>().into_iter().collect()
        } else {
            vertices.to_vec()
        };
        let segments: Vec<(String, Vec<(V3, V3)>)> = self
            .model
            .bones
            .iter()
            .map(|bone| {
                let mut list: Vec<(V3, V3)> = self.model.bones.iter().filter(|o| o.parent.as_deref() == Some(bone.name.as_str())).map(|c| (bone.position, c.position)).collect();
                if let Some(tail) = bone.tail {
                    list = vec![(bone.position, tail)];
                }
                if list.is_empty() {
                    list.push((bone.position, bone.position));
                }
                (bone.name.clone(), list)
            })
            .collect();
        let mut done = 0;
        for id in ids {
            let at = self.position(id)?;
            let mut near: Vec<(f64, &str)> = segments
                .iter()
                .map(|(name, list)| (list.iter().map(|(a, b)| to_segment(at, *a, *b)).fold(f64::INFINITY, f64::min), name.as_str()))
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
            near.truncate(count);
            let raw: Vec<f64> = near.iter().map(|(d, _)| 1.0 / (d * d + 1e-9)).collect();
            let total: f64 = raw.iter().sum();
            let list = near.iter().zip(&raw).map(|((_, bone), r)| Influence { bone: (*bone).to_owned(), weight: r / total }).collect();
            self.model.weights.insert(id, list);
            done += 1;
        }
        Ok(done)
    }

    /// Influences of a vertex that sits among `parts`, each `(vertex, share)`.
    /// Only vertices that already have weights contribute, in proportion to
    /// their share; the result is the strongest [`MAX_INFLUENCES`], rescaled
    /// to the same total. `None` when no part is weighted.
    pub(crate) fn mix_weights(&self, parts: &[(u64, f64)]) -> Option<Vec<Influence>> {
        let skinned: Vec<(&Vec<Influence>, f64)> = parts
            .iter()
            .filter_map(|(id, share)| self.model.weights.get(id).map(|list| (list, *share)))
            .filter(|(_, share)| *share > 0.0)
            .collect();
        if skinned.is_empty() {
            return None;
        }
        let denom: f64 = skinned.iter().map(|(_, share)| *share).sum();
        if denom <= 0.0 {
            return None;
        }
        let mut sum: BTreeMap<&str, f64> = BTreeMap::new();
        for (influences, share) in &skinned {
            for influence in *influences {
                *sum.entry(influence.bone.as_str()).or_default() += influence.weight * (share / denom);
            }
        }
        let target: f64 = sum.values().sum();
        let mut ranked: Vec<(&str, f64)> = sum.into_iter().collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        ranked.truncate(MAX_INFLUENCES);
        let kept: f64 = ranked.iter().map(|(_, weight)| *weight).sum();
        let fix = if kept > 0.0 { target / kept } else { 1.0 };
        Some(ranked.into_iter().map(|(bone, weight)| Influence { bone: bone.to_owned(), weight: weight * fix }).collect())
    }
}
