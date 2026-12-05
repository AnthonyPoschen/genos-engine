//! Part seams: one named ring of vertices that two parts both reference.
//!
//! A seam joins part `a` to part `b` (either may be [`ROOT`], the whole
//! mesh outside named parts). Both sides hold the ring's vertex ids, not
//! copies, so an edit made through either part moves the one ring and the
//! other side follows. The seam is saved with the document, follows welds,
//! and [`Mesh::seam_faults`] reports a seam that has been broken (a ring
//! vertex or a part gone, the ring no longer a closed edge loop) or
//! mismatched (a side that no longer holds the ring, or a ring edge whose
//! two faces are not one from each side).

use std::collections::{BTreeMap, BTreeSet};

use crate::Mesh;

/// The side name that means the mesh outside named parts.
pub const ROOT: &str = "root";

/// A named ring shared by two sides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartSeam {
    pub name: String,
    pub sides: [String; 2],
    /// The ring in edge order; the last vertex joins the first.
    pub ring: Vec<u64>,
}

/// One problem found on a seam.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeamFault {
    pub seam: String,
    /// `broken`, `mismatched` or `open`.
    pub kind: &'static str,
    pub detail: String,
}

fn key(a: u64, b: u64) -> [u64; 2] {
    [a.min(b), a.max(b)]
}

impl Mesh {
    fn edge_face_lists(&self) -> BTreeMap<[u64; 2], Vec<u64>> {
        let mut out: BTreeMap<[u64; 2], Vec<u64>> = BTreeMap::new();
        for (&id, c) in &self.model.faces {
            for (i, &a) in c.iter().enumerate() {
                out.entry(key(a, c[(i + 1) % c.len()]))
                    .or_default()
                    .push(id);
            }
        }
        out
    }

    /// Put `ring` in edge order, as a closed loop over mesh edges.
    fn order_ring(&self, ring: &[u64]) -> Result<Vec<u64>, String> {
        let set: BTreeSet<u64> = ring.iter().copied().collect();
        if set.len() < 3 || set.len() != ring.len() {
            return Err(format!(
                "a seam ring needs 3 or more different vertices, not {}",
                ring.len()
            ));
        }
        if let Some(missing) = set.iter().find(|v| !self.model.vertices.contains_key(v)) {
            return Err(format!("vertex {missing} does not exist"));
        }
        let mut near: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        for [a, b] in self.edge_face_lists().into_keys() {
            if set.contains(&a) && set.contains(&b) {
                near.entry(a).or_default().insert(b);
                near.entry(b).or_default().insert(a);
            }
        }
        if let Some(v) = set
            .iter()
            .find(|v| near.get(v).map_or(0, BTreeSet::len) != 2)
        {
            return Err(format!(
                "the ring is not one closed edge loop: vertex {v} has {} ring neighbours, not 2",
                near.get(v).map_or(0, BTreeSet::len)
            ));
        }
        let start = ring[0];
        let mut out = vec![start];
        let mut prev = start;
        let mut at = near[&start].iter().next().copied().unwrap_or(start);
        while at != start {
            out.push(at);
            let next = near[&at]
                .iter()
                .copied()
                .find(|v| *v != prev)
                .unwrap_or(start);
            (prev, at) = (at, next);
            if out.len() > set.len() {
                break;
            }
        }
        if out.len() != set.len() {
            return Err(format!(
                "the ring is {} loops, not one",
                if out.len() < set.len() {
                    "several"
                } else {
                    "tangled"
                }
            ));
        }
        Ok(out)
    }

    /// Record the seam `name` between sides `a` and `b` over `ring`, and
    /// make each named side hold the ring's vertices.
    ///
    /// # Errors
    /// The name is empty or taken, a side is unknown or both sides are the
    /// same, or the ring is not one closed edge loop.
    pub fn add_part_seam(
        &mut self,
        name: &str,
        a: &str,
        b: &str,
        ring: &[u64],
    ) -> Result<&PartSeam, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("a seam needs a name".into());
        }
        if self.part_seams.contains_key(name) {
            return Err(format!("{name} is already a seam"));
        }
        if a == b {
            return Err(format!(
                "a seam joins two different sides, not {a} to itself"
            ));
        }
        for side in [a, b] {
            if side != ROOT && !self.parts.contains_key(side) {
                return Err(format!("{side} is not a part (or {ROOT})"));
            }
        }
        let ring = self.order_ring(ring)?;
        for side in [a, b] {
            if let Some(part) = self.parts.get_mut(side) {
                part.vertices.extend(ring.iter().copied());
            }
        }
        let seam = PartSeam {
            name: name.to_owned(),
            sides: [a.to_owned(), b.to_owned()],
            ring,
        };
        Ok(self.part_seams.entry(name.to_owned()).or_insert(seam))
    }

    /// Forget the seam `name` (the parts and vertices stay).
    ///
    /// # Errors
    /// There is no such seam.
    pub fn remove_part_seam(&mut self, name: &str) -> Result<PartSeam, String> {
        self.part_seams
            .remove(name)
            .ok_or_else(|| format!("{name} is not a seam"))
    }

    /// Whether face `corners` belongs to `side`: all corners held by the
    /// part, or, for the root, not all held by the seam's other part.
    fn on_side(&self, corners: &[u64], side: &str, other: &str) -> bool {
        let held = |part: &str| {
            self.parts
                .get(part)
                .is_some_and(|p| corners.iter().all(|v| p.vertices.contains(v)))
        };
        if side == ROOT {
            !held(other)
        } else {
            held(side)
        }
    }

    /// Every broken, mismatched or open seam, in seam-name order.
    #[must_use]
    pub fn seam_faults(&self) -> Vec<SeamFault> {
        let edge_faces = self.edge_face_lists();
        let mut out = Vec::new();
        for seam in self.part_seams.values() {
            let mut fault = |kind: &'static str, detail: String| {
                out.push(SeamFault {
                    seam: seam.name.clone(),
                    kind,
                    detail,
                });
            };
            let gone: Vec<&String> = seam
                .sides
                .iter()
                .filter(|s| *s != ROOT && !self.parts.contains_key(*s))
                .collect();
            for side in &gone {
                fault("broken", format!("part {side} is gone"));
            }
            let missing: Vec<u64> = seam
                .ring
                .iter()
                .copied()
                .filter(|v| !self.model.vertices.contains_key(v))
                .collect();
            if !missing.is_empty() {
                fault("broken", format!("ring vertices {missing:?} are gone"));
                continue;
            }
            for side in seam.sides.iter().filter(|s| *s != ROOT) {
                if let Some(part) = self.parts.get(side) {
                    let lacks: Vec<u64> = seam
                        .ring
                        .iter()
                        .copied()
                        .filter(|v| !part.vertices.contains(v))
                        .collect();
                    if !lacks.is_empty() {
                        fault(
                            "mismatched",
                            format!("part {side} no longer holds ring vertices {lacks:?}"),
                        );
                    }
                }
            }
            if !gone.is_empty() {
                continue;
            }
            let [a, b] = &seam.sides;
            let mut open = 0;
            for (i, &v) in seam.ring.iter().enumerate() {
                let w = seam.ring[(i + 1) % seam.ring.len()];
                let Some(faces) = edge_faces.get(&key(v, w)) else {
                    fault("broken", format!("ring edge {v}-{w} is no longer an edge"));
                    continue;
                };
                let corners = |f: &u64| self.model.faces.get(f).map_or(&[][..], Vec::as_slice);
                let on_a = faces
                    .iter()
                    .filter(|f| self.on_side(corners(f), a, b))
                    .count();
                let on_b = faces
                    .iter()
                    .filter(|f| self.on_side(corners(f), b, a))
                    .count();
                if faces.len() == 1 {
                    open += 1;
                } else if faces.len() != 2 || on_a == 0 || on_b == 0 {
                    fault(
                        "mismatched",
                        format!(
                            "ring edge {v}-{w} has {} faces: {on_a} on {a}, {on_b} on {b}",
                            faces.len()
                        ),
                    );
                }
            }
            if open > 0 {
                let n = seam.ring.len();
                fault("open", format!("{open} of {n} ring edges have a face on one side only (the other side is not built yet)"));
            }
        }
        out
    }

    pub(crate) fn remap_seam_vertex(&mut self, from: u64, to: u64) {
        for seam in self.part_seams.values_mut() {
            for v in &mut seam.ring {
                if *v == from {
                    *v = to;
                }
            }
        }
    }
}
