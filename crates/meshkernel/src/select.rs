//! A persistent selection on the mesh, in vertex, edge or face mode, and
//! the editing operations that act on it.
//!
//! A selection is part of the mesh, so it is journaled, undone and
//! compared like any other edit. Every operation is deterministic: the
//! same mesh, selection and arguments give the same mesh, because every
//! set is ordered by id and every walk starts from the lowest id.

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{add, centroid, length, newell, scale, sub, unit, V3};
use crate::{Change, Mesh};

/// What the selection counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    Vertex,
    Edge,
    #[default]
    Face,
}

impl Mode {
    /// # Errors
    /// The name is not vertex, edge or face.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "vertex" => Ok(Self::Vertex),
            "edge" => Ok(Self::Edge),
            "face" => Ok(Self::Face),
            other => Err(format!("mode is vertex, edge or face, not {other}")),
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Vertex => "vertex",
            Self::Edge => "edge",
            Self::Face => "face",
        }
    }
}

/// How a new set combines with the current selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetOp {
    Set,
    Add,
    Subtract,
    Intersect,
}

impl SetOp {
    /// # Errors
    /// The name is not one of the four.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "set" => Ok(Self::Set),
            "add" | "union" => Ok(Self::Add),
            "subtract" => Ok(Self::Subtract),
            "intersect" => Ok(Self::Intersect),
            other => Err(format!(
                "op is set, add, subtract or intersect, not {other}"
            )),
        }
    }
}

/// The selected elements. Vertices, edges and faces are kept consistent
/// with the mode, as Blender flushes them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub mode: Mode,
    pub vertices: BTreeSet<u64>,
    /// Edges as (lower id, higher id).
    pub edges: BTreeSet<[u64; 2]>,
    pub faces: BTreeSet<u64>,
}

/// Pivot for a transform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pivot {
    /// Mean of the selected vertices.
    Median,
    /// Centre of the selection's bounding box.
    Bounds,
    Point(V3),
}

/// How far a proportional edit reaches, and how it falls off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proportional {
    pub radius: f64,
    pub falloff: Falloff,
    /// Reach only vertices joined to the selection by edges (the default),
    /// so a separate part close by (an eyeball under a socket being moved)
    /// stays put; false reaches every vertex within the radius.
    pub connected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Falloff {
    Smooth,
    Linear,
    Sphere,
    Constant,
}

impl Falloff {
    /// # Errors
    /// Unknown name.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "smooth" => Ok(Self::Smooth),
            "linear" => Ok(Self::Linear),
            "sphere" => Ok(Self::Sphere),
            "constant" => Ok(Self::Constant),
            other => Err(format!(
                "falloff is smooth, linear, sphere or constant, not {other}"
            )),
        }
    }

    /// Weight at `t` = distance / radius, in 0..1.
    pub(crate) fn weight(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Smooth => {
                let u = 1.0 - t;
                u * u * (3.0 - 2.0 * u)
            }
            Self::Linear => 1.0 - t,
            Self::Sphere => (1.0 - t * t).max(0.0).sqrt(),
            Self::Constant => 1.0,
        }
    }
}

/// What a selection covers, as an agent checks it before acting.
#[derive(Clone, Debug, PartialEq)]
pub struct Inspect {
    pub mode: Mode,
    pub vertices: usize,
    pub edges: usize,
    pub faces: usize,
    pub bounds: Option<(V3, V3)>,
    pub centroid: V3,
    pub normal: V3,
    /// Connected pieces: faces joined by an edge, or vertices joined by an edge.
    pub components: usize,
    /// Edges on the outline of the selected faces.
    pub boundary_edges: usize,
}

fn key(a: u64, b: u64) -> [u64; 2] {
    if a < b {
        [a, b]
    } else {
        [b, a]
    }
}

impl Mesh {
    /// Every edge of the mesh, once.
    #[must_use]
    pub fn all_edges(&self) -> BTreeSet<[u64; 2]> {
        let mut out = BTreeSet::new();
        for corners in self.model.faces.values() {
            for (i, &a) in corners.iter().enumerate() {
                out.insert(key(a, corners[(i + 1) % corners.len()]));
            }
        }
        out
    }

    pub(crate) fn edge_faces(&self) -> BTreeMap<[u64; 2], Vec<u64>> {
        let mut out: BTreeMap<[u64; 2], Vec<u64>> = BTreeMap::new();
        for (&id, corners) in &self.model.faces {
            for (i, &a) in corners.iter().enumerate() {
                out.entry(key(a, corners[(i + 1) % corners.len()]))
                    .or_default()
                    .push(id);
            }
        }
        out
    }

    pub(crate) fn face_normal(&self, id: u64) -> Option<V3> {
        let corners = self.model.faces.get(&id)?;
        let points: Vec<V3> = corners
            .iter()
            .filter_map(|c| self.model.vertices.get(c).copied())
            .collect();
        unit(newell(&points))
    }

    fn face_centre(&self, id: u64) -> Option<V3> {
        let corners = self.model.faces.get(&id)?;
        let points: Vec<V3> = corners
            .iter()
            .filter_map(|c| self.model.vertices.get(c).copied())
            .collect();
        (!points.is_empty()).then(|| centroid(&points))
    }

    pub(crate) fn vertex_normal(&self, id: u64) -> V3 {
        let mut sum = [0.0; 3];
        for (&face, corners) in &self.model.faces {
            if corners.contains(&id) {
                let points: Vec<V3> = corners
                    .iter()
                    .filter_map(|c| self.model.vertices.get(c).copied())
                    .collect();
                let _ = face;
                sum = add(sum, newell(&points));
            }
        }
        unit(sum).unwrap_or([0.0; 3])
    }

    /// Set the mode, converting the current selection the way Blender does:
    /// to a smaller element, everything the selection touches; to a larger
    /// one, only elements whose corners are all selected.
    pub fn set_select_mode(&mut self, mode: Mode) {
        self.selection.mode = mode;
        self.flush_from_vertices_or_faces();
    }

    fn flush_from_vertices_or_faces(&mut self) {
        let mode = self.selection.mode;
        match mode {
            Mode::Vertex => {
                let v = self.selection.vertices.clone();
                self.flush_vertices(v);
            }
            Mode::Edge => {
                let mut edges: BTreeSet<[u64; 2]> = self.selection.edges.clone();
                for e in self.all_edges() {
                    if self.selection.vertices.contains(&e[0])
                        && self.selection.vertices.contains(&e[1])
                    {
                        edges.insert(e);
                    }
                }
                self.flush_edges(edges);
            }
            Mode::Face => {
                let mut faces = self.selection.faces.clone();
                for (&id, corners) in &self.model.faces {
                    if !corners.is_empty()
                        && corners.iter().all(|c| self.selection.vertices.contains(c))
                    {
                        faces.insert(id);
                    }
                }
                self.flush_faces(faces);
            }
        }
    }

    pub(crate) fn flush_vertices(&mut self, vertices: BTreeSet<u64>) {
        let vertices: BTreeSet<u64> = vertices
            .into_iter()
            .filter(|v| self.model.vertices.contains_key(v))
            .collect();
        self.selection.edges = self
            .all_edges()
            .into_iter()
            .filter(|e| vertices.contains(&e[0]) && vertices.contains(&e[1]))
            .collect();
        self.selection.faces = self
            .model
            .faces
            .iter()
            .filter(|(_, c)| !c.is_empty() && c.iter().all(|v| vertices.contains(v)))
            .map(|(id, _)| *id)
            .collect();
        self.selection.vertices = vertices;
    }

    fn flush_edges(&mut self, edges: BTreeSet<[u64; 2]>) {
        let all = self.all_edges();
        let edges: BTreeSet<[u64; 2]> = edges.into_iter().filter(|e| all.contains(e)).collect();
        self.selection.vertices = edges.iter().flat_map(|e| [e[0], e[1]]).collect();
        self.selection.faces = self
            .model
            .faces
            .iter()
            .filter(|(_, c)| {
                !c.is_empty()
                    && (0..c.len()).all(|i| edges.contains(&key(c[i], c[(i + 1) % c.len()])))
            })
            .map(|(id, _)| *id)
            .collect();
        self.selection.edges = edges;
    }

    pub(crate) fn flush_faces(&mut self, faces: BTreeSet<u64>) {
        let faces: BTreeSet<u64> = faces
            .into_iter()
            .filter(|f| self.model.faces.contains_key(f))
            .collect();
        let mut vertices = BTreeSet::new();
        let mut edges = BTreeSet::new();
        for f in &faces {
            if let Some(c) = self.model.faces.get(f) {
                for (i, &a) in c.iter().enumerate() {
                    vertices.insert(a);
                    edges.insert(key(a, c[(i + 1) % c.len()]));
                }
            }
        }
        self.selection.vertices = vertices;
        self.selection.edges = edges;
        self.selection.faces = faces;
    }

    /// Select exactly `faces` in face mode.
    pub(crate) fn set_selected_faces(&mut self, faces: BTreeSet<u64>) {
        self.selection.mode = Mode::Face;
        self.flush_faces(faces);
    }

    /// Drop selected ids the mesh no longer has, then flush.
    pub fn prune_selection(&mut self) {
        match self.selection.mode {
            Mode::Vertex => {
                let v = self.selection.vertices.clone();
                self.flush_vertices(v);
            }
            Mode::Edge => {
                let e = self.selection.edges.clone();
                self.flush_edges(e);
            }
            Mode::Face => {
                let f = self.selection.faces.clone();
                self.flush_faces(f);
            }
        }
    }

    /// Replace or combine the selection with `vertices`, `edges` or
    /// `faces` (only the one matching the mode is read).
    pub fn apply_selection(
        &mut self,
        op: SetOp,
        vertices: BTreeSet<u64>,
        edges: BTreeSet<[u64; 2]>,
        faces: BTreeSet<u64>,
    ) {
        fn combine<T: Ord + Clone>(
            op: SetOp,
            current: &BTreeSet<T>,
            new: BTreeSet<T>,
        ) -> BTreeSet<T> {
            match op {
                SetOp::Set => new,
                SetOp::Add => current.union(&new).cloned().collect(),
                SetOp::Subtract => current.difference(&new).cloned().collect(),
                SetOp::Intersect => current.intersection(&new).cloned().collect(),
            }
        }
        match self.selection.mode {
            Mode::Vertex => {
                let v = combine(op, &self.selection.vertices, vertices);
                self.flush_vertices(v);
            }
            Mode::Edge => {
                let e = combine(op, &self.selection.edges, edges);
                self.flush_edges(e);
            }
            Mode::Face => {
                let f = combine(op, &self.selection.faces, faces);
                self.flush_faces(f);
            }
        }
    }

    /// Elements whose vertices all pass `keep`, in every mode, for a select
    /// criterion defined on vertices. Faces use their centre when `centre` is set.
    pub fn by_vertex(
        &self,
        keep: impl Fn(u64, V3) -> bool,
        centre_for_faces: bool,
    ) -> (BTreeSet<u64>, BTreeSet<[u64; 2]>, BTreeSet<u64>) {
        let vertices: BTreeSet<u64> = self
            .model
            .vertices
            .iter()
            .filter(|(id, p)| keep(**id, **p))
            .map(|(id, _)| *id)
            .collect();
        let edges = self
            .all_edges()
            .into_iter()
            .filter(|e| vertices.contains(&e[0]) && vertices.contains(&e[1]))
            .collect();
        let faces = self
            .model
            .faces
            .iter()
            .filter(|(id, c)| {
                if centre_for_faces {
                    self.face_centre(**id).is_some_and(|p| keep(0, p))
                } else {
                    !c.is_empty() && c.iter().all(|v| vertices.contains(v))
                }
            })
            .map(|(id, _)| *id)
            .collect();
        (vertices, edges, faces)
    }

    /// Faces whose normal is within `degrees` of `direction`; vertices and
    /// edges whose vertex normals are.
    #[must_use]
    pub fn by_normal(
        &self,
        direction: V3,
        degrees: f64,
    ) -> (BTreeSet<u64>, BTreeSet<[u64; 2]>, BTreeSet<u64>) {
        let d = unit(direction).unwrap_or([0.0, 1.0, 0.0]);
        let cos = degrees.to_radians().cos();
        let dot = |n: V3| n[0] * d[0] + n[1] * d[1] + n[2] * d[2];
        let vertices: BTreeSet<u64> = self
            .model
            .vertices
            .keys()
            .copied()
            .filter(|v| dot(self.vertex_normal(*v)) >= cos - 1e-12)
            .collect();
        let edges = self
            .all_edges()
            .into_iter()
            .filter(|e| vertices.contains(&e[0]) && vertices.contains(&e[1]))
            .collect();
        let faces = self
            .model
            .faces
            .keys()
            .copied()
            .filter(|f| self.face_normal(*f).is_some_and(|n| dot(n) >= cos - 1e-12))
            .collect();
        (vertices, edges, faces)
    }

    /// The edge loop through `edge`: across each four-edge vertex, the
    /// opposite edge, until the loop closes or meets a pole or a boundary.
    ///
    /// # Errors
    /// `edge` is not an edge.
    pub fn edge_loop(&self, edge: [u64; 2]) -> Result<BTreeSet<[u64; 2]>, String> {
        self.edge_loop_turning(edge, None)
    }

    /// The edge ring through `edge`: across each quad, the opposite edge.
    /// The faces crossed are the face loop.
    ///
    /// # Errors
    /// `edge` is not an edge.
    pub fn edge_ring(&self, edge: [u64; 2]) -> Result<(BTreeSet<[u64; 2]>, BTreeSet<u64>), String> {
        let start = key(edge[0], edge[1]);
        let edge_faces = self.edge_faces();
        let Some(first) = edge_faces.get(&start) else {
            return Err(format!("{}-{} is not an edge", edge[0], edge[1]));
        };
        let mut edges = BTreeSet::from([start]);
        let mut faces = BTreeSet::new();
        for &face in first.iter().take(2) {
            let (mut at, mut via) = (start, face);
            while let Some(c) = self.model.faces.get(&via) {
                if c.len() != 4 || !faces.insert(via) {
                    break;
                }
                let i = (0..4)
                    .find(|&i| key(c[i], c[(i + 1) % 4]) == at)
                    .unwrap_or(0);
                let opposite = key(c[(i + 2) % 4], c[(i + 3) % 4]);
                if !edges.insert(opposite) {
                    break;
                }
                let Some(next) = edge_faces
                    .get(&opposite)
                    .and_then(|fs| fs.iter().copied().find(|f| *f != via))
                else {
                    break;
                };
                at = opposite;
                via = next;
            }
        }
        Ok((edges, faces))
    }

    /// Grow the selection by one step of connectivity: vertices along an
    /// edge, faces sharing a vertex.
    pub fn grow_selection(&mut self) {
        match self.selection.mode {
            Mode::Face => {
                let verts = self.selection.vertices.clone();
                let faces: BTreeSet<u64> = self
                    .model
                    .faces
                    .iter()
                    .filter(|(_, c)| c.iter().any(|v| verts.contains(v)))
                    .map(|(id, _)| *id)
                    .collect();
                self.flush_faces(faces);
            }
            Mode::Vertex | Mode::Edge => {
                let mut verts = self.selection.vertices.clone();
                for e in self.all_edges() {
                    if self.selection.vertices.contains(&e[0])
                        || self.selection.vertices.contains(&e[1])
                    {
                        verts.insert(e[0]);
                        verts.insert(e[1]);
                    }
                }
                let mode = self.selection.mode;
                self.flush_vertices(verts);
                if mode == Mode::Edge {
                    self.selection.mode = Mode::Edge;
                }
            }
        }
    }

    /// Shrink by one step: drop selected vertices with an unselected
    /// neighbour, and faces that touch an unselected face.
    pub fn shrink_selection(&mut self) {
        let unselected: BTreeSet<u64> = self
            .model
            .vertices
            .keys()
            .copied()
            .filter(|v| !self.selection.vertices.contains(v))
            .collect();
        match self.selection.mode {
            Mode::Face => {
                let outer: BTreeSet<u64> = self
                    .model
                    .faces
                    .iter()
                    .filter(|(id, _)| !self.selection.faces.contains(id))
                    .flat_map(|(_, c)| c.iter().copied())
                    .collect();
                let faces: BTreeSet<u64> = self
                    .selection
                    .faces
                    .iter()
                    .copied()
                    .filter(|f| {
                        self.model
                            .faces
                            .get(f)
                            .is_some_and(|c| c.iter().all(|v| !outer.contains(v)))
                    })
                    .collect();
                self.flush_faces(faces);
            }
            Mode::Vertex | Mode::Edge => {
                let mut keep = self.selection.vertices.clone();
                for e in self.all_edges() {
                    if unselected.contains(&e[0]) {
                        keep.remove(&e[1]);
                    }
                    if unselected.contains(&e[1]) {
                        keep.remove(&e[0]);
                    }
                }
                let mode = self.selection.mode;
                self.flush_vertices(keep);
                self.selection.mode = mode;
            }
        }
    }

    /// Everything connected to the current selection.
    pub fn select_linked(&mut self) {
        let mut verts = self.selection.vertices.clone();
        let edges = self.all_edges();
        loop {
            let before = verts.len();
            for e in &edges {
                if verts.contains(&e[0]) || verts.contains(&e[1]) {
                    verts.insert(e[0]);
                    verts.insert(e[1]);
                }
            }
            if verts.len() == before {
                break;
            }
        }
        let mode = self.selection.mode;
        self.flush_vertices(verts);
        self.selection.mode = mode;
        if mode == Mode::Face {
            let f = self.selection.faces.clone();
            self.flush_faces(f);
        }
    }

    /// The mirror image of the selection across the plane `axis = 0`,
    /// matched within `tolerance`.
    #[must_use]
    pub fn mirrored_vertices(&self, axis: usize, tolerance: f64) -> BTreeSet<u64> {
        let mut out = BTreeSet::new();
        for v in &self.selection.vertices {
            let Some(&p) = self.model.vertices.get(v) else {
                continue;
            };
            let mut q = p;
            q[axis] = -q[axis];
            if let Some((id, _)) = self
                .model
                .vertices
                .iter()
                .map(|(id, r)| (*id, length(sub(*r, q))))
                .filter(|(_, d)| *d <= tolerance)
                .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
            {
                out.insert(id);
            }
        }
        out
    }

    /// Counts, bounds, centre, mean normal, pieces and outline of the selection.
    #[must_use]
    pub fn inspect_selection(&self) -> Inspect {
        let s = &self.selection;
        let points: Vec<V3> = s
            .vertices
            .iter()
            .filter_map(|v| self.model.vertices.get(v).copied())
            .collect();
        let bounds = (!points.is_empty()).then(|| {
            let mut min = [f64::INFINITY; 3];
            let mut max = [f64::NEG_INFINITY; 3];
            for p in &points {
                for k in 0..3 {
                    min[k] = min[k].min(p[k]);
                    max[k] = max[k].max(p[k]);
                }
            }
            (min, max)
        });
        let centre = if points.is_empty() {
            [0.0; 3]
        } else {
            centroid(&points)
        };
        let normal = if s.faces.is_empty() {
            unit(
                s.vertices
                    .iter()
                    .fold([0.0; 3], |acc, v| add(acc, self.vertex_normal(*v))),
            )
            .unwrap_or([0.0; 3])
        } else {
            let sum =
                s.faces
                    .iter()
                    .filter_map(|f| self.model.faces.get(f))
                    .fold([0.0; 3], |acc, c| {
                        let pts: Vec<V3> = c
                            .iter()
                            .filter_map(|v| self.model.vertices.get(v).copied())
                            .collect();
                        add(acc, newell(&pts))
                    });
            unit(sum).unwrap_or([0.0; 3])
        };
        let mut outline: BTreeMap<[u64; 2], usize> = BTreeMap::new();
        for c in s.faces.iter().filter_map(|f| self.model.faces.get(f)) {
            for (i, &a) in c.iter().enumerate() {
                *outline.entry(key(a, c[(i + 1) % c.len()])).or_insert(0) += 1;
            }
        }
        let boundary_edges = outline.values().filter(|n| **n == 1).count();
        let components = if s.mode == Mode::Face {
            components_of(
                &s.faces
                    .iter()
                    .filter_map(|f| self.model.faces.get(f).cloned())
                    .collect::<Vec<_>>(),
            )
        } else {
            let mut parent: BTreeMap<u64, u64> = s.vertices.iter().map(|v| (*v, *v)).collect();
            for e in &s.edges {
                union(&mut parent, e[0], e[1]);
            }
            let roots: BTreeSet<u64> = s.vertices.iter().map(|v| find(&parent, *v)).collect();
            roots.len()
        };
        Inspect {
            mode: s.mode,
            vertices: s.vertices.len(),
            edges: s.edges.len(),
            faces: s.faces.len(),
            bounds,
            centroid: centre,
            normal,
            components,
            boundary_edges,
        }
    }

    fn pivot_point(&self, pivot: Pivot) -> V3 {
        let points: Vec<V3> = self
            .selection
            .vertices
            .iter()
            .filter_map(|v| self.model.vertices.get(v).copied())
            .collect();
        match pivot {
            Pivot::Point(p) => p,
            Pivot::Median => {
                if points.is_empty() {
                    [0.0; 3]
                } else {
                    centroid(&points)
                }
            }
            Pivot::Bounds => self
                .inspect_selection()
                .bounds
                .map_or([0.0; 3], |(a, b)| scale(add(a, b), 0.5)),
        }
    }

    /// Every vertex joined to the selection through edges.
    pub(crate) fn linked_to_selection(&self) -> BTreeSet<u64> {
        let mut around: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for corners in self.model.faces.values() {
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                around.entry(a).or_default().push(b);
                around.entry(b).or_default().push(a);
            }
        }
        let mut seen: BTreeSet<u64> = self.selection.vertices.clone();
        let mut queue: Vec<u64> = seen.iter().copied().collect();
        while let Some(v) = queue.pop() {
            for &u in around.get(&v).map_or(&[][..], Vec::as_slice) {
                if seen.insert(u) {
                    queue.push(u);
                }
            }
        }
        seen
    }

    /// Move each selected vertex to `f(p)`; with proportional editing,
    /// unselected vertices within the radius move part of the way, by falloff.
    ///
    /// # Errors
    /// Nothing is selected, or the radius is not positive.
    pub fn transform_selection(
        &mut self,
        proportional: Option<Proportional>,
        f: impl Fn(V3) -> V3,
    ) -> Result<(), String> {
        if self.selection.vertices.is_empty() {
            return Err("nothing is selected".into());
        }
        let selected: Vec<(u64, V3)> = self
            .selection
            .vertices
            .iter()
            .filter_map(|v| self.model.vertices.get(v).map(|p| (*v, *p)))
            .collect();
        let mut moves: Vec<(u64, V3)> = selected.iter().map(|(v, p)| (*v, f(*p))).collect();
        if let Some(prop) = proportional {
            if prop.radius.is_nan() || prop.radius <= 0.0 {
                return Err("the proportional radius is above zero".into());
            }
            let reach = prop.connected.then(|| self.linked_to_selection());
            for (&id, &p) in &self.model.vertices {
                if self.selection.vertices.contains(&id)
                    || reach.as_ref().is_some_and(|r| !r.contains(&id))
                {
                    continue;
                }
                let d = selected
                    .iter()
                    .map(|(_, q)| length(sub(p, *q)))
                    .fold(f64::INFINITY, f64::min);
                if d < prop.radius {
                    // The paint mask holds vertices the falloff reaches.
                    let w = prop.falloff.weight(d / prop.radius) * self.freedom(id);
                    let target = f(p);
                    moves.push((id, add(p, scale(sub(target, p), w))));
                }
            }
        }
        for (id, p) in moves {
            if let Some(slot) = self.model.vertices.get_mut(&id) {
                *slot = p;
            }
        }
        Ok(())
    }

    /// Move the selection by `delta`.
    ///
    /// # Errors
    /// As [`Mesh::transform_selection`].
    pub fn move_selection(
        &mut self,
        delta: V3,
        proportional: Option<Proportional>,
    ) -> Result<(), String> {
        self.transform_selection(proportional, |p| add(p, delta))
    }

    /// Scale the selection by `factor` per axis about `pivot`.
    ///
    /// # Errors
    /// As [`Mesh::transform_selection`], or a factor that is not finite.
    pub fn scale_selection(
        &mut self,
        factor: V3,
        pivot: Pivot,
        proportional: Option<Proportional>,
    ) -> Result<(), String> {
        if factor.iter().any(|f| !f.is_finite()) {
            return Err("the scale factor is finite".into());
        }
        let c = self.pivot_point(pivot);
        self.transform_selection(proportional, |p| {
            [
                c[0] + (p[0] - c[0]) * factor[0],
                c[1] + (p[1] - c[1]) * factor[1],
                c[2] + (p[2] - c[2]) * factor[2],
            ]
        })
    }

    /// Rotate the selection by `degrees` about `axis` through `pivot`.
    ///
    /// # Errors
    /// As [`Mesh::transform_selection`], or an axis of zero length.
    pub fn rotate_selection(
        &mut self,
        axis: V3,
        degrees: f64,
        pivot: Pivot,
        proportional: Option<Proportional>,
    ) -> Result<(), String> {
        let k = unit(axis).ok_or("the rotation axis has no length")?;
        let centre = self.pivot_point(pivot);
        let (sin, cos) = degrees.to_radians().sin_cos();
        self.transform_selection(proportional, |point| {
            let v = sub(point, centre);
            let along = k[0] * v[0] + k[1] * v[1] + k[2] * v[2];
            let cross = [
                k[1] * v[2] - k[2] * v[1],
                k[2] * v[0] - k[0] * v[2],
                k[0] * v[1] - k[1] * v[0],
            ];
            let turned = [
                v[0] * cos + cross[0] * sin + k[0] * along * (1.0 - cos),
                v[1] * cos + cross[1] * sin + k[1] * along * (1.0 - cos),
                v[2] * cos + cross[2] * sin + k[2] * along * (1.0 - cos),
            ];
            add(centre, turned)
        })
    }

    fn selected_faces(&self) -> Result<Vec<u64>, String> {
        if self.selection.faces.is_empty() {
            return Err("no faces are selected".into());
        }
        Ok(self.selection.faces.iter().copied().collect())
    }

    /// Extrude the selected faces along their normals by `distance`, or
    /// along `direction` when it is given. The selection stays on the
    /// moved faces, as in Blender.
    ///
    /// # Errors
    /// No faces are selected, or the extrude is refused.
    pub fn extrude_selection(
        &mut self,
        distance: f64,
        direction: Option<V3>,
    ) -> Result<Change, String> {
        if self.selection.faces.is_empty() && !self.selection.edges.is_empty() {
            // No direction: `distance` along the averaged normal of the faces
            // the edges border. A zero distance is a zero-length extrude (a
            // new rim in place, to move or scale next).
            let offset = match direction {
                Some(d) => d,
                None if distance == 0.0 => [0.0; 3],
                None => scale(
                    self.open_edge_normal().ok_or("the faces at these edges face every way (a ring round a tube): give a direction")?,
                    distance,
                ),
            };
            return self.extrude_open_edges(offset);
        }
        let faces = self.selected_faces()?;
        let change =
            self.extrude_faces(&faces, if direction.is_some() { 0.0 } else { distance })?;
        self.selection.mode = Mode::Face;
        self.flush_faces(faces.into_iter().collect());
        if let Some(d) = direction {
            let moved: Vec<u64> = self.selection.vertices.iter().copied().collect();
            self.translate_vertices(&moved, d)?;
        }
        Ok(change)
    }

    /// The unit mean normal of the faces that border the selected edges, or
    /// `None` when they face every way and cancel (a ring round a tube).
    fn open_edge_normal(&self) -> Option<V3> {
        let (mut sum, mut n) = ([0.0; 3], 0.0);
        for corners in self.model.faces.values() {
            let borders = (0..corners.len()).any(|i| {
                let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
                self.selection.edges.contains(&if a < b { [a, b] } else { [b, a] })
            });
            if borders {
                sum = add(sum, unit(self.face_normal_of(corners)).unwrap_or([0.0; 3]));
                n += 1.0;
            }
        }
        (n > 0.0 && length(sum) / n > 0.3).then(|| unit(sum)).flatten()
    }

    /// Extrude the selected open-boundary edges (a hole's rim, a neck's
    /// open ring) by `offset`: each edge gets a quad wound like the face it
    /// borders, and the selection moves to the new rim. Every selected edge
    /// must be on the boundary, so a closed surface is never torn.
    ///
    /// # Errors
    /// No edges selected, or a selected edge is not an open boundary edge.
    pub fn extrude_open_edges(&mut self, offset: V3) -> Result<Change, String> {
        let mut owner: BTreeMap<[u64; 2], Vec<[u64; 2]>> = BTreeMap::new();
        for corners in self.model.faces.values() {
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                owner.entry(if a < b { [a, b] } else { [b, a] }).or_default().push([a, b]);
            }
        }
        let edges: Vec<[u64; 2]> = self.selection.edges.iter().copied().collect();
        if edges.is_empty() {
            return Err("no edges are selected".into());
        }
        let mut wound = Vec::new();
        for e in &edges {
            match owner.get(e).map(Vec::as_slice) {
                Some([one]) => wound.push(*one),
                _ => return Err(format!("edge {}-{} is not an open boundary edge: select the rim of a hole or an open ring", e[0], e[1])),
            }
        }
        let mut copy: BTreeMap<u64, u64> = BTreeMap::new();
        let mut change = Change::default();
        for [a, b] in &wound {
            for v in [*a, *b] {
                if let std::collections::btree_map::Entry::Vacant(slot) = copy.entry(v) {
                    let p = self.model.vertices.get(&v).copied().ok_or("an edge names a missing vertex")?;
                    let n = self.next_vertex;
                    self.next_vertex += 1;
                    self.model.vertices.insert(n, add(p, offset));
                    change.added_vertices.push(n);
                    slot.insert(n);
                }
            }
        }
        let mut rim = BTreeSet::new();
        for [a, b] in &wound {
            let (na, nb) = (copy[a], copy[b]);
            change.added_faces.push(self.push_face(vec![*b, *a, na, nb]));
            rim.insert(if na < nb { [na, nb] } else { [nb, na] });
        }
        self.selection.mode = Mode::Edge;
        self.selection.faces.clear();
        self.flush_edges(rim);
        Ok(change)
    }

    /// Extrude the selected faces `segments` times along `direction`,
    /// scaling each step's cap by `taper` about its centre: a limb with
    /// joint loops in one call.
    ///
    /// # Errors
    /// No faces, no segments, or a step is refused.
    pub fn extrude_steps(
        &mut self,
        direction: V3,
        segments: u32,
        taper: f64,
    ) -> Result<Change, String> {
        if segments == 0 || segments > 64 {
            return Err("segments is 1 to 64".into());
        }
        if !(taper.is_finite() && taper > 0.0) {
            return Err("taper is above zero".into());
        }
        let step = scale(direction, 1.0 / f64::from(segments));
        let mut total = Change::default();
        for _ in 0..segments {
            let c = self.extrude_selection(0.0, Some(step))?;
            self.scale_selection([taper; 3], Pivot::Median, None)?;
            total.added_vertices.extend(c.added_vertices);
            total.added_faces.extend(c.added_faces);
            total.removed_vertices.extend(c.removed_vertices);
            total.removed_faces.extend(c.removed_faces);
        }
        Ok(total)
    }

    /// Inset the selected faces; the selection stays on the inner faces.
    ///
    /// # Errors
    /// As [`Mesh::inset_faces`].
    pub fn inset_selection(&mut self, amount: f64) -> Result<Change, String> {
        let faces = self.selected_faces()?;
        let change = self.inset_faces(&faces, amount)?;
        self.flush_faces(faces.into_iter().collect());
        Ok(change)
    }

    /// Loop cut across the single selected edge; the new loop is selected.
    ///
    /// # Errors
    /// Not exactly one edge selected, or the cut is refused.
    pub fn loop_cut_selection(&mut self, position: f64) -> Result<Change, String> {
        if self.selection.edges.len() != 1 {
            return Err(format!(
                "loop cut needs one selected edge, not {}",
                self.selection.edges.len()
            ));
        }
        let edge = *self.selection.edges.iter().next().ok_or("no edge")?;
        let change = self.loop_cut(edge, position)?;
        self.selection.mode = Mode::Edge;
        let new: BTreeSet<u64> = change.added_vertices.iter().copied().collect();
        self.flush_vertices(new);
        self.selection.mode = Mode::Edge;
        Ok(change)
    }

    /// Bevel the selected edges.
    ///
    /// # Errors
    /// As [`Mesh::bevel_rounded`].
    pub fn bevel_selection(
        &mut self,
        width: f64,
        segments: usize,
        profile: f64,
    ) -> Result<Change, String> {
        let edges: Vec<[u64; 2]> = self.selection.edges.iter().copied().collect();
        let change = self.bevel_rounded(&edges, width, segments, profile)?;
        self.prune_selection();
        Ok(change)
    }

    /// The selected edges that lie on the mesh boundary, chained into loops,
    /// each ordered the way its one face walks it.
    pub(crate) fn boundary_loops_in_selection(&self) -> Vec<Vec<u64>> {
        let edge_faces = self.edge_faces();
        let mut next: BTreeMap<u64, u64> = BTreeMap::new();
        for (&id, c) in &self.model.faces {
            let _ = id;
            for (i, &a) in c.iter().enumerate() {
                let b = c[(i + 1) % c.len()];
                let k = key(a, b);
                if self.selection.edges.contains(&k)
                    && edge_faces.get(&k).is_some_and(|f| f.len() == 1)
                {
                    next.insert(a, b);
                }
            }
        }
        let mut loops = Vec::new();
        let mut used = BTreeSet::new();
        for &start in next.keys() {
            if used.contains(&start) {
                continue;
            }
            let mut lp = vec![start];
            used.insert(start);
            let mut at = start;
            while let Some(&n) = next.get(&at) {
                if n == start {
                    break;
                }
                if !used.insert(n) {
                    lp.clear();
                    break;
                }
                lp.push(n);
                at = n;
            }
            if lp.len() >= 3 && next.get(lp.last().unwrap_or(&0)) == Some(&start) {
                loops.push(lp);
            }
        }
        loops
    }

    /// Fill one selected boundary loop with a face.
    ///
    /// # Errors
    /// The selection is not exactly one closed boundary loop.
    pub fn fill_selection(&mut self) -> Result<Change, String> {
        let loops = self.boundary_loops_in_selection();
        let [lp] = loops.as_slice() else {
            return Err(format!(
                "fill needs one selected boundary loop, not {}",
                loops.len()
            ));
        };
        let corners: Vec<u64> = lp.iter().rev().copied().collect();
        let id = self.push_face(corners);
        self.selection.mode = Mode::Face;
        self.flush_faces(BTreeSet::from([id]));
        Ok(Change {
            added_faces: vec![id],
            ..Change::default()
        })
    }

    /// Join two selected boundary loops of equal length with quads.
    ///
    /// # Errors
    /// The selection is not two closed boundary loops with the same count.
    pub fn bridge_selection(&mut self) -> Result<Change, String> {
        let loops = self.boundary_loops_in_selection();
        let [a, b] = loops.as_slice() else {
            return Err(format!(
                "bridge needs two selected boundary loops, not {}",
                loops.len()
            ));
        };
        if a.len() != b.len() {
            return Err(format!(
                "bridge needs loops of the same count, not {} and {}",
                a.len(),
                b.len()
            ));
        }
        let n = a.len();
        let pa = self.position(a[0])?;
        let mut best = (0usize, f64::INFINITY);
        for (j, v) in b.iter().enumerate() {
            let d = length(sub(self.position(*v)?, pa));
            if d < best.1 - 1e-12 {
                best = (j, d);
            }
        }
        let pair = |i: usize| b[(best.0 + n * 2 - i % n) % n];
        let mut change = Change::default();
        for i in 0..n {
            let j = (i + 1) % n;
            change
                .added_faces
                .push(self.push_face(vec![a[j], a[i], pair(i), pair(j)]));
        }
        self.selection.mode = Mode::Face;
        self.flush_faces(change.added_faces.iter().copied().collect());
        Ok(change)
    }

    /// Delete the selected faces (and vertices left loose).
    ///
    /// # Errors
    /// No faces are selected.
    pub fn delete_selection(&mut self) -> Result<Change, String> {
        let faces = self.selected_faces()?;
        let change = self.delete_faces(&faces)?;
        self.flush_faces(BTreeSet::new());
        Ok(change)
    }

    /// Make the mesh symmetric across `axis = 0`: remove the faces on the
    /// side opposite `keep_positive`, then mirror the kept side across with welding.
    ///
    /// # Errors
    /// Bad axis or a refused mirror.
    pub fn symmetrize(
        &mut self,
        axis: usize,
        keep_positive: bool,
        weld_distance: f64,
    ) -> Result<Change, String> {
        if axis > 2 {
            return Err("the axis is x, y or z".into());
        }
        let sign = if keep_positive { 1.0 } else { -1.0 };
        let doomed: Vec<u64> = self
            .model
            .faces
            .keys()
            .copied()
            .filter(|f| self.face_centre(*f).is_some_and(|c| c[axis] * sign < -1e-9))
            .collect();
        let mut change = if doomed.is_empty() {
            Change::default()
        } else {
            self.delete_faces(&doomed)?
        };
        let mirrored = self.mirror(axis, weld_distance)?;
        change.added_vertices.extend(mirrored.added_vertices);
        change.added_faces.extend(mirrored.added_faces);
        change.removed_vertices.extend(mirrored.removed_vertices);
        change.removed_faces.extend(mirrored.removed_faces);
        self.prune_selection();
        Ok(change)
    }

    /// Faces in the same UV island as `face`.
    ///
    /// # Errors
    /// The face does not exist.
    pub fn uv_island_of(&self, face: u64) -> Result<BTreeSet<u64>, String> {
        self.face(face)?;
        let all: Vec<u64> = self.model.faces.keys().copied().collect();
        let islands = self.islands(&all)?;
        Ok(islands
            .into_iter()
            .find(|i| i.contains(&face))
            .unwrap_or_default()
            .into_iter()
            .collect())
    }

    /// Mean of the selected vertices, for a summary.
    #[must_use]
    pub fn selection_centre(&self) -> V3 {
        self.pivot_point(Pivot::Median)
    }
}

fn find(parent: &BTreeMap<u64, u64>, mut id: u64) -> u64 {
    while let Some(&up) = parent.get(&id) {
        if up == id {
            break;
        }
        id = up;
    }
    id
}

fn union(parent: &mut BTreeMap<u64, u64>, a: u64, b: u64) {
    let (ra, rb) = (find(parent, a), find(parent, b));
    if ra != rb {
        let (lo, hi) = if ra < rb { (ra, rb) } else { (rb, ra) };
        parent.insert(hi, lo);
    }
}

/// Pieces of a face set joined by shared edges.
fn components_of(faces: &[Vec<u64>]) -> usize {
    let mut by_edge: BTreeMap<[u64; 2], Vec<usize>> = BTreeMap::new();
    for (i, c) in faces.iter().enumerate() {
        for (k, &a) in c.iter().enumerate() {
            by_edge
                .entry(key(a, c[(k + 1) % c.len()]))
                .or_default()
                .push(i);
        }
    }
    let mut parent: BTreeMap<u64, u64> = (0..faces.len())
        .map(|i| (u64::try_from(i).unwrap_or(0), u64::try_from(i).unwrap_or(0)))
        .collect();
    for list in by_edge.values() {
        for w in list.windows(2) {
            union(
                &mut parent,
                u64::try_from(w[0]).unwrap_or(0),
                u64::try_from(w[1]).unwrap_or(0),
            );
        }
    }
    let roots: BTreeSet<u64> = parent.keys().map(|k| find(&parent, *k)).collect();
    roots.len()
}
