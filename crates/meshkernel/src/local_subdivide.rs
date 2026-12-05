//! Subdivide only the selected faces, for detail where it is needed.
//!
//! Red-green refinement with a closure pass. Every edge of a selected face
//! is marked for a split; then marks spread until every face is in a state
//! with a clean template:
//!
//! - triangle: 0, 1 or 3 marked edges (2 is promoted to 3);
//! - quad: 0, 1, 2 opposite or 4 marked edges (2 adjacent or 3 are
//!   promoted to 4);
//! - any other face: none or all.
//!
//! Then each face is replaced by its template. Red (all edges marked): a
//! triangle into 4 triangles through its midpoints, a quad or n-gon into
//! quads round its centre. Green: a triangle with one split edge into two
//! triangles from the midpoint to the far corner; a quad with one split edge
//! into three triangles from the midpoint; a quad split on two opposite
//! edges into two quads. No template puts a point in the middle of a
//! straight edge of a face it is not split in, so there are no T-junction
//! cracks, no straight (180 degree) corners and no point held by only two
//! faces. New points stay on the old flat faces: smooth or sculpt after.

use std::collections::{BTreeMap, BTreeSet};

use crate::multires::Level;
use crate::select::{Mode, SetOp};
use crate::vec3::{centroid, lerp, V3};
use crate::{Change, Mesh};

fn edge_key(a: u64, b: u64) -> [u64; 2] {
    if a < b {
        [a, b]
    } else {
        [b, a]
    }
}

/// Which of a face's edges (edge `i` runs from corner `i` to `i + 1`) are
/// marked.
fn marks(corners: &[u64], marked: &BTreeSet<[u64; 2]>) -> Vec<bool> {
    (0..corners.len())
        .map(|i| marked.contains(&edge_key(corners[i], corners[(i + 1) % corners.len()])))
        .collect()
}

/// The marks a face needs added to reach an allowed state.
fn promote(corners: &[u64], on: &[bool]) -> Vec<usize> {
    let count = on.iter().filter(|m| **m).count();
    let all: Vec<usize> = (0..corners.len()).filter(|i| !on[*i]).collect();
    match (corners.len(), count) {
        (_, 0) | (3, 1 | 3) | (4, 1 | 4) => Vec::new(),
        (4, 2) if on[0] == on[2] => Vec::new(),
        _ => all,
    }
}

impl Mesh {
    /// Split the selected faces once; their pieces are selected after.
    ///
    /// # Errors
    /// No faces selected, or editing a multires sculpt level (its topology
    /// is fixed by the low mesh).
    pub fn subdivide_selection(&mut self) -> Result<Change, String> {
        if self
            .multires
            .as_ref()
            .is_some_and(|m| m.active == Level::High)
        {
            return Err("the sculpt level's topology follows the low mesh; subdivide a region on a plain mesh, or before multires_add".into());
        }
        let chosen: BTreeSet<u64> = self.selection.faces.iter().copied().collect();
        if chosen.is_empty() {
            return Err("no faces are selected".into());
        }
        let (marked, by_edge) = self.closed_marks(&chosen)?;
        let mut change = Change::default();
        let mut mids: BTreeMap<[u64; 2], u64> = BTreeMap::new();
        for key in &marked {
            let at = lerp(self.position(key[0])?, self.position(key[1])?, 0.5);
            let id = self.new_point_between(key, at);
            mids.insert(*key, id);
            change.added_vertices.push(id);
        }
        let touched: Vec<u64> = by_edge
            .iter()
            .filter(|(e, _)| marked.contains(*e))
            .flat_map(|(_, f)| f.iter().copied())
            .collect::<BTreeSet<u64>>()
            .into_iter()
            .collect();
        let mut added = BTreeSet::new();
        for face in touched {
            let corners = self.face(face)?.clone();
            let n = corners.len();
            let mid = |i: usize| {
                mids.get(&edge_key(corners[i], corners[(i + 1) % n]))
                    .copied()
            };
            let on: Vec<bool> = (0..n).map(|i| mid(i).is_some()).collect();
            let count = on.iter().filter(|m| **m).count();
            let pieces: Vec<Vec<u64>> = if count == n && n == 3 {
                let m: Vec<u64> = (0..3).filter_map(mid).collect();
                vec![
                    vec![corners[0], m[0], m[2]],
                    vec![m[0], corners[1], m[1]],
                    vec![m[2], m[1], corners[2]],
                    vec![m[0], m[1], m[2]],
                ]
            } else if count == n {
                let points: Vec<V3> = corners
                    .iter()
                    .map(|c| self.position(*c))
                    .collect::<Result<_, _>>()?;
                let centre = self.new_point_between(&corners, centroid(&points));
                change.added_vertices.push(centre);
                (0..n)
                    .filter_map(|i| Some(vec![corners[i], mid(i)?, centre, mid((i + n - 1) % n)?]))
                    .collect()
            } else if count == 1 {
                let i = on.iter().position(|m| *m).unwrap_or(0);
                let m = mid(i).ok_or("a marked edge has no midpoint")?;
                // From the midpoint to every other corner, ending back at
                // the edge's first corner.
                let after: Vec<u64> = (1..=n).map(|k| corners[(i + k) % n]).collect();
                after.windows(2).map(|w| vec![m, w[0], w[1]]).collect()
            } else if n == 4 && count == 2 && on[0] == on[2] {
                let i = on.iter().position(|m| *m).unwrap_or(0);
                let (a, b) = (
                    mid(i).ok_or("no midpoint")?,
                    mid(i + 2).ok_or("no midpoint")?,
                );
                vec![
                    vec![a, corners[(i + 1) % 4], corners[(i + 2) % 4], b],
                    vec![b, corners[(i + 3) % 4], corners[i], a],
                ]
            } else {
                return Err(format!(
                    "face {face} has {count} of {n} edges marked after closure"
                ));
            };
            self.model.faces.remove(&face);
            self.model.uvs.remove(&face);
            change.removed_faces.push(face);
            for piece in pieces {
                let id = self.push_face(piece);
                change.added_faces.push(id);
                if chosen.contains(&face) {
                    added.insert(id);
                }
            }
        }
        self.selection.mode = Mode::Face;
        self.apply_selection(SetOp::Set, BTreeSet::new(), BTreeSet::new(), added);
        Ok(change)
    }

    /// The edges to split: every edge of the chosen faces, spread until
    /// every face has a template, and each edge's faces.
    #[allow(clippy::type_complexity, reason = "a pair of local maps")]
    fn closed_marks(
        &self,
        chosen: &BTreeSet<u64>,
    ) -> Result<(BTreeSet<[u64; 2]>, BTreeMap<[u64; 2], Vec<u64>>), String> {
        let mut marked: BTreeSet<[u64; 2]> = BTreeSet::new();
        for face in chosen {
            let corners = self.face(*face)?.clone();
            for i in 0..corners.len() {
                marked.insert(edge_key(corners[i], corners[(i + 1) % corners.len()]));
            }
        }
        // Closure: spread marks until every face has a template.
        let mut by_edge: BTreeMap<[u64; 2], Vec<u64>> = BTreeMap::new();
        for (f, corners) in &self.model.faces {
            for i in 0..corners.len() {
                by_edge
                    .entry(edge_key(corners[i], corners[(i + 1) % corners.len()]))
                    .or_default()
                    .push(*f);
            }
        }
        let mut pending: Vec<u64> = marked
            .iter()
            .flat_map(|e| by_edge.get(e).cloned().unwrap_or_default())
            .collect();
        while let Some(face) = pending.pop() {
            let corners = self.face(face)?.clone();
            let on = marks(&corners, &marked);
            for i in promote(&corners, &on) {
                let key = edge_key(corners[i], corners[(i + 1) % corners.len()]);
                if marked.insert(key) {
                    pending.extend(by_edge.get(&key).cloned().unwrap_or_default());
                }
            }
        }
        Ok((marked, by_edge))
    }

    /// Replace `face` (old `corners`, now `ring` with the midpoints in it)
    /// with pieces around a new centre ([`transition_pieces`]).
    pub(crate) fn close_with_transition(
        &mut self,
        face: u64,
        corners: &[u64],
        ring: &[u64],
        change: &mut Change,
    ) -> Result<(), String> {
        if let Some([left, right]) = split_across(ring, corners) {
            self.model.faces.insert(face, left);
            let id = self.push_face(right);
            change.added_faces.push(id);
            return Ok(());
        }
        let points: Vec<V3> = ring
            .iter()
            .map(|c| self.position(*c))
            .collect::<Result<_, _>>()?;
        let centre = self.new_point_between(corners, centroid(&points));
        change.added_vertices.push(centre);
        let pieces = transition_pieces(ring, corners, centre);
        let mut first = true;
        for piece in pieces {
            if first {
                self.model.faces.insert(face, piece);
                first = false;
            } else {
                let id = self.push_face(piece);
                change.added_faces.push(id);
            }
        }
        Ok(())
    }

    /// A new vertex at `at` among `sources`: it skins like the first, and
    /// belongs to the parts and objects that hold every source.
    fn new_point_between(&mut self, sources: &[u64], at: V3) -> u64 {
        let id = self.add_vertex(at);
        if let Some(w) = sources
            .first()
            .and_then(|s| self.model.weights.get(s))
            .cloned()
        {
            self.model.weights.insert(id, w);
        }
        for part in self.parts.values_mut() {
            if sources.iter().all(|s| part.vertices.contains(s)) {
                part.vertices.insert(id);
            }
        }
        for object in self.model.objects.values_mut() {
            if sources.iter().all(|s| object.vertices.contains(s)) {
                object.vertices.push(id);
            }
        }
        id
    }
}

/// The faces that close a ring of old corners and new midpoints around
/// `centre`. Quads `ring[k], ring[k+1], ring[k+2], centre` for even `k`,
/// with the ring turned to start at a midpoint, so no quad has a midpoint
/// as its middle corner (three corners in a line, which shades as a crease);
/// an odd ring ends in one triangle. When no turn avoids a midpoint in the
/// middle (midpoints on opposite sides), a fan of triangles.
fn transition_pieces(ring: &[u64], corners: &[u64], centre: u64) -> Vec<Vec<u64>> {
    let m = ring.len();
    let is_mid = |v: u64| !corners.contains(&v);
    for start in (0..m).filter(|&s| is_mid(ring[s])) {
        let turned: Vec<u64> = (0..m).map(|i| ring[(start + i) % m]).collect();
        let mut pieces = Vec::new();
        let mut k = 0;
        let mut clean = true;
        while k + 2 <= m {
            if is_mid(turned[k + 1]) {
                clean = false;
            }
            pieces.push(vec![turned[k], turned[k + 1], turned[(k + 2) % m], centre]);
            k += 2;
        }
        if m % 2 == 1 {
            pieces.push(vec![turned[m - 1], turned[0], centre]);
        }
        if clean {
            return pieces;
        }
    }
    (0..m)
        .map(|i| vec![ring[i], ring[(i + 1) % m], centre])
        .collect()
}

/// A quad split on two opposite edges (a face between two subdivided ones)
/// becomes two quads across it, through both midpoints, with no centre
/// point: a fan of triangles there shades as a star.
fn split_across(ring: &[u64], corners: &[u64]) -> Option<[Vec<u64>; 2]> {
    if corners.len() != 4 || ring.len() != 6 {
        return None;
    }
    let mids: Vec<usize> = (0..6).filter(|&i| !corners.contains(&ring[i])).collect();
    let &[a, b] = mids.as_slice() else {
        return None;
    };
    if b - a != 3 {
        return None;
    }
    let at = |k: usize| ring[(a + k) % 6];
    Some([
        vec![at(0), at(1), at(2), at(3)],
        vec![at(3), at(4), at(5), at(0)],
    ])
}
