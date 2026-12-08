//! Operations that move, remove, join or copy what is there.

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{add, length, scale, sub, V3};
use crate::{Change, Mesh};

impl Mesh {
    /// Remove faces. A vertex no other face uses goes with them.
    ///
    /// # Errors
    /// A face does not exist. Nothing is removed then.
    pub fn delete_faces(&mut self, faces: &[u64]) -> Result<Change, String> {
        let chosen = self.chosen_faces(faces)?;
        let mut touched = BTreeSet::new();
        for id in &chosen {
            touched.extend(self.model.faces.remove(id).unwrap_or_default());
            self.model.uvs.remove(id);
        }
        Ok(Change {
            removed_vertices: self.drop_loose(touched),
            removed_faces: chosen.into_iter().collect(),
            ..Change::default()
        })
    }

    /// Reverse the winding of faces, turning them inside out.
    ///
    /// # Errors
    /// A face does not exist. Nothing is flipped then.
    pub fn flip_faces(&mut self, faces: &[u64]) -> Result<(), String> {
        for id in self.chosen_faces(faces)? {
            if let Some(corners) = self.model.faces.get_mut(&id) {
                corners.reverse();
            }
        }
        Ok(())
    }

    /// Move vertices by `delta`.
    ///
    /// # Errors
    /// A vertex does not exist. Nothing moves then.
    pub fn translate_vertices(&mut self, vertices: &[u64], delta: V3) -> Result<(), String> {
        for id in vertices {
            self.position(*id)?;
        }
        for id in vertices {
            if let Some(p) = self.model.vertices.get_mut(id) {
                *p = add(*p, delta);
            }
        }
        Ok(())
    }

    /// Join vertices within `distance` of each other into the one with the
    /// lowest id. A face left with fewer than three corners is removed, and
    /// a corner that lands next to itself is dropped.
    ///
    /// # Errors
    /// `distance` is negative.
    pub fn weld(&mut self, distance: f64) -> Result<Change, String> {
        if distance < 0.0 || distance.is_nan() {
            return Err("the weld distance cannot be negative".into());
        }
        let root = self.weld_roots(distance, None);
        Ok(self.merge_into(&root))
    }

    /// `weld`, but only among the selected vertices: each cluster of selected
    /// vertices within `distance` of each other (transitively) joins into one
    /// vertex at the cluster's centre. Unselected vertices never move or
    /// join. The selection becomes the surviving vertices.
    ///
    /// # Errors
    /// Nothing is selected, or `distance` is negative.
    pub fn weld_selection(&mut self, distance: f64) -> Result<Change, String> {
        if distance < 0.0 || distance.is_nan() {
            return Err("the weld distance cannot be negative".into());
        }
        let chosen = self.selection.vertices.clone();
        if chosen.is_empty() {
            return Err("nothing is selected".into());
        }
        let root = self.weld_roots(distance, Some(&chosen));
        let mut clusters: BTreeMap<u64, Vec<V3>> = BTreeMap::new();
        for (id, top) in &root {
            if let Some(p) = self.model.vertices.get(id) {
                clusters.entry(*top).or_default().push(*p);
            }
        }
        for (top, points) in clusters {
            if points.len() > 1 {
                let mut sum = [0.0; 3];
                for p in &points {
                    sum = add(sum, *p);
                }
                let n = f64::from(u32::try_from(points.len()).unwrap_or(u32::MAX));
                self.model.vertices.insert(top, scale(sum, 1.0 / n));
            }
        }
        let change = self.merge_into(&root);
        let kept: BTreeSet<u64> = chosen
            .iter()
            .filter(|v| self.model.vertices.contains_key(v))
            .copied()
            .collect();
        self.apply_selection(crate::select::SetOp::Set, kept, BTreeSet::new(), BTreeSet::new());
        Ok(change)
    }

    /// Replace each vertex by `root[vertex]` in every face, drop faces that
    /// collapse and vertices left loose, and carry weights, objects and
    /// parts over to the kept vertex.
    pub(crate) fn merge_into(&mut self, root: &BTreeMap<u64, u64>) -> Change {
        let mut change = Change::default();
        let mut orphaned = BTreeSet::new();
        let face_ids: Vec<u64> = self.model.faces.keys().copied().collect();
        for id in face_ids {
            let corners = self.model.faces.get(&id).cloned().unwrap_or_default();
            let mut mapped: Vec<u64> = Vec::new();
            for corner in corners {
                let to = root.get(&corner).copied().unwrap_or(corner);
                if mapped.last() != Some(&to) {
                    mapped.push(to);
                }
            }
            while mapped.len() > 1 && mapped.first() == mapped.last() {
                mapped.pop();
            }
            let distinct: BTreeSet<_> = mapped.iter().collect();
            if mapped.len() < 3 || distinct.len() != mapped.len() {
                orphaned.extend(mapped);
                self.model.faces.remove(&id);
                self.model.uvs.remove(&id);
                change.removed_faces.push(id);
                continue;
            }
            if let Some(uvs) = self.model.uvs.get_mut(&id) {
                let mut moved = BTreeMap::new();
                for (vertex, uv) in std::mem::take(uvs) {
                    moved.entry(root.get(&vertex).copied().unwrap_or(vertex)).or_insert(uv);
                }
                *uvs = moved;
            }
            self.model.faces.insert(id, mapped);
        }
        for (&from, &to) in root {
            if from != to {
                self.model.vertices.remove(&from);
                self.model.weights.remove(&from);
                for object in self.model.objects.values_mut() {
                    if object.vertices.contains(&from) && !object.vertices.contains(&to) {
                        object.vertices.push(to);
                    }
                    object.vertices.retain(|v| *v != from);
                }
                self.remap_vertex(from, to);
                change.removed_vertices.push(from);
            }
        }
        change.removed_vertices.extend(self.drop_loose(orphaned));
        change
    }

    /// Each vertex's lowest-id neighbour within `distance`, transitively.
    fn weld_roots(&self, distance: f64, only: Option<&BTreeSet<u64>>) -> BTreeMap<u64, u64> {
        let mut order: Vec<(u64, V3)> = self
            .model
            .vertices
            .iter()
            .filter(|(id, _)| only.is_none_or(|set| set.contains(id)))
            .map(|(id, p)| (*id, *p))
            .collect();
        order.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]));
        let mut root: BTreeMap<u64, u64> = order.iter().map(|(id, _)| (*id, *id)).collect();
        let find = |root: &BTreeMap<u64, u64>, mut id: u64| {
            while let Some(&up) = root.get(&id) {
                if up == id {
                    break;
                }
                id = up;
            }
            id
        };
        for (i, (a, pa)) in order.iter().enumerate() {
            for (b, pb) in &order[i + 1..] {
                if pb[0] - pa[0] > distance {
                    break;
                }
                if length(sub(*pb, *pa)) <= distance {
                    let (ra, rb) = (find(&root, *a), find(&root, *b));
                    root.insert(ra.max(rb), ra.min(rb));
                }
            }
        }
        let keys: Vec<u64> = root.keys().copied().collect();
        for id in keys {
            let top = find(&root, id);
            root.insert(id, top);
        }
        root
    }

    /// Add the mirror image of the mesh across the plane through the origin
    /// whose normal is `axis` (0 x, 1 y, 2 z). A vertex within `weld_distance`
    /// of the plane is moved onto it and shared by the two sides; a face
    /// wholly on the plane is not copied. The copies are wound the other
    /// way so they face out.
    ///
    /// # Errors
    /// `axis` is not 0, 1 or 2, or `weld_distance` is negative.
    pub fn mirror(&mut self, axis: usize, weld_distance: f64) -> Result<Change, String> {
        self.mirror_with_images(axis, weld_distance).map(|(change, _)| change)
    }

    /// [`Mesh::mirror`], and each vertex's image: its copy, or itself when
    /// it is on the plane.
    pub(crate) fn mirror_with_images(&mut self, axis: usize, weld_distance: f64) -> Result<(Change, BTreeMap<u64, u64>), String> {
        if axis > 2 {
            return Err("the axis is 0 (x), 1 (y) or 2 (z)".into());
        }
        if weld_distance < 0.0 || weld_distance.is_nan() {
            return Err("the weld distance cannot be negative".into());
        }
        let mut change = Change::default();
        let mut image: BTreeMap<u64, u64> = BTreeMap::new();
        let sources: Vec<(u64, V3)> = self.model.vertices.iter().map(|(id, p)| (*id, *p)).collect();
        for (id, position) in sources {
            if position[axis].abs() * 2.0 <= weld_distance {
                if let Some(p) = self.model.vertices.get_mut(&id) {
                    p[axis] = 0.0;
                }
                image.insert(id, id);
            } else {
                let mut flipped = position;
                flipped[axis] = -flipped[axis];
                let new = self.clone_vertex(id, flipped);
                image.insert(id, new);
                change.added_vertices.push(new);
            }
        }
        let faces: Vec<(u64, Vec<u64>)> = self.model.faces.iter().map(|(id, c)| (*id, c.clone())).collect();
        for (id, corners) in faces {
            let copy: Vec<u64> = corners.iter().rev().filter_map(|c| image.get(c).copied()).collect();
            if corners.iter().all(|c| image.get(c) == Some(c)) {
                continue;
            }
            let new = self.push_face(copy);
            if let Some(uvs) = self.model.uvs.get(&id).cloned() {
                let moved = uvs.iter().filter_map(|(v, uv)| image.get(v).map(|n| (*n, *uv))).collect();
                self.model.uvs.insert(new, moved);
            }
            change.added_faces.push(new);
        }
        Ok((change, image))
    }

    fn chosen_faces(&self, faces: &[u64]) -> Result<BTreeSet<u64>, String> {
        for id in faces {
            self.face(*id)?;
        }
        Ok(faces.iter().copied().collect())
    }
}
