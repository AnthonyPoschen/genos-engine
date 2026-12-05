//! Subdivide only the selected faces, for detail where it is needed.
//!
//! Each selected face splits as Catmull-Clark's topology does (a quad per
//! corner, meeting at the face centre, through the edge midpoints), but the
//! new points stay on the old flat faces: smooth or sculpt afterwards. A
//! face outside the selection that shares a split edge takes the midpoint
//! into its corner list, so the surface stays closed, with no T-junction
//! cracks; that face gains a side (a quad becomes a five-sided face).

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
                self.model.faces.insert(face, out);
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
