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
