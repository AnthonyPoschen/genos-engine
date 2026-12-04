//! Subdivide only the selected faces, for detail where it is needed.
//!
//! Each selected face splits as Catmull-Clark's topology does (a quad per
//! corner, meeting at the face centre, through the edge midpoints), but the
//! new points stay on the old flat faces: smooth or sculpt afterwards. A
//! face outside the selection that shares a split edge is rebuilt as a
//! transition: quads (and at most one triangle) around a new centre, through
//! the midpoints, so the surface stays closed with no T-junction cracks and
//! no five- or six-sided faces, whose fan triangulation shades as stair
//! steps along the edge of the subdivided area once it is smoothed.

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

impl Mesh {
    /// Split the selected faces once; the new faces are selected.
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
        let chosen: Vec<u64> = self.selection.faces.iter().copied().collect();
        if chosen.is_empty() {
            return Err("no faces are selected".into());
        }
        let mut change = Change::default();
        let mut mids: BTreeMap<[u64; 2], u64> = BTreeMap::new();
        for face in &chosen {
            let corners = self.face(*face)?.clone();
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                let key = edge_key(a, b);
                if mids.contains_key(&key) {
                    continue;
                }
                let at = lerp(self.position(key[0])?, self.position(key[1])?, 0.5);
                let id = self.new_point_between(&key, at);
                mids.insert(key, id);
                change.added_vertices.push(id);
            }
        }
        let chosen_set: BTreeSet<u64> = chosen.iter().copied().collect();
        // Close the neighbours over each split edge.
        let others: Vec<u64> = self
            .model
            .faces
            .keys()
            .copied()
            .filter(|f| !chosen_set.contains(f))
            .collect();
        for face in others {
            let corners = self.model.faces[&face].clone();
            let mut out = Vec::with_capacity(corners.len() + 2);
            let mut grew = false;
            for (i, &a) in corners.iter().enumerate() {
                out.push(a);
                let b = corners[(i + 1) % corners.len()];
                if let Some(m) = mids.get(&edge_key(a, b)) {
                    out.push(*m);
                    grew = true;
                }
            }
            if grew {
                self.model.uvs.remove(&face);
                self.close_with_transition(face, &corners, &out, &mut change)?;
            }
        }
        let mut added = BTreeSet::new();
        for face in chosen {
            let corners = self.model.faces.remove(&face).unwrap_or_default();
            self.model.uvs.remove(&face);
            change.removed_faces.push(face);
            let points: Vec<V3> = corners
                .iter()
                .map(|c| self.position(*c))
                .collect::<Result<_, _>>()?;
            let corner_key: Vec<u64> = corners.clone();
            let centre = self.new_point_between(&corner_key, centroid(&points));
            change.added_vertices.push(centre);
            let n = corners.len();
            for i in 0..n {
                let (prev, here, next) =
                    (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
                let quad = vec![
                    here,
                    mids[&edge_key(here, next)],
                    centre,
                    mids[&edge_key(prev, here)],
                ];
                let id = self.push_face(quad);
                added.insert(id);
                change.added_faces.push(id);
            }
        }
        self.selection.mode = Mode::Face;
        self.apply_selection(SetOp::Set, BTreeSet::new(), BTreeSet::new(), added);
        Ok(change)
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
        let points: Vec<V3> = ring.iter().map(|c| self.position(*c)).collect::<Result<_, _>>()?;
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
    (0..m).map(|i| vec![ring[i], ring[(i + 1) % m], centre]).collect()
}

/// A quad split on two opposite edges (a face between two subdivided ones)
/// becomes two quads across it, through both midpoints, with no centre
/// point: a fan of triangles there shades as a star.
fn split_across(ring: &[u64], corners: &[u64]) -> Option<[Vec<u64>; 2]> {
    if corners.len() != 4 || ring.len() != 6 {
        return None;
    }
    let mids: Vec<usize> = (0..6).filter(|&i| !corners.contains(&ring[i])).collect();
    let &[a, b] = mids.as_slice() else { return None };
    if b - a != 3 {
        return None;
    }
    let at = |k: usize| ring[(a + k) % 6];
    Some([vec![at(0), at(1), at(2), at(3)], vec![at(3), at(4), at(5), at(0)]])
}
