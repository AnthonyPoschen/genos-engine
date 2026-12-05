//! Blender batch 1, the operators that make clothing from body faces:
//! duplicate, separate to a part, shrink/fatten along normals, and smooth.
//! Each acts on the selection and is deterministic.

use std::collections::{BTreeMap, BTreeSet};

use crate::select::Mode;
use crate::vec3::{add, newell, scale, sub, unit, V3};
use crate::{Change, Mesh};

/// How [`Mesh::smooth_selection_as`] smooths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SmoothMode {
    Laplacian,
    Relax,
    Taubin,
}

impl SmoothMode {
    /// # Errors
    /// An unknown name.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "laplacian" => Ok(Self::Laplacian),
            "relax" => Ok(Self::Relax),
            "taubin" => Ok(Self::Taubin),
            other => Err(format!("mode is laplacian, relax or taubin, not {other}")),
        }
    }
}

impl Mesh {
    /// Copy the selected faces onto new vertices in the same places, as
    /// Blender's Duplicate (Shift D) without the move. The copies are selected.
    ///
    /// # Errors
    /// No faces are selected.
    pub fn duplicate_selection(&mut self) -> Result<Change, String> {
        let faces: Vec<u64> = self.selection.faces.iter().copied().collect();
        if faces.is_empty() {
            return Err("no faces are selected".into());
        }
        let mut copy: BTreeMap<u64, u64> = BTreeMap::new();
        let mut change = Change::default();
        for face in &faces {
            let corners = self.face(*face)?.clone();
            let mut new_corners = Vec::with_capacity(corners.len());
            for c in &corners {
                let id = if let Some(id) = copy.get(c) {
                    *id
                } else {
                    let id = self.clone_vertex(*c, self.position(*c)?);
                    copy.insert(*c, id);
                    change.added_vertices.push(id);
                    id
                };
                new_corners.push(id);
            }
            let uvs = self.model.uvs.get(face).cloned();
            let new_face = self.push_face(new_corners);
            if let Some(uvs) = uvs {
                let moved = uvs
                    .into_iter()
                    .filter_map(|(v, uv)| copy.get(&v).map(|n| (*n, uv)))
                    .collect();
                self.model.uvs.insert(new_face, moved);
            }
            change.added_faces.push(new_face);
        }
        self.selection.mode = Mode::Face;
        self.set_selected_faces(change.added_faces.iter().copied().collect());
        Ok(change)
    }

    /// Move the selected faces into a new part named `name`, as Blender's
    /// Separate (P) by selection: the faces are duplicated, the originals
    /// deleted, and the copies belong to the new part only.
    ///
    /// # Errors
    /// No faces, or the part name is empty or taken.
    pub fn separate_selection(
        &mut self,
        name: &str,
        parent: Option<&str>,
    ) -> Result<Change, String> {
        if name.is_empty() || self.parts.contains_key(name) {
            return Err(format!("part name {name:?} is empty or already used"));
        }
        let originals: Vec<u64> = self.selection.faces.iter().copied().collect();
        let mut change = self.duplicate_selection()?;
        let removed = self.delete_faces(&originals)?;
        change.removed_faces.extend(removed.removed_faces);
        change.removed_vertices.extend(removed.removed_vertices);
        let fresh: BTreeSet<u64> = change.added_vertices.iter().copied().collect();
        for part in self.parts.values_mut() {
            part.vertices.retain(|v| !fresh.contains(v));
        }
        let vertices: Vec<u64> = fresh.into_iter().collect();
        self.add_part(name, parent, &vertices, &[])?;
        self.prune_selection();
        Ok(change)
    }

    /// The area-weighted normal at each vertex in `vertices`.
    pub(crate) fn normals_at(&self, vertices: &BTreeSet<u64>) -> BTreeMap<u64, V3> {
        self.normals_posed(vertices, &self.model.vertices)
    }

    /// As [`Mesh::normals_at`], with the vertices at `positions` (a pose).
    pub(crate) fn normals_posed(
        &self,
        vertices: &BTreeSet<u64>,
        positions: &BTreeMap<u64, V3>,
    ) -> BTreeMap<u64, V3> {
        let mut sum: BTreeMap<u64, V3> = vertices.iter().map(|v| (*v, [0.0; 3])).collect();
        for corners in self.model.faces.values() {
            if !corners.iter().any(|c| vertices.contains(c)) {
                continue;
            }
            let points: Vec<V3> = corners
                .iter()
                .filter_map(|c| positions.get(c).copied())
                .collect();
            let n = newell(&points);
            for c in corners {
                if let Some(s) = sum.get_mut(c) {
                    *s = add(*s, n);
                }
            }
        }
        sum.into_iter()
            .filter_map(|(v, n)| unit(n).map(|u| (v, u)))
            .collect()
    }

    /// Move each selected vertex `distance` along its normal, as Blender's
    /// Shrink/Fatten (Alt S): positive grows the surface outward.
    ///
    /// # Errors
    /// Nothing is selected or the distance is not finite.
    pub fn shrink_fatten(&mut self, distance: f64) -> Result<(), String> {
        if !distance.is_finite() {
            return Err("the distance is finite".into());
        }
        if self.selection.vertices.is_empty() {
            return Err("nothing is selected".into());
        }
        let normals = self.normals_at(&self.selection.vertices.clone());
        for (v, n) in normals {
            if let Some(p) = self.model.vertices.get_mut(&v) {
                *p = add(*p, scale(n, distance));
            }
        }
        Ok(())
    }

    /// Laplacian smoothing of the selected vertices, as Blender's Smooth
    /// Vertices: each step moves a vertex `factor` of the way to the mean of
    /// its edge neighbours. Vertices on an open boundary stay put.
    ///
    /// # Errors
    /// Nothing is selected, a factor outside 0 to 1, or more than 100 steps.
    pub fn smooth_selection(&mut self, factor: f64, repeat: u32) -> Result<(), String> {
        self.smooth_selection_as(factor, repeat, SmoothMode::Laplacian)
    }

    /// [`Mesh::smooth_selection`] as plain Laplacian, relax (along the
    /// surface only: each step's part along the vertex normal is taken out)
    /// or Taubin (each step followed by a back step that keeps the volume).
    ///
    /// # Errors
    /// As [`Mesh::smooth_selection`].
    pub fn smooth_selection_as(
        &mut self,
        factor: f64,
        repeat: u32,
        mode: SmoothMode,
    ) -> Result<(), String> {
        if !(0.0..=1.0).contains(&factor) {
            return Err("the smoothing factor is 0 to 1".into());
        }
        if repeat == 0 || repeat > 100 {
            return Err("repeat is 1 to 100".into());
        }
        if self.selection.vertices.is_empty() {
            return Err("nothing is selected".into());
        }
        let mut uses: BTreeMap<[u64; 2], usize> = BTreeMap::new();
        for corners in self.model.faces.values() {
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
            }
        }
        let open: BTreeSet<u64> = uses
            .iter()
            .filter(|(_, n)| **n == 1)
            .flat_map(|(e, _)| [e[0], e[1]])
            .collect();
        let mut neighbours: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        for e in uses.keys() {
            neighbours.entry(e[0]).or_default().insert(e[1]);
            neighbours.entry(e[1]).or_default().insert(e[0]);
        }
        let moving: Vec<u64> = self
            .selection
            .vertices
            .iter()
            .copied()
            .filter(|v| !open.contains(v))
            .collect();
        let passes: Vec<f64> = match mode {
            SmoothMode::Taubin => vec![factor, crate::deform_ops::taubin_mu(factor)],
            SmoothMode::Laplacian | SmoothMode::Relax => vec![factor],
        };
        let ids: BTreeSet<u64> = moving.iter().copied().collect();
        for factor in std::iter::repeat_n(passes, usize::try_from(repeat).unwrap_or(1)).flatten() {
            let normals = if mode == SmoothMode::Relax {
                self.normals_at(&ids)
            } else {
                BTreeMap::new()
            };
            let mut next = Vec::with_capacity(moving.len());
            for v in &moving {
                let Some(around) = neighbours.get(v) else {
                    continue;
                };
                let points: Vec<V3> = around
                    .iter()
                    .filter_map(|n| self.model.vertices.get(n).copied())
                    .collect();
                let Some(&p) = self.model.vertices.get(v) else {
                    continue;
                };
                if points.is_empty() {
                    continue;
                }
                let mean = crate::vec3::centroid(&points);
                let mut step = scale(sub(mean, p), factor * self.freedom(*v));
                if let Some(n) = normals.get(v) {
                    step = crate::deform_ops::along_surface(step, *n);
                }
                next.push((*v, add(p, step)));
            }
            for (v, p) in next {
                self.model.vertices.insert(v, p);
            }
        }
        Ok(())
    }
}
