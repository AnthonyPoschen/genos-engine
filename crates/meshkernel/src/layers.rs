//! Clothing slots: named layers in a fixed inside-to-outside order, each
//! with alternative parts and one active, all on the one rig. The layer
//! check finds inner vertices that poke through an outer layer, and the fix
//! pushes them back in along their normals with a minimum gap.
//!
//! Coverage is partial by design: an inner vertex only counts against an
//! outer layer when that layer is within `reach` of it along its normal, so a
//! shirt may show around a vest without being reported.

use std::collections::{BTreeMap, BTreeSet};

use crate::bvh::{triangles_from_faces, TriBvh};
use crate::vec3::{add, scale, V3};
use crate::Mesh;

/// One clothing slot.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub name: String,
    /// Inside to outside: the body is 0, an undershirt 1, a vest 3.
    pub order: u32,
    /// Part names that can fill the slot.
    pub alternatives: Vec<String>,
    /// The part shown, one of the alternatives.
    pub active: Option<String>,
}

/// One pair across the rest pose and every sampled pose.
#[derive(Clone, Debug, PartialEq)]
pub struct PairReport {
    pub rest: Penetration,
    /// Poses checked besides rest.
    pub poses: usize,
    /// The sampled pose with the most penetrating vertices, and its result.
    pub worst_pose: Option<(String, Penetration)>,
    /// Of those, the worst clip frame (`clip@time`): what a player sees,
    /// where a stress pose is only a bone turned past where a clip takes it.
    pub worst_clip_frame: Option<(String, Penetration)>,
}

/// Which poses a posed layer check judges besides rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Poses {
    /// The one-bone stress poses and every clip key.
    All,
    /// Every clip key: the frames a player sees.
    Clips,
    /// None: rest only.
    Rest,
}

/// What the layer check found for one inner, outer pair.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Penetration {
    pub inner: String,
    pub outer: String,
    /// Inner vertices outside the outer layer where it covers them.
    pub vertices: Vec<u64>,
    pub max_depth: f64,
    /// Inner faces the outer layer covers on every corner, which can be culled.
    pub occluded_faces: Vec<u64>,
}

struct PairAcc {
    rest: Penetration,
    covered: BTreeSet<u64>,
    worst: Option<(String, Penetration)>,
    worst_clip: Option<(String, Penetration)>,
}

impl Mesh {
    /// Add or replace a slot.
    ///
    /// # Errors
    /// An empty name, an alternative that is not a part, or an active part
    /// that is not one of the alternatives.
    pub fn set_slot(&mut self, slot: Slot) -> Result<(), String> {
        if slot.name.is_empty() {
            return Err("a slot needs a name".into());
        }
        if let Some(missing) = slot
            .alternatives
            .iter()
            .find(|p| !self.parts.contains_key(*p))
        {
            return Err(format!("no part named {missing}"));
        }
        if let Some(active) = &slot.active {
            if !slot.alternatives.contains(active) {
                return Err(format!(
                    "{active} is not an alternative of slot {}",
                    slot.name
                ));
            }
        }
        self.slots.insert(slot.name.clone(), slot);
        Ok(())
    }

    /// Drop the slot `name`. Its parts stay on the mesh.
    ///
    /// # Errors
    /// No slot of that name.
    pub fn remove_slot(&mut self, name: &str) -> Result<(), String> {
        self.slots.remove(name).map(|_| ()).ok_or_else(|| format!("no slot named {name}"))
    }

    /// Make `part` the active alternative of `slot`.
    ///
    /// # Errors
    /// Unknown slot, or a part that is not one of its alternatives.
    pub fn set_active(&mut self, slot: &str, part: &str) -> Result<(), String> {
        let s = self
            .slots
            .get_mut(slot)
            .ok_or_else(|| format!("no slot named {slot}"))?;
        if !s.alternatives.iter().any(|p| p == part) {
            return Err(format!("{part} is not an alternative of slot {slot}"));
        }
        s.active = Some(part.to_owned());
        Ok(())
    }

    /// The active parts, inside to outside, ties by slot name.
    #[must_use]
    pub fn active_layers(&self) -> Vec<(u32, String)> {
        let mut out: Vec<(u32, String)> = self
            .slots
            .values()
            .filter_map(|s| s.active.clone().map(|p| (s.order, p)))
            .collect();
        out.sort();
        out
    }

    pub(crate) fn part_faces(&self, part: &str) -> Result<Vec<u64>, String> {
        let vertices = self.part_vertices(part, true)?;
        Ok(self
            .model
            .faces
            .iter()
            .filter(|(_, c)| !c.is_empty() && c.iter().all(|v| vertices.contains(v)))
            .map(|(id, _)| *id)
            .collect())
    }

    fn outer_bvh(&self, outer: &str, positions: &BTreeMap<u64, V3>) -> Result<TriBvh, String> {
        let outer_faces = self.part_faces(outer)?;
        Ok(TriBvh::build(triangles_from_faces(self, &outer_faces, positions)))
    }

    /// Check one inner part against one outer part, at `positions` (the rest
    /// pose, or a sampled pose). `reach` is how far along the normal the outer
    /// layer counts as covering.
    ///
    /// # Errors
    /// An unknown part.
    pub fn penetration(
        &self,
        inner: &str,
        outer: &str,
        reach: f64,
        positions: &BTreeMap<u64, V3>,
    ) -> Result<Penetration, String> {
        let bvh = self.outer_bvh(outer, positions)?;
        self.scan_with_bvh(inner, outer, reach, positions, &bvh, None).map(|(found, _)| found)
    }

    /// As [`Mesh::penetration`], reusing a prebuilt `outer_bvh`, judging only
    /// the inner vertices in `only` when it is given, and also returning the
    /// inner vertices the outer layer covers there.
    fn scan_with_bvh(
        &self,
        inner: &str,
        outer: &str,
        reach: f64,
        positions: &BTreeMap<u64, V3>,
        outer_bvh: &TriBvh,
        only: Option<&BTreeSet<u64>>,
    ) -> Result<(Penetration, BTreeSet<u64>), String> {
        if reach.is_nan() || reach <= 0.0 {
            return Err(format!("reach is how far behind an inner vertex the outer layer is looked for, above 0; got {reach}"));
        }
        let mut inner_vertices = self.part_vertices(inner, true)?;
        if let Some(only) = only {
            inner_vertices.retain(|v| only.contains(v));
        }
        let normals = self.normals_posed(&inner_vertices, positions);
        let ray_limit = reach * (1.0 + 1e-9) + 1e-9;
        let mut vertices = Vec::new();
        let mut penetrating = BTreeSet::new();
        let mut covered = BTreeSet::new();
        let mut max_depth = 0.0_f64;
        for (v, n) in &normals {
            let Some(&p) = positions.get(v) else { continue };
            let ahead = outer_bvh.ray_hit(p, *n, ray_limit).map_or(f64::INFINITY, |h| h.t);
            let behind = outer_bvh
                .ray_hit(p, scale(*n, -1.0), ray_limit)
                .map_or(f64::INFINITY, |h| h.t);
            if behind <= reach && behind < ahead {
                vertices.push(*v);
                penetrating.insert(*v);
                max_depth = max_depth.max(behind);
                covered.insert(*v);
            } else if ahead <= reach {
                covered.insert(*v);
            }
        }
        let occluded_faces = self
            .part_faces(inner)?
            .into_iter()
            .filter(|f| {
                self.model.faces.get(f).is_some_and(|c| {
                    c.iter()
                        .all(|v| covered.contains(v) && !penetrating.contains(v))
                })
            })
            .collect();
        let found = Penetration {
            inner: inner.to_owned(),
            outer: outer.to_owned(),
            vertices,
            max_depth,
            occluded_faces,
        };
        Ok((found, covered))
    }

    /// Every active inner, outer pair at rest.
    ///
    /// # Errors
    /// An active part that no longer exists.
    pub fn layer_check(&self, reach: f64) -> Result<Vec<Penetration>, String> {
        let layers = self.active_layers();
        let rest = &self.model.vertices;
        let mut bvhs: BTreeMap<String, TriBvh> = BTreeMap::new();
        for (_, outer) in layers.iter().skip(1) {
            if !bvhs.contains_key(outer) {
                bvhs.insert(outer.clone(), self.outer_bvh(outer, rest)?);
            }
        }
        let mut out = Vec::new();
        for (i, (_, inner)) in layers.iter().enumerate() {
            for (_, outer) in layers.iter().skip(i + 1) {
                let bvh = &bvhs[outer];
                let (found, _) = self.scan_with_bvh(inner, outer, reach, rest, bvh, None)?;
                out.push(found);
            }
        }
        Ok(out)
    }

    /// Every active pair at rest and in the poses `poses` names: each
    /// one-bone stress pose (`genos_meshcheck::skin::sampled_poses`) and
    /// every key of every clip (named `clip@time`).
    ///
    /// In a pose only the inner vertices the outer layer covers at rest are
    /// judged. A sleeve outside the vest at rest, where the arm hangs past
    /// the armhole, lies against the vest's side when the arm comes down;
    /// that is the outfit worn, not the sleeve through the vest.
    ///
    /// # Errors
    /// An active part that no longer exists.
    pub fn layer_check_posed(&self, reach: f64, poses: Poses) -> Result<Vec<PairReport>, String> {
        let wanted = poses;
        let mut poses = if wanted == Poses::All { genos_meshcheck::skin::sampled_poses(&self.model) } else { Vec::new() };
        let stress = poses.len();
        if wanted != Poses::Rest {
            poses.extend(self.clip_frames());
        }
        let layers = self.active_layers();
        let rest_positions = &self.model.vertices;
        let mut rest_bvhs: BTreeMap<String, TriBvh> = BTreeMap::new();
        for (_, outer) in layers.iter().skip(1) {
            if !rest_bvhs.contains_key(outer) {
                rest_bvhs.insert(outer.clone(), self.outer_bvh(outer, rest_positions)?);
            }
        }
        let mut pairs: Vec<PairAcc> = Vec::new();
        for (i, (_, inner)) in layers.iter().enumerate() {
            for (_, outer) in layers.iter().skip(i + 1) {
                let (rest, covered) = self.scan_with_bvh(inner, outer, reach, rest_positions, &rest_bvhs[outer], None)?;
                pairs.push(PairAcc { rest, covered, worst: None, worst_clip: None });
            }
        }
        for (k, (name, positions)) in poses.iter().enumerate() {
            let mut pose_bvhs: BTreeMap<String, TriBvh> = BTreeMap::new();
            for acc in &mut pairs {
                if acc.covered.is_empty() {
                    continue;
                }
                if !pose_bvhs.contains_key(&acc.rest.outer) {
                    pose_bvhs.insert(acc.rest.outer.clone(), self.outer_bvh(&acc.rest.outer, positions)?);
                }
                let (found, _) = self.scan_with_bvh(&acc.rest.inner, &acc.rest.outer, reach, positions, &pose_bvhs[&acc.rest.outer], Some(&acc.covered))?;
                if found.vertices.is_empty() {
                    continue;
                }
                if k >= stress {
                    keep_worst(&mut acc.worst_clip, name, &found);
                }
                keep_worst(&mut acc.worst, name, &found);
            }
        }
        Ok(pairs
            .into_iter()
            .map(|acc| PairReport {
                rest: acc.rest,
                poses: poses.len(),
                worst_pose: acc.worst,
                worst_clip_frame: acc.worst_clip,
            })
            .collect())
    }

    /// Push each inner vertex that pokes through `outer` back inside along
    /// its normal, to `gap` under the outer surface. Returns how many moved.
    ///
    /// # Errors
    /// Unknown parts, or a gap that is negative.
    pub fn push_inside(
        &mut self,
        inner: &str,
        outer: &str,
        reach: f64,
        gap: f64,
    ) -> Result<usize, String> {
        if gap.is_nan() || gap < 0.0 {
            return Err("the gap cannot be negative".into());
        }
        for (a, b) in [(inner, outer), (outer, inner)] {
            if self.part_is_within(b, a) {
                return Err(format!("{b} is {a} or inside it, so {a} would be pushed into itself; name the leaf parts"));
            }
        }
        let bvh = self.outer_bvh(outer, &self.model.vertices)?;
        let (found, _) = self.scan_with_bvh(inner, outer, reach, &self.model.vertices, &bvh, None)?;
        let inner_vertices: BTreeSet<u64> = found.vertices.iter().copied().collect();
        let normals = self.normals_at(&inner_vertices);
        let mut moved = 0;
        for (v, n) in normals {
            let Some(&p) = self.model.vertices.get(&v) else {
                continue;
            };
            if let Some(hit) = bvh.ray_hit(p, scale(n, -1.0), f64::INFINITY) {
                self.model
                    .vertices
                    .insert(v, add(p, scale(n, -(hit.t + gap))));
                moved += 1;
            }
        }
        Ok(moved)
    }
}

/// Keep `found` in `worst` when it has more penetrating vertices, or as many
/// and deeper.
fn keep_worst(worst: &mut Option<(String, Penetration)>, name: &str, found: &Penetration) {
    let better = worst.as_ref().is_none_or(|(_, w)| {
        (found.vertices.len(), found.max_depth) > (w.vertices.len(), w.max_depth)
    });
    if better {
        *worst = Some((name.to_owned(), found.clone()));
    }
}
