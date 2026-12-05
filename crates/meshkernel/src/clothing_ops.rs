//! Blender batch 1, the operators that make clothing from body faces:
//! duplicate, separate to a part, shrink/fatten along normals, and smooth.
//! Each acts on the selection and is deterministic.

use std::collections::{BTreeMap, BTreeSet};

use crate::select::Mode;
use crate::vec3::{add, length, newell, scale, sub, unit, V3};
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
    /// With `proportional`, vertices within its radius of the selection move
    /// too, each along its own normal by `distance` times the falloff
    /// weight (and its paint freedom), so the push fades into the
    /// surroundings instead of leaving a hard step at the selection edge.
    ///
    /// # Errors
    /// Nothing is selected, the distance is not finite, or the radius is
    /// not above zero.
    pub fn shrink_fatten(
        &mut self,
        distance: f64,
        proportional: Option<crate::select::Proportional>,
    ) -> Result<(), String> {
        if !distance.is_finite() {
            return Err("the distance is finite".into());
        }
        if self.selection.vertices.is_empty() {
            return Err("nothing is selected".into());
        }
        let mut moving: BTreeMap<u64, f64> =
            self.selection.vertices.iter().map(|v| (*v, 1.0)).collect();
        if let Some(prop) = proportional {
            if prop.radius.is_nan() || prop.radius <= 0.0 {
                return Err("the proportional radius is above zero".into());
            }
            let reach = prop.connected.then(|| self.linked_to_selection());
            let selected: Vec<V3> = self
                .selection
                .vertices
                .iter()
                .filter_map(|v| self.model.vertices.get(v).copied())
                .collect();
            for (&id, &p) in &self.model.vertices {
                if self.selection.vertices.contains(&id)
                    || reach.as_ref().is_some_and(|r| !r.contains(&id))
                {
                    continue;
                }
                let d = selected
                    .iter()
                    .map(|q| length(sub(p, *q)))
                    .fold(f64::INFINITY, f64::min);
                if d < prop.radius {
                    moving.insert(id, prop.falloff.weight(d / prop.radius) * self.freedom(id));
                }
            }
        }
        let normals = self.normals_at(&moving.keys().copied().collect());
        for (v, n) in normals {
            let weight = moving.get(&v).copied().unwrap_or(0.0);
            if let Some(p) = self.model.vertices.get_mut(&v) {
                *p = add(*p, scale(n, distance * weight));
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

    /// Smooth the selection until relief narrower than `scale` (world
    /// units) is gone and broader forms stay. A scale under two edges is
    /// raised to two edges, the finest relief the mesh can hold. `scale` is a wavelength: the
    /// distance from one band or bump to the next. Returns the steps taken.
    ///
    /// Laplacian takes as many steps of 0.5 as cut a wave `scale` long to
    /// a twentieth (up to 5000), and shrinks broad forms as it goes. Taubin
    /// here keeps the volume a different way from its per-step back pass,
    /// which leaves any wave longer than about nine edges as it found it
    /// (its pass band is fixed at 0.1): the same smoothing `S` is run, then
    /// what it took away is smoothed by `S` and given back, `2S − S²`. Broad
    /// forms, which `S` barely touches, come back almost whole; waves under
    /// the scale, which `S` cuts to a twentieth, come back at a tenth.
    ///
    /// # Errors
    /// A scale that is not positive, nothing selected, or relax (which moves along the surface only and removes
    /// no relief).
    pub fn smooth_selection_to_scale(
        &mut self,
        scale: f64,
        mode: SmoothMode,
    ) -> Result<u32, String> {
        if !(scale.is_finite() && scale > 0.0) {
            return Err("scale is a world distance above zero".into());
        }
        if mode == SmoothMode::Relax {
            return Err("relax moves along the surface and removes no relief; use taubin or laplacian with scale".into());
        }
        if self.selection.vertices.is_empty() {
            return Err("nothing is selected".into());
        }
        let edge = self.mean_edge().max(1e-12);
        // A wave under two edges cannot exist on this mesh: smooth the finest
        // one that can, two edges long. The caller reports the scale used.
        let edges_per_wave = (scale / edge).max(2.0);
        // The per-step pull on a wave that many edges long, when half a
        // vertex's neighbours lie across it.
        let pull = (1.0 - (std::f64::consts::TAU / edges_per_wave).cos()) / 2.0;
        let keep = 1.0 - 0.5 * pull;
        let mut steps = 1u32;
        while steps < 5000 && keep.powf(f64::from(steps)) > 0.05 {
            steps += 1;
        }
        let grid = Grid::of(self);
        let start: Vec<V3> = grid.ids.iter().map(|v| self.model.vertices[v]).collect();
        let smooth = grid.smoothed(&start, steps);
        let result = if mode == SmoothMode::Taubin {
            let lost: Vec<V3> = start
                .iter()
                .zip(&smooth)
                .map(|(a, b)| sub(*a, *b))
                .collect();
            let back = grid.smoothed(&lost, steps);
            smooth.iter().zip(&back).map(|(a, b)| add(*a, *b)).collect()
        } else {
            smooth
        };
        // The mask scales the whole change, not each step: over thousands
        // of steps a vertex left a tenth free would otherwise end up as
        // smoothed as a free one.
        for &(i, free) in &grid.moving {
            let blended = add(start[i], crate::vec3::scale(sub(result[i], start[i]), free));
            self.model.vertices.insert(grid.ids[i], blended);
        }
        Ok(steps)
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

impl Mesh {
    /// `values` after `steps` Laplacian steps of 0.5 over the selection's
    /// edges (as [`Mesh::smooth_selection_to_scale`] smooths positions).
    pub(crate) fn smoothed_values(
        &self,
        values: &BTreeMap<u64, f64>,
        steps: u32,
    ) -> BTreeMap<u64, f64> {
        let grid = Grid::of(self);
        let field: Vec<V3> = grid
            .ids
            .iter()
            .map(|v| [values.get(v).copied().unwrap_or(0.0), 0.0, 0.0])
            .collect();
        let out = grid.smoothed(&field, steps);
        grid.ids
            .iter()
            .zip(out)
            .filter(|(v, _)| values.contains_key(v))
            .map(|(v, p)| (*v, p[0]))
            .collect()
    }
}

/// The selection's smoothing topology on index arrays, for the thousands
/// of steps a scale needs.
struct Grid {
    ids: Vec<u64>,
    around: Vec<Vec<usize>>,
    /// Selected, not on an open edge, and how free the mask leaves it.
    moving: Vec<(usize, f64)>,
}

impl Grid {
    fn of(mesh: &Mesh) -> Self {
        let ids: Vec<u64> = mesh.model.vertices.keys().copied().collect();
        let at: BTreeMap<u64, usize> = ids.iter().enumerate().map(|(i, v)| (*v, i)).collect();
        let mut uses: BTreeMap<[u64; 2], usize> = BTreeMap::new();
        for corners in mesh.model.faces.values() {
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
            }
        }
        let mut around: Vec<Vec<usize>> = vec![Vec::new(); ids.len()];
        let mut open = vec![false; ids.len()];
        for (e, n) in &uses {
            let (Some(&a), Some(&b)) = (at.get(&e[0]), at.get(&e[1])) else {
                continue;
            };
            around[a].push(b);
            around[b].push(a);
            if *n == 1 {
                open[a] = true;
                open[b] = true;
            }
        }
        let moving = mesh
            .selection
            .vertices
            .iter()
            .filter_map(|v| at.get(v).map(|i| (*i, mesh.freedom(*v))))
            .filter(|(i, free)| !open[*i] && !around[*i].is_empty() && *free > 0.0)
            .collect();
        Self {
            ids,
            around,
            moving,
        }
    }

    /// `field` after `steps` Laplacian steps of 0.5 on the moving vertices.
    fn smoothed(&self, field: &[V3], steps: u32) -> Vec<V3> {
        let mut now = field.to_vec();
        let mut next = now.clone();
        for _ in 0..steps {
            for &(i, _) in &self.moving {
                let near = &self.around[i];
                let sum = near.iter().fold([0.0; 3], |a, j| add(a, now[*j]));
                let mean = scale(sum, 1.0 / crate::reference::count(near.len()));
                next[i] = add(now[i], scale(sub(mean, now[i]), 0.5));
            }
            for &(i, _) in &self.moving {
                now[i] = next[i];
            }
        }
        now
    }
}
