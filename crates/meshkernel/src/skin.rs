//! Bones, skin weights, weight smoothing, rigid part locks, twist bones,
//! and pose-space corrective blendshapes.

use std::collections::{BTreeMap, BTreeSet};

use genos_meshcheck::model::{Bone, CorrectiveShape, Influence};

use crate::bone_heat::solve_bone_heat;
use crate::vec3::{length, sub, V3};
use crate::Mesh;

/// The most bones one vertex may name (the source format's four).
pub const MAX_INFLUENCES: usize = 4;

/// Algorithm for [`Mesh::auto_weights_with`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeightMethod {
    /// Laplacian bone-heat diffusion with ray-visibility bone association.
    #[default]
    Heat,
    /// Straight-line inverse-squared-distance weights.
    Distance,
}

/// Distance from `p` to the segment `a`-`b`.
fn to_segment(p: V3, a: V3, b: V3) -> f64 {
    let ab = sub(b, a);
    let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
    let ap = sub(p, a);
    let t = if len2 < 1e-18 {
        0.0
    } else {
        ((ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / len2).clamp(0.0, 1.0)
    };
    length(sub(p, [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t]))
}

fn lerp3(a: V3, b: V3, t: f64) -> V3 {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn bone_segments(bones: &[Bone]) -> Vec<(String, Vec<(V3, V3)>)> {
    bones
        .iter()
        .map(|bone| {
            let mut list: Vec<(V3, V3)> = bones
                .iter()
                .filter(|o| o.parent.as_deref() == Some(bone.name.as_str()))
                .map(|c| (bone.position, c.position))
                .collect();
            if let Some(tail) = bone.tail {
                list = vec![(bone.position, tail)];
            }
            if list.is_empty() {
                list.push((bone.position, bone.position));
            }
            (bone.name.clone(), list)
        })
        .collect()
}

fn bone_end(bones: &[Bone], name: &str) -> Option<V3> {
    let bone = bones.iter().find(|b| b.name == name)?;
    if let Some(tail) = bone.tail {
        if length(sub(tail, bone.position)) > 1e-9 {
            return Some(tail);
        }
    }
    bones
        .iter()
        .find(|b| b.parent.as_deref() == Some(name))
        .map(|child| child.position)
}

impl Mesh {
    /// Add a bone at rest. Its segment runs to `tail`, or to its children when it has none.
    ///
    /// # Errors
    /// The name is empty or taken, or the parent is not a bone.
    pub fn add_bone(
        &mut self,
        name: &str,
        parent: Option<&str>,
        position: V3,
        tail: Option<V3>,
    ) -> Result<(), String> {
        if name.is_empty() || self.model.bones.iter().any(|b| b.name == name) {
            return Err(format!("bone {name:?} is empty or already there"));
        }
        if let Some(parent) = parent {
            if !self.model.bones.iter().any(|b| b.name == parent) {
                return Err(format!("parent bone {parent} does not exist"));
            }
        }
        self.model.bones.push(Bone {
            name: name.to_owned(),
            parent: parent.map(str::to_owned),
            position,
            tail,
            dqs_blend: 1.0,
        });
        Ok(())
    }

    /// Set the DQS/LBS blend factor of `name` (`1.0` = pure DQS, `0.0` = LBS).
    ///
    /// # Errors
    /// The bone does not exist, or `dqs_blend` is not finite or outside `0..=1`.
    pub fn set_bone_dqs_blend(&mut self, name: &str, dqs_blend: f64) -> Result<(), String> {
        if !dqs_blend.is_finite() || !(0.0..=1.0).contains(&dqs_blend) {
            return Err("dqs_blend must be a finite number in 0..=1".into());
        }
        let Some(bone) = self.model.bones.iter_mut().find(|b| b.name == name) else {
            return Err(format!("bone {name} does not exist"));
        };
        bone.dqs_blend = dqs_blend;
        Ok(())
    }

    /// Rename bone `from` to `to`: the bone, its children's parent, every
    /// weight on it, its corrective shapes and every clip track on it.
    ///
    /// # Errors
    /// There is no bone `from`, `to` is empty, or a bone named `to` exists.
    pub fn rename_bone(&mut self, from: &str, to: &str) -> Result<usize, String> {
        if to.is_empty() {
            return Err("a bone needs a name".into());
        }
        if !self.model.bones.iter().any(|b| b.name == from) {
            return Err(format!("no bone named {from}"));
        }
        if from != to && self.model.bones.iter().any(|b| b.name == to) {
            return Err(format!("a bone named {to} exists"));
        }
        let mut touched = 0;
        for bone in &mut self.model.bones {
            if bone.name == from {
                to.clone_into(&mut bone.name);
            }
            if bone.parent.as_deref() == Some(from) {
                bone.parent = Some(to.to_owned());
            }
        }
        for influences in self.model.weights.values_mut() {
            for influence in influences.iter_mut().filter(|i| i.bone == from) {
                to.clone_into(&mut influence.bone);
                touched += 1;
            }
        }
        for shape in &mut self.model.correctives {
            if let genos_meshcheck::model::Driver::Bone(driver) = &mut shape.driver {
                if driver.bone == from {
                    to.clone_into(&mut driver.bone);
                }
            }
        }
        for clip in self.clips.values_mut() {
            for track in clip.tracks.iter_mut().filter(|t| t.bone == from) {
                to.clone_into(&mut track.bone);
            }
        }
        Ok(touched)
    }

    /// Give bone `name` the parent `parent`, or make it a root with `None`.
    /// The rest positions stay; a clip turns it about its new parent from
    /// then on.
    ///
    /// # Errors
    /// Either bone is unknown, or the parent is the bone or one of its
    /// descendants.
    pub fn set_bone_parent(&mut self, name: &str, parent: Option<&str>) -> Result<(), String> {
        let parent_of = |bone: &str| {
            self.model
                .bones
                .iter()
                .find(|b| b.name == bone)
                .map(|b| b.parent.clone())
        };
        if parent_of(name).is_none() {
            return Err(format!("bone {name} does not exist"));
        }
        if let Some(parent) = parent {
            let mut at = Some(parent.to_owned());
            for _ in 0..=self.model.bones.len() {
                let Some(bone) = at else { break };
                if bone == name {
                    return Err(format!(
                        "{parent} is {name} or below it; a bone cannot be its own ancestor"
                    ));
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
    pub fn set_weights(
        &mut self,
        vertices: &[u64],
        influences: &[(String, f64)],
    ) -> Result<(), String> {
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
            let list = influences
                .iter()
                .map(|(bone, weight)| Influence {
                    bone: bone.clone(),
                    weight: *weight,
                })
                .collect();
            self.model.weights.insert(*id, list);
        }
        Ok(())
    }

    /// Weight vertices automatically using Laplacian bone-heat diffusion.
    /// `vertices` empty means every vertex a face uses.
    ///
    /// # Errors
    /// The mesh has no bones, `count` is not 1 to [`MAX_INFLUENCES`], or a vertex does not exist.
    pub fn auto_weights(&mut self, vertices: &[u64], count: usize) -> Result<usize, String> {
        self.auto_weights_with(vertices, count, WeightMethod::Heat)
    }

    /// Weight vertices automatically using the chosen `method` (`Heat` or `Distance`).
    /// `vertices` empty means every vertex a face uses.
    ///
    /// # Errors
    /// The mesh has no bones, `count` is not 1 to [`MAX_INFLUENCES`], or a vertex does not exist.
    pub fn auto_weights_with(
        &mut self,
        vertices: &[u64],
        count: usize,
        method: WeightMethod,
    ) -> Result<usize, String> {
        if self.model.bones.is_empty() {
            return Err("the mesh has no bones".into());
        }
        if count == 0 || count > MAX_INFLUENCES {
            return Err(format!("count is 1 to {MAX_INFLUENCES}"));
        }
        let ids: Vec<u64> = if vertices.is_empty() {
            self.model
                .faces
                .values()
                .flatten()
                .copied()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        } else {
            for &id in vertices {
                self.position(id)?;
            }
            vertices.to_vec()
        };
        let segments = bone_segments(&self.model.bones);
        match method {
            WeightMethod::Heat => Ok(solve_bone_heat(self, &ids, &segments, count)),
            WeightMethod::Distance => {
                let mut done = 0;
                for id in ids {
                    let at = self.position(id)?;
                    let mut near: Vec<(f64, &str)> = segments
                        .iter()
                        .map(|(name, list)| {
                            (
                                list.iter()
                                    .map(|(a, b)| to_segment(at, *a, *b))
                                    .fold(f64::INFINITY, f64::min),
                                name.as_str(),
                            )
                        })
                        .collect();
                    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
                    near.truncate(count);
                    let raw: Vec<f64> = near.iter().map(|(d, _)| 1.0 / (d * d + 1e-9)).collect();
                    let total: f64 = raw.iter().sum();
                    let list = near
                        .iter()
                        .zip(&raw)
                        .map(|((_, bone), r)| Influence {
                            bone: (*bone).to_owned(),
                            weight: r / total,
                        })
                        .collect();
                    self.model.weights.insert(id, list);
                    done += 1;
                }
                Ok(done)
            }
        }
    }

    /// Diffuse vertex bone weights along mesh edges, respecting [`MAX_INFLUENCES`]
    /// and normalizing each vertex's weights to sum to 1.0.
    /// `vertices` empty means every vertex used by a face.
    ///
    /// # Errors
    /// A vertex does not exist, or `strength` is not finite or outside `0..=1`.
    pub fn smooth_weights(
        &mut self,
        vertices: &[u64],
        steps: usize,
        strength: f64,
    ) -> Result<usize, String> {
        if !strength.is_finite() || !(0.0..=1.0).contains(&strength) {
            return Err("strength must be a finite number in 0..=1".into());
        }
        let targets: Vec<u64> = if vertices.is_empty() {
            self.model
                .faces
                .values()
                .flatten()
                .copied()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        } else {
            for &id in vertices {
                self.position(id)?;
            }
            vertices.iter().copied().collect::<BTreeSet<_>>().into_iter().collect()
        };
        if steps == 0 || strength <= 0.0 || targets.is_empty() {
            return Ok(targets.len());
        }
        let mut neighbors: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        for corners in self.model.faces.values() {
            for i in 0..corners.len() {
                let a = corners[i];
                let b = corners[(i + 1) % corners.len()];
                if a != b {
                    neighbors.entry(a).or_default().insert(b);
                    neighbors.entry(b).or_default().insert(a);
                }
            }
        }
        for _ in 0..steps {
            let snapshot = self.model.weights.clone();
            let mut updates: Vec<(u64, Vec<Influence>)> = Vec::with_capacity(targets.len());
            for &vid in &targets {
                let Some(nbs) = neighbors.get(&vid) else {
                    continue;
                };
                let mut avg: BTreeMap<&str, f64> = BTreeMap::new();
                let mut nb_count = 0usize;
                for nb in nbs {
                    if let Some(list) = snapshot.get(nb).filter(|l| !l.is_empty()) {
                        nb_count += 1;
                        for inf in list {
                            *avg.entry(inf.bone.as_str()).or_insert(0.0) += inf.weight;
                        }
                    }
                }
                if nb_count == 0 {
                    continue;
                }
                let denom = f64::from(u32::try_from(nb_count).unwrap_or(1));
                for val in avg.values_mut() {
                    *val /= denom;
                }
                let mut blended: BTreeMap<&str, f64> = BTreeMap::new();
                if let Some(cur) = snapshot.get(&vid).filter(|l| !l.is_empty()) {
                    for inf in cur {
                        *blended.entry(inf.bone.as_str()).or_insert(0.0) +=
                            inf.weight * (1.0 - strength);
                    }
                    for (bone, w) in avg {
                        *blended.entry(bone).or_insert(0.0) += w * strength;
                    }
                } else {
                    blended = avg;
                }
                let mut ranked: Vec<(&str, f64)> = blended
                    .into_iter()
                    .filter(|(_, w)| *w > 1e-9)
                    .collect();
                ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
                ranked.truncate(MAX_INFLUENCES);
                let total: f64 = ranked.iter().map(|(_, w)| *w).sum();
                if total > 1e-18 {
                    let list = ranked
                        .into_iter()
                        .map(|(bone, w)| Influence {
                            bone: bone.to_owned(),
                            weight: w / total,
                        })
                        .collect();
                    updates.push((vid, list));
                }
            }
            for (vid, list) in updates {
                self.model.weights.insert(vid, list);
            }
        }
        Ok(targets.len())
    }

    /// Lock every vertex in `part` (and its descendant parts when `descendants` is true)
    /// to 100% rigid weight (`1.0`) on `bone`.
    ///
    /// # Errors
    /// The part or bone does not exist.
    pub fn lock_part_bone(
        &mut self,
        part: &str,
        bone: &str,
        descendants: bool,
    ) -> Result<usize, String> {
        if !self.model.bones.iter().any(|b| b.name == bone) {
            return Err(format!("bone {bone} does not exist"));
        }
        let ids = self.part_vertices(part, descendants)?;
        let mut locked = 0usize;
        for id in ids {
            if self.model.vertices.contains_key(&id) {
                self.model.weights.insert(
                    id,
                    vec![Influence {
                        bone: bone.to_owned(),
                        weight: 1.0,
                    }],
                );
                locked += 1;
            }
        }
        Ok(locked)
    }

    /// Insert `clavicle_l/r`, `upper_arm_twist_l/r`, and `forearm_twist_l/r` bones
    /// into an existing humanoid rig. Existing twist/clavicle bones are skipped so
    /// repeated calls are idempotent.
    ///
    /// # Errors
    /// The rig has neither `upper_arm_l/r` nor `forearm_l/r` (or `lower_arm_l/r`).
    pub fn humanoid_twist_bones(&mut self) -> Result<Vec<String>, String> {
        let mut added = Vec::new();
        let mut found_arm = false;
        for side in ["l", "r"] {
            let upper_name = format!("upper_arm_{side}");
            if let Some(upper) = self.model.bones.iter().find(|b| b.name == upper_name).cloned() {
                found_arm = true;
                let clav_name = format!("clavicle_{side}");
                if !self.model.bones.iter().any(|b| b.name == clav_name) {
                    let parent_name = upper.parent.clone();
                    let anchor = parent_name
                        .as_deref()
                        .and_then(|p| self.model.bones.iter().find(|b| b.name == p))
                        .map_or([0.0, upper.position[1], upper.position[2]], |p| {
                            p.tail.unwrap_or(p.position)
                        });
                    let clav_pos = lerp3(anchor, upper.position, 0.25);
                    self.add_bone(
                        &clav_name,
                        parent_name.as_deref(),
                        clav_pos,
                        Some(upper.position),
                    )?;
                    self.set_bone_parent(&upper_name, Some(&clav_name))?;
                    added.push(clav_name);
                }
                let twist_name = format!("upper_arm_twist_{side}");
                if !self.model.bones.iter().any(|b| b.name == twist_name) {
                    if let Some(end) = bone_end(&self.model.bones, &upper_name) {
                        let mid = lerp3(upper.position, end, 0.5);
                        self.add_bone(&twist_name, Some(&upper_name), mid, Some(end))?;
                        added.push(twist_name);
                    }
                }
            }
            let forearm_name = {
                let primary = format!("forearm_{side}");
                if self.model.bones.iter().any(|b| b.name == primary) {
                    Some(primary)
                } else {
                    let alt = format!("lower_arm_{side}");
                    self.model.bones.iter().any(|b| b.name == alt).then_some(alt)
                }
            };
            if let Some(forearm_name) = forearm_name {
                found_arm = true;
                let twist_name = format!("forearm_twist_{side}");
                if !self.model.bones.iter().any(|b| b.name == twist_name) {
                    if let Some(forearm) = self
                        .model
                        .bones
                        .iter()
                        .find(|b| b.name == forearm_name)
                        .cloned()
                    {
                        if let Some(end) = bone_end(&self.model.bones, &forearm_name) {
                            let mid = lerp3(forearm.position, end, 0.5);
                            self.add_bone(&twist_name, Some(&forearm_name), mid, Some(end))?;
                            added.push(twist_name);
                        }
                    }
                }
            }
        }
        if !found_arm {
            return Err(
                "no humanoid arm bones (upper_arm_l/r or forearm_l/r) found on the rig".into(),
            );
        }
        Ok(added)
    }

    /// Add or replace a corrective blendshape: driven by one bone's rotation,
    /// or a slot shape driven by the equipped slot options that name it.
    ///
    /// # Errors
    /// The name is empty, the bone does not exist, the axis is zero or non-finite,
    /// `trigger_deg` is zero or non-finite, `falloff_deg` is negative or non-finite,
    /// or a delta names a missing vertex or non-finite offset.
    pub fn add_corrective_shape(&mut self, mut shape: CorrectiveShape) -> Result<(), String> {
        if shape.name.trim().is_empty() {
            return Err("a corrective shape needs a name".into());
        }
        if let genos_meshcheck::model::Driver::Bone(driver) = &mut shape.driver {
            if !self.model.bones.iter().any(|b| b.name == driver.bone) {
                return Err(format!("bone {} does not exist", driver.bone));
            }
            if driver.axis.iter().any(|v| !v.is_finite()) {
                return Err("corrective axis must have finite components".into());
            }
            let axis_len = length(driver.axis);
            if axis_len <= 1e-12 {
                return Err("corrective axis must be non-zero".into());
            }
            driver.axis = driver.axis.map(|c| c / axis_len);
            if !driver.trigger_deg.is_finite() || driver.trigger_deg.abs() <= 1e-9 {
                return Err("trigger_deg must be a non-zero finite angle in degrees".into());
            }
            if !driver.falloff_deg.is_finite() || driver.falloff_deg < 0.0 {
                return Err("falloff_deg must be a finite non-negative angle in degrees".into());
            }
        }
        for (&vid, delta) in &shape.deltas {
            self.position(vid)?;
            if delta.iter().any(|v| !v.is_finite()) {
                return Err(format!("delta for vertex {vid} must be finite"));
            }
        }
        if let Some(existing) = self
            .model
            .correctives
            .iter_mut()
            .find(|c| c.name == shape.name)
        {
            *existing = shape;
        } else {
            self.model.correctives.push(shape);
        }
        Ok(())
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
                *sum.entry(influence.bone.as_str()).or_default() +=
                    influence.weight * (share / denom);
            }
        }
        let target: f64 = sum.values().sum();
        let mut ranked: Vec<(&str, f64)> = sum.into_iter().collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        ranked.truncate(MAX_INFLUENCES);
        let kept: f64 = ranked.iter().map(|(_, weight)| *weight).sum();
        let fix = if kept > 0.0 { target / kept } else { 1.0 };
        Some(
            ranked
                .into_iter()
                .map(|(bone, weight)| Influence {
                    bone: bone.to_owned(),
                    weight: weight * fix,
                })
                .collect(),
        )
    }
}
