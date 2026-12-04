//! Extrude and inset: new geometry grown from faces.
//!
//! The side walls these add carry no UVs. A mesh that has UVs reports them
//! as incomplete until they are unwrapped (the UV stage), which is the
//! honest answer.

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{add, centroid, lerp, newell, scale, unit, V3};
use crate::{Change, Mesh};

impl Mesh {
    /// Push a region of faces out along their normals by `distance` (negative
    /// pushes in). The faces keep their ids and move to new vertices; a wall
    /// of quads joins them to the surface they left, along the region's
    /// boundary. Each vertex moves along the sum of the unit normals of the
    /// chosen faces that use it.
    ///
    /// # Errors
    /// No faces, a face that does not exist, or a vertex whose faces' normals cancel.
    pub fn extrude_faces(&mut self, faces: &[u64], distance: f64) -> Result<Change, String> {
        if faces.is_empty() {
            return Err("extrude needs at least one face".into());
        }
        let chosen: BTreeSet<u64> = faces.iter().copied().collect();
        let mut push: BTreeMap<u64, V3> = BTreeMap::new();
        let mut edges: BTreeSet<(u64, u64)> = BTreeSet::new();
        for id in &chosen {
            let corners = self.face(*id)?.clone();
            let normal = unit(newell(&self.corner_points(&corners)?))
                .ok_or_else(|| format!("face {id} has no area"))?;
            for (i, &a) in corners.iter().enumerate() {
                let slot = push.entry(a).or_insert([0.0; 3]);
                *slot = add(*slot, normal);
                edges.insert((a, corners[(i + 1) % corners.len()]));
            }
        }
        let mut moved: BTreeMap<u64, u64> = BTreeMap::new();
        let mut directions: BTreeMap<u64, V3> = BTreeMap::new();
        for (&vertex, &sum) in &push {
            let direction = unit(sum)
                .ok_or_else(|| format!("the chosen faces' normals cancel at vertex {vertex}"))?;
            directions.insert(vertex, direction);
        }
        let mut change = Change::default();
        for (&vertex, &direction) in &directions {
            let at = add(self.position(vertex)?, scale(direction, distance));
            let new = self.clone_vertex(vertex, at);
            moved.insert(vertex, new);
            change.added_vertices.push(new);
        }
        for id in &chosen {
            let old = self.face(*id)?.clone();
            let new: Vec<u64> = old.iter().filter_map(|c| moved.get(c).copied()).collect();
            if let Some(uvs) = self.model.uvs.get_mut(id) {
                *uvs = std::mem::take(uvs)
                    .into_iter()
                    .filter_map(|(v, uv)| moved.get(&v).map(|n| (*n, uv)))
                    .collect();
            }
            self.model.faces.insert(*id, new);
        }
        for &(a, b) in edges.iter().filter(|(a, b)| !edges.contains(&(*b, *a))) {
            if let (Some(&a2), Some(&b2)) = (moved.get(&a), moved.get(&b)) {
                change.added_faces.push(self.push_face(vec![a, b, b2, a2]));
            }
        }
        change.removed_vertices = self.drop_loose(push.keys().copied().collect::<Vec<_>>());
        Ok(change)
    }

    /// Shrink each face toward its centre by `amount` (0 to 1, exclusive),
    /// leaving a ring of quads between the old outline and the new face.
    /// Faces are inset one at a time: two neighbours each get their own ring.
    ///
    /// # Errors
    /// No faces, a face that does not exist, or `amount` outside 0 to 1.
    pub fn inset_faces(&mut self, faces: &[u64], amount: f64) -> Result<Change, String> {
        if faces.is_empty() {
            return Err("inset needs at least one face".into());
        }
        if !(amount > 0.0 && amount < 1.0) {
            return Err("the inset amount is between 0 and 1".into());
        }
        let chosen: BTreeSet<u64> = faces.iter().copied().collect();
        for id in &chosen {
            self.face(*id)?;
        }
        let mut change = Change::default();
        for id in chosen {
            let outline = self.face(id)?.clone();
            let points = self.corner_points(&outline)?;
            let middle = centroid(&points);
            let mut inner = Vec::new();
            for (&corner, point) in outline.iter().zip(&points) {
                let new = self.clone_vertex(corner, lerp(*point, middle, amount));
                inner.push(new);
                change.added_vertices.push(new);
            }
            if let Some(uvs) = self.model.uvs.get(&id).cloned() {
                let flat: Vec<[f64; 2]> =
                    outline.iter().filter_map(|c| uvs.get(c).copied()).collect();
                let count = f64::from(u32::try_from(flat.len().max(1)).unwrap_or(u32::MAX));
                let mid = flat.iter().fold([0.0, 0.0], |acc, uv| {
                    [acc[0] + uv[0] / count, acc[1] + uv[1] / count]
                });
                let shrunk = outline
                    .iter()
                    .zip(&inner)
                    .filter_map(|(old, new)| {
                        uvs.get(old).map(|uv| {
                            (
                                *new,
                                [
                                    uv[0] + (mid[0] - uv[0]) * amount,
                                    uv[1] + (mid[1] - uv[1]) * amount,
                                ],
                            )
                        })
                    })
                    .collect();
                self.model.uvs.insert(id, shrunk);
            }
            for i in 0..outline.len() {
                let j = (i + 1) % outline.len();
                change
                    .added_faces
                    .push(self.push_face(vec![outline[i], outline[j], inner[j], inner[i]]));
            }
            self.model.faces.insert(id, inner);
        }
        Ok(change)
    }
}
