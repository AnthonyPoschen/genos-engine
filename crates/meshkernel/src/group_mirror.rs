//! Mirror modes for groups.
//!
//! Symmetric editing: a group flagged with a mirror axis stands for both
//! sides; an edit that moves one side is copied exactly to the other, and
//! the whole edit is refused when a partner is locked, missing or moved
//! differently. Live mirror: one half is authored, the other half is derived
//! (locked during the edit, rebuilt from the authored half after it).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::vec3::{length, sub, V3};
use crate::Mesh;

/// A group's mirror flag: both sides count as the group.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mirror {
    pub axis: usize,
    pub tolerance: f64,
}

/// The doc-level live mirror: the kept half is authored, the rest derived.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveMirror {
    pub axis: usize,
    pub keep_positive: bool,
    pub weld: f64,
}

/// Which side of a live mirror a position is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    /// Authored: farther than half the weld distance on the kept side.
    Kept,
    /// Within half the weld distance of the plane: shared by both halves.
    Seam,
    /// Rebuilt from the kept half; locked during an edit.
    Derived,
}

impl LiveMirror {
    pub(crate) fn side(self, p: V3) -> Side {
        let sign = if self.keep_positive { 1.0 } else { -1.0 };
        let at = p[self.axis] * sign * 2.0;
        if at > self.weld {
            Side::Kept
        } else if at < -self.weld {
            Side::Derived
        } else {
            Side::Seam
        }
    }
}

/// Each kept vertex's image on the derived side of a live mirror: the
/// derived vertex at exactly its mirrored position. A light stroke under the
/// live mirror moves an image with its kept vertex instead of rebuilding the
/// derived half (`document/light.rs`), so the ids stay.
///
/// A rebuild of the derived half ([`Mesh::rebuild_live_mirror`]) and
/// `multires_add` ([`Mesh::snap_live_mirror`]) set the pairs they made, so
/// they are exact even where two vertices share a position. Otherwise they
/// are found by position ([`Mesh::prime_live_pairs`]), and a kept vertex
/// whose image position two vertices hold has none. Kept while the ids and
/// faces stay what they were made on: the store's `settle` drops them after
/// any other edit that changes a vertex or a face, unless that edit set them
/// (`fresh`). A clone holds none, and the cache is equal always.
#[derive(Default)]
pub(crate) struct LivePairs {
    built: Option<(LiveMirror, HashMap<u64, u64>)>,
    fresh: bool,
}

impl Clone for LivePairs {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl PartialEq for LivePairs {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for LivePairs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.built.is_some() { "LivePairs(built)" } else { "LivePairs(none)" })
    }
}

impl LivePairs {
    /// After an edit the store keeps as a whole copy: drop the pairs when
    /// the edit changed the vertices or faces (`changed`) and did not set
    /// them itself.
    pub(crate) fn settle(&mut self, changed: bool) {
        if changed && !self.fresh {
            self.built = None;
        }
        self.fresh = false;
    }

    /// The pairs, when they were built for `live`.
    pub(crate) fn get(&self, live: LiveMirror) -> Option<&HashMap<u64, u64>> {
        self.built.as_ref().filter(|(built, _)| *built == live).map(|(_, pairs)| pairs)
    }

    fn set(&mut self, live: LiveMirror, pairs: HashMap<u64, u64>, fresh: bool) {
        self.built = Some((live, pairs));
        self.fresh = fresh;
    }
}

fn bits(p: V3) -> [u64; 3] {
    p.map(f64::to_bits)
}

/// How well a set matches its mirror image.
#[derive(Clone, Debug, Default)]
pub struct PairMatch {
    pub pairs: usize,
    pub on_plane: usize,
    pub unmatched: Vec<u64>,
    pub max: f64,
    pub p95: f64,
}

fn flipped(point: V3, axis: usize) -> V3 {
    let mut out = point;
    out[axis] = -out[axis];
    out
}

impl Mesh {
    /// Each vertex's mirror partner across `axis = 0` within `tolerance`
    /// (itself when on the plane); vertices with none are left out.
    #[must_use]
    pub fn mirror_partners(&self, axis: usize, tolerance: f64) -> BTreeMap<u64, u64> {
        let cell = tolerance.max(1e-9);
        let key = |p: V3| -> [i64; 3] {
            let at = |c: f64| format!("{:.0}", (c / cell).floor()).parse::<i64>().unwrap_or(0);
            [at(p[0]), at(p[1]), at(p[2])]
        };
        let mut grid: BTreeMap<[i64; 3], Vec<u64>> = BTreeMap::new();
        for (v, p) in &self.model.vertices {
            grid.entry(key(*p)).or_default().push(*v);
        }
        let mut out = BTreeMap::new();
        for (v, p) in &self.model.vertices {
            if p[axis].abs() * 2.0 <= tolerance {
                out.insert(*v, *v);
                continue;
            }
            let target = flipped(*p, axis);
            let at = key(target);
            let mut best: Option<(f64, u64)> = None;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let Some(near) = grid.get(&[at[0] + dx, at[1] + dy, at[2] + dz]) else { continue };
                        for other in near {
                            let Some(q) = self.model.vertices.get(other) else { continue };
                            let gap = length(sub(*q, target));
                            if gap <= tolerance && best.is_none_or(|(g, id)| gap < g || (gap.to_bits() == g.to_bits() && *other < id)) {
                                best = Some((gap, *other));
                            }
                        }
                    }
                }
            }
            if let Some((_, other)) = best {
                out.insert(*v, other);
            }
        }
        out
    }

    /// Pair-match of `set` against its mirror image: matched pairs, the
    /// unmatched vertices, and how far partners sit from exact (max, p95).
    #[must_use]
    pub fn pair_match(&self, set: &BTreeSet<u64>, axis: usize, tolerance: f64) -> PairMatch {
        let partners = self.mirror_partners(axis, tolerance);
        let mut out = PairMatch::default();
        let mut gaps = Vec::new();
        for v in set {
            let Some(p) = self.model.vertices.get(v) else { continue };
            match partners.get(v) {
                Some(other) if other == v => out.on_plane += 1,
                Some(other) => {
                    out.pairs += 1;
                    if let Some(q) = self.model.vertices.get(other) {
                        gaps.push(length(sub(*q, flipped(*p, axis))));
                    }
                }
                None => out.unmatched.push(*v),
            }
        }
        gaps.sort_by(f64::total_cmp);
        out.max = gaps.last().copied().unwrap_or(0.0);
        out.p95 = gaps.get((gaps.len().saturating_sub(1) * 95 + 50) / 100).copied().unwrap_or(0.0);
        out
    }

    /// Symmetric editing, after a command ran on `self` (a copy of
    /// `before`): copy every moved vertex's position, mirrored, to its
    /// partner. Positions only; the whole edit is refused (nothing applied)
    /// when the topology changed, a moved vertex has no partner, a partner is
    /// locked (weight 0), or both sides moved to different places.
    ///
    /// # Errors
    /// The refusal, listing the vertices at fault.
    pub fn symmetric_edit(&mut self, before: &Mesh, mirror: Mirror, weights: &BTreeMap<u64, f64>) -> Result<usize, String> {
        let same_topology = self.model.vertices.keys().eq(before.model.vertices.keys()) && self.model.faces == before.model.faces;
        if !same_topology {
            return Err("refused: a mirrored group takes position edits only; this command added or removed geometry. Use the live mirror for topology, or unflag the group mirror (group op mirror, axis off)".into());
        }
        let partners = before.mirror_partners(mirror.axis, mirror.tolerance);
        let moved = |v: &u64| before.model.vertices.get(v).zip(self.model.vertices.get(v)).is_some_and(|(old, new)| old.iter().zip(new).any(|(was, now)| was.to_bits() != now.to_bits()));
        let (mut unmatched, mut locked, mut asymmetric) = (Vec::new(), Vec::new(), Vec::new());
        let mut writes: Vec<(u64, V3)> = Vec::new();
        let moved_ids: Vec<u64> = self.model.vertices.keys().copied().filter(|v| moved(v)).collect();
        for v in &moved_ids {
            let Some(&new) = self.model.vertices.get(v) else { continue };
            let Some(&other) = partners.get(v) else {
                unmatched.push(*v);
                continue;
            };
            if other == *v {
                let mut flat = new;
                flat[mirror.axis] = 0.0;
                writes.push((*v, flat));
                continue;
            }
            let target = flipped(new, mirror.axis);
            if weights.get(&other).copied().unwrap_or(0.0) <= 0.0 {
                locked.push(other);
            } else if moved(&other) {
                if self.model.vertices.get(&other).is_some_and(|q| length(sub(*q, target)) > mirror.tolerance) {
                    asymmetric.push(*v);
                }
            } else {
                writes.push((other, target));
            }
        }
        if !(unmatched.is_empty() && locked.is_empty() && asymmetric.is_empty()) {
            let list = |ids: &[u64]| format!("{} ({:?}{})", ids.len(), &ids[..ids.len().min(20)], if ids.len() > 20 { ", ..." } else { "" });
            return Err(format!(
                "refused the whole edit, nothing applied: {} moved vertices have no mirror partner, {} partners are locked, {} moved differently from their partner",
                list(&unmatched),
                list(&locked),
                list(&asymmetric)
            ));
        }
        let count = writes.len();
        for (v, p) in writes {
            self.model.vertices.insert(v, p);
        }
        Ok(count)
    }

    /// Build the kept-to-image pairs for `live` unless they are built. A
    /// kept vertex whose mirrored position no derived vertex holds exactly,
    /// or two hold, or another kept vertex shares, has no pair.
    pub(crate) fn prime_live_pairs(&mut self, live: LiveMirror) {
        if self.live_pairs.get(live).is_some() {
            return;
        }
        let mut images: HashMap<[u64; 3], u64> = HashMap::new();
        let mut shared: HashSet<[u64; 3]> = HashSet::new();
        for (id, p) in &self.model.vertices {
            if live.side(*p) == Side::Kept {
                let key = bits(flipped(*p, live.axis));
                if images.insert(key, *id).is_some() {
                    shared.insert(key);
                }
            }
        }
        for key in &shared {
            images.remove(key);
        }
        let mut pairs: HashMap<u64, u64> = HashMap::with_capacity(images.len());
        let mut twice: HashSet<u64> = HashSet::new();
        for (id, p) in &self.model.vertices {
            if live.side(*p) == Side::Derived {
                if let Some(kept) = images.get(&bits(*p)) {
                    if pairs.insert(*kept, *id).is_some() {
                        twice.insert(*kept);
                    }
                }
            }
        }
        for kept in twice {
            pairs.remove(&kept);
        }
        self.live_pairs.set(live, pairs, false);
    }

    /// Rebuild the derived half of a live mirror from the kept half
    /// ([`Mesh::symmetrize`]) and keep the pairs it made: each kept vertex
    /// with its new image. A derived vertex a kept face still uses is copied
    /// across too; its copy is the kept one of that pair.
    ///
    /// # Errors
    /// A refused mirror.
    pub(crate) fn rebuild_live_mirror(&mut self, live: LiveMirror) -> Result<crate::Change, String> {
        let (change, images) = self.symmetrize_with_images(live.axis, live.keep_positive, live.weld)?;
        let mut pairs: HashMap<u64, u64> = HashMap::with_capacity(images.len());
        for (from, to) in images.into_iter().filter(|(from, to)| from != to) {
            let side = |v: u64| self.model.vertices.get(&v).map(|p| live.side(*p));
            if side(from) == Some(Side::Kept) {
                pairs.insert(from, to);
            } else if side(to) == Some(Side::Kept) {
                pairs.insert(to, from);
            }
        }
        self.live_pairs.set(live, pairs, true);
        Ok(change)
    }

    /// Make the derived half of a live mirror the exact mirror image of the
    /// kept half, keeping every id: each derived vertex goes to the mirrored
    /// position of the kept vertex whose image lies within the weld distance
    /// of it, and each seam vertex onto the plane. Only when the halves
    /// already match one to one, vertex for vertex and face for face (a sculpt
    /// level subdivided from a mirrored low mesh does, to a few ulps);
    /// otherwise nothing changes and the answer is false: rebuild the derived
    /// half with [`Mesh::symmetrize`].
    pub(crate) fn snap_live_mirror(&mut self, live: LiveMirror) -> bool {
        let Some(image) = self.live_images(live) else { return false };
        for (kept, derived) in &image {
            let Some(p) = self.model.vertices.get(kept).copied() else { return false };
            self.model.vertices.insert(*derived, flipped(p, live.axis));
        }
        for p in self.model.vertices.values_mut() {
            if live.side(*p) == Side::Seam {
                p[live.axis] = 0.0;
            }
        }
        self.live_pairs.set(live, image.into_iter().collect(), true);
        true
    }

    /// Each kept vertex's derived partner within the weld distance of its
    /// image, when the halves match one to one and every face's mirror image
    /// is a face.
    fn live_images(&self, live: LiveMirror) -> Option<BTreeMap<u64, u64>> {
        let cell = live.weld.max(1e-9);
        let key = |p: V3| [0, 1, 2].map(|k| ((p[k] / cell).floor() + 0.0).to_bits());
        let mut grid: HashMap<[u64; 3], Vec<u64>> = HashMap::new();
        let mut derived = 0_usize;
        for (id, p) in &self.model.vertices {
            if live.side(*p) == Side::Derived {
                grid.entry(key(*p)).or_default().push(*id);
                derived += 1;
            }
        }
        let mut image: BTreeMap<u64, u64> = BTreeMap::new();
        let mut taken: HashSet<u64> = HashSet::with_capacity(derived);
        for (id, p) in &self.model.vertices {
            if live.side(*p) != Side::Kept {
                continue;
            }
            let target = flipped(*p, live.axis);
            let mut best: Option<(f64, u64)> = None;
            for dx in [-1.0, 0.0, 1.0] {
                for dy in [-1.0, 0.0, 1.0] {
                    for dz in [-1.0, 0.0, 1.0] {
                        let near = [(target[0] / cell).floor() + dx + 0.0, (target[1] / cell).floor() + dy + 0.0, (target[2] / cell).floor() + dz + 0.0].map(f64::to_bits);
                        for other in grid.get(&near).into_iter().flatten() {
                            let gap = self.model.vertices.get(other).map_or(f64::INFINITY, |q| length(sub(*q, target)));
                            if gap <= cell && best.is_none_or(|(g, o)| gap < g || (gap.to_bits() == g.to_bits() && *other < o)) {
                                best = Some((gap, *other));
                            }
                        }
                    }
                }
            }
            let (_, other) = best?;
            if !taken.insert(other) {
                return None;
            }
            image.insert(*id, other);
        }
        if taken.len() != derived {
            return None;
        }
        let back: HashMap<u64, u64> = image.iter().map(|(k, d)| (*d, *k)).collect();
        let swap = |v: &u64| image.get(v).or_else(|| back.get(v)).copied().unwrap_or(*v);
        let shape = |corners: &mut Vec<u64>| -> u64 {
            corners.sort_unstable();
            let mut h = std::collections::hash_map::DefaultHasher::new();
            std::hash::Hash::hash(&corners, &mut h);
            std::hash::Hasher::finish(&h)
        };
        let faces: HashSet<u64> = self.model.faces.values().map(|c| shape(&mut c.clone())).collect();
        let mirrored = self.model.faces.values().all(|c| faces.contains(&shape(&mut c.iter().map(&swap).collect())));
        mirrored.then_some(image)
    }

    /// The vertices on the derived side of a live mirror (kept half is
    /// authored): these stay locked while a command runs.
    #[must_use]
    pub fn derived_side(&self, live: LiveMirror) -> BTreeSet<u64> {
        let sign = if live.keep_positive { 1.0 } else { -1.0 };
        self.model.vertices.iter().filter(|(_, p)| p[live.axis] * sign * 2.0 < -live.weld).map(|(v, _)| *v).collect()
    }
}
