//! Blender batch 3, cleanup on the selection: merge at centre, dissolve
//! faces and edges, recalculate normals outside, triangulate, tris to
//! quads, and the non-manifold and shortest-path selections.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::select::Mode;
use crate::vec3::{centroid, cross, dot, length, newell, sub, unit, V3};
use crate::{Change, Mesh};

fn key(a: u64, b: u64) -> [u64; 2] {
    if a < b {
        [a, b]
    } else {
        [b, a]
    }
}

impl Mesh {
    /// Merge every selected vertex into one at their centre, as Blender's
    /// Merge At Center. The lowest id is kept.
    ///
    /// # Errors
    /// Fewer than two vertices are selected.
    pub fn merge_at_centre(&mut self) -> Result<Change, String> {
        let chosen: Vec<u64> = self.selection.vertices.iter().copied().collect();
        let [keep, ..] = chosen[..] else {
            return Err("merge needs at least two selected vertices".into());
        };
        if chosen.len() < 2 {
            return Err("merge needs at least two selected vertices".into());
        }
        let points: Vec<V3> = chosen
            .iter()
            .filter_map(|v| self.model.vertices.get(v).copied())
            .collect();
        self.model.vertices.insert(keep, centroid(&points));
        let root: BTreeMap<u64, u64> = chosen.iter().map(|v| (*v, keep)).collect();
        let change = self.merge_into(&root);
        self.selection.mode = Mode::Vertex;
        let only = BTreeSet::from([keep]);
        self.apply_selection(
            crate::select::SetOp::Set,
            only,
            BTreeSet::new(),
            BTreeSet::new(),
        );
        Ok(change)
    }

    /// Dissolve each connected group of selected faces into one face, as
    /// Blender's Dissolve Faces. A group whose outline is not one loop is
    /// left alone and named in the error.
    ///
    /// # Errors
    /// No faces are selected, or a group has holes.
    pub fn dissolve_faces(&mut self) -> Result<Change, String> {
        let faces: BTreeSet<u64> = self.selection.faces.clone();
        if faces.is_empty() {
            return Err("no faces are selected".into());
        }
        self.dissolve_groups(&self.face_groups(&faces, None))
    }

    /// Dissolve the selected edges: the faces on each side of a selected
    /// edge become one, as Blender's Dissolve Edges.
    ///
    /// # Errors
    /// No inner edges are selected, or a merged region has holes.
    pub fn dissolve_edges(&mut self) -> Result<Change, String> {
        let edges = self.selection.edges.clone();
        let touching: BTreeSet<u64> = self
            .model
            .faces
            .iter()
            .filter(|(_, c)| (0..c.len()).any(|i| edges.contains(&key(c[i], c[(i + 1) % c.len()]))))
            .map(|(id, _)| *id)
            .collect();
        if touching.is_empty() {
            return Err("no selected edge has faces".into());
        }
        let groups: Vec<Vec<u64>> = self
            .face_groups(&touching, Some(&edges))
            .into_iter()
            .filter(|g| g.len() > 1)
            .collect();
        if groups.is_empty() {
            return Err("no selected edge joins two faces".into());
        }
        self.dissolve_groups(&groups)
    }

    /// Faces in `faces` joined across shared edges (only `through` edges when given).
    fn face_groups(
        &self,
        faces: &BTreeSet<u64>,
        through: Option<&BTreeSet<[u64; 2]>>,
    ) -> Vec<Vec<u64>> {
        let mut by_edge: BTreeMap<[u64; 2], Vec<u64>> = BTreeMap::new();
        for f in faces {
            let Some(c) = self.model.faces.get(f) else {
                continue;
            };
            for i in 0..c.len() {
                let e = key(c[i], c[(i + 1) % c.len()]);
                if through.is_none_or(|t| t.contains(&e)) {
                    by_edge.entry(e).or_default().push(*f);
                }
            }
        }
        let mut seen = BTreeSet::new();
        let mut groups = Vec::new();
        for &start in faces {
            if !seen.insert(start) {
                continue;
            }
            let mut group = vec![start];
            let mut queue = VecDeque::from([start]);
            while let Some(f) = queue.pop_front() {
                let Some(c) = self.model.faces.get(&f) else {
                    continue;
                };
                for i in 0..c.len() {
                    for g in by_edge
                        .get(&key(c[i], c[(i + 1) % c.len()]))
                        .into_iter()
                        .flatten()
                    {
                        if seen.insert(*g) {
                            group.push(*g);
                            queue.push_back(*g);
                        }
                    }
                }
            }
            group.sort_unstable();
            groups.push(group);
        }
        groups
    }

    fn dissolve_groups(&mut self, groups: &[Vec<u64>]) -> Result<Change, String> {
        let mut outlines = Vec::new();
        for group in groups.iter().filter(|g| g.len() > 1) {
            let set: BTreeSet<u64> = group.iter().copied().collect();
            let mut directed: BTreeSet<(u64, u64)> = BTreeSet::new();
            for f in &set {
                let c = self.face(*f)?;
                for i in 0..c.len() {
                    directed.insert((c[i], c[(i + 1) % c.len()]));
                }
            }
            let outer: BTreeMap<u64, u64> = directed
                .iter()
                .filter(|(a, b)| !directed.contains(&(*b, *a)))
                .map(|(a, b)| (*a, *b))
                .collect();
            let Some((&start, _)) = outer.iter().next() else {
                continue;
            };
            let mut lp = vec![start];
            let mut at = start;
            while let Some(&n) = outer.get(&at) {
                if n == start || lp.len() > outer.len() {
                    break;
                }
                lp.push(n);
                at = n;
            }
            if lp.len() != outer.len() || lp.len() < 3 {
                return Err(format!(
                    "faces {group:?} do not have one outline; nothing changed"
                ));
            }
            outlines.push((group.clone(), lp));
        }
        let mut change = Change::default();
        let mut kept = BTreeSet::new();
        for (group, lp) in outlines {
            let id = group[0];
            let removed: Vec<u64> = group[1..].to_vec();
            let mut candidates = BTreeSet::new();
            for f in &group {
                candidates.extend(self.face(*f)?.iter().copied());
            }
            for f in &removed {
                self.model.faces.remove(f);
                self.model.uvs.remove(f);
            }
            self.model.uvs.remove(&id);
            self.model.faces.insert(id, lp);
            change.removed_faces.extend(removed);
            change.removed_vertices.extend(self.drop_loose(candidates));
            kept.insert(id);
        }
        self.selection.mode = Mode::Face;
        self.apply_selection(
            crate::select::SetOp::Set,
            BTreeSet::new(),
            BTreeSet::new(),
            kept,
        );
        Ok(change)
    }

    /// Make the winding of the selected faces (all faces when none are)
    /// agree across shared edges and point out of each closed piece, as
    /// Blender's Recalculate Outside. Returns the faces flipped.
    pub fn recalculate_normals(&mut self) -> Vec<u64> {
        let scope: BTreeSet<u64> = if self.selection.faces.is_empty() {
            self.model.faces.keys().copied().collect()
        } else {
            self.selection.faces.clone()
        };
        let mut flipped = BTreeSet::new();
        for group in self.face_groups(&scope, None) {
            let mut by_edge: BTreeMap<[u64; 2], Vec<u64>> = BTreeMap::new();
            for f in &group {
                let c = &self.model.faces[f];
                for i in 0..c.len() {
                    by_edge
                        .entry(key(c[i], c[(i + 1) % c.len()]))
                        .or_default()
                        .push(*f);
                }
            }
            let mut done = BTreeSet::from([group[0]]);
            let mut queue = VecDeque::from([group[0]]);
            while let Some(f) = queue.pop_front() {
                let c = self.model.faces[&f].clone();
                for i in 0..c.len() {
                    let (a, b) = (c[i], c[(i + 1) % c.len()]);
                    for g in by_edge.get(&key(a, b)).cloned().unwrap_or_default() {
                        if g == f || !done.insert(g) {
                            continue;
                        }
                        let d = &self.model.faces[&g];
                        let same = (0..d.len()).any(|k| d[k] == a && d[(k + 1) % d.len()] == b);
                        if same {
                            self.flip_one(g);
                            flipped.insert(g);
                        }
                        queue.push_back(g);
                    }
                }
            }
            // Signed volume about the group's centre: negative means inside out.
            let points: Vec<V3> = group
                .iter()
                .flat_map(|f| {
                    self.model.faces[f]
                        .iter()
                        .filter_map(|v| self.model.vertices.get(v).copied())
                })
                .collect();
            let mid = centroid(&points);
            let volume: f64 = group
                .iter()
                .map(|f| {
                    let pts: Vec<V3> = self.model.faces[f]
                        .iter()
                        .filter_map(|v| self.model.vertices.get(v).copied())
                        .collect();
                    dot(newell(&pts), sub(centroid(&pts), mid))
                })
                .sum();
            if volume < 0.0 {
                for f in &group {
                    self.flip_one(*f);
                    if !flipped.remove(f) {
                        flipped.insert(*f);
                    }
                }
            }
        }
        flipped.into_iter().collect()
    }

    fn flip_one(&mut self, face: u64) {
        if let Some(c) = self.model.faces.get_mut(&face) {
            c.reverse();
        }
    }

    /// Split the selected faces into triangles, as Blender's Triangulate
    /// with the shortest-diagonal quad method and a fan for n-gons.
    ///
    /// # Errors
    /// No faces are selected.
    pub fn triangulate_selection(&mut self) -> Result<Change, String> {
        let faces: Vec<u64> = self.selection.faces.iter().copied().collect();
        if faces.is_empty() {
            return Err("no faces are selected".into());
        }
        let mut change = Change::default();
        let mut all = BTreeSet::new();
        for f in faces {
            let c = self.face(f)?.clone();
            all.insert(f);
            if c.len() <= 3 {
                continue;
            }
            let uvs = self.model.uvs.get(&f).cloned();
            let start = if c.len() == 4 {
                let d0 = length(sub(self.position(c[0])?, self.position(c[2])?));
                let d1 = length(sub(self.position(c[1])?, self.position(c[3])?));
                usize::from(d1 < d0 - 1e-12)
            } else {
                0
            };
            let n = c.len();
            let at = |k: usize| c[(start + k) % n];
            self.model.faces.insert(f, vec![at(0), at(1), at(2)]);
            for k in 2..n - 1 {
                let id = self.push_face(vec![at(0), at(k), at(k + 1)]);
                if let Some(uvs) = &uvs {
                    self.model.uvs.insert(id, uvs.clone());
                }
                change.added_faces.push(id);
                all.insert(id);
            }
        }
        self.apply_selection(
            crate::select::SetOp::Set,
            BTreeSet::new(),
            BTreeSet::new(),
            all,
        );
        Ok(change)
    }

    /// Join pairs of selected triangles into quads where their normals are
    /// within `max_degrees`, as Blender's Tris to Quads (default 40). Pairs
    /// are taken flattest first, ties by lower face ids.
    ///
    /// # Errors
    /// No faces are selected.
    pub fn tris_to_quads(&mut self, max_degrees: f64) -> Result<Change, String> {
        let tris: BTreeSet<u64> = self
            .selection
            .faces
            .iter()
            .copied()
            .filter(|f| self.model.faces.get(f).is_some_and(|c| c.len() == 3))
            .collect();
        if self.selection.faces.is_empty() {
            return Err("no faces are selected".into());
        }
        let mut by_edge: BTreeMap<[u64; 2], Vec<u64>> = BTreeMap::new();
        for f in &tris {
            let c = &self.model.faces[f];
            for i in 0..3 {
                by_edge
                    .entry(key(c[i], c[(i + 1) % 3]))
                    .or_default()
                    .push(*f);
            }
        }
        let normal = |f: u64| -> V3 {
            let pts: Vec<V3> = self.model.faces[&f]
                .iter()
                .filter_map(|v| self.model.vertices.get(v).copied())
                .collect();
            unit(newell(&pts)).unwrap_or([0.0; 3])
        };
        let mut pairs: Vec<(f64, u64, u64, [u64; 2])> = by_edge
            .iter()
            .filter(|(_, fs)| fs.len() == 2)
            .map(|(e, fs)| {
                let angle = dot(normal(fs[0]), normal(fs[1]))
                    .clamp(-1.0, 1.0)
                    .acos()
                    .to_degrees();
                (angle, fs[0].min(fs[1]), fs[0].max(fs[1]), *e)
            })
            .filter(|p| p.0 <= max_degrees + 1e-9)
            .collect();
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut used = BTreeSet::new();
        let mut change = Change::default();
        for (_, f, g, e) in pairs {
            if used.contains(&f) || used.contains(&g) {
                continue;
            }
            let c = self.model.faces[&f].clone();
            let d = self.model.faces[&g].clone();
            let i = (0..3)
                .find(|&i| key(c[i], c[(i + 1) % 3]) == e)
                .unwrap_or(0);
            let far = d.iter().copied().find(|v| !e.contains(v)).unwrap_or(d[0]);
            let quad = vec![c[i], far, c[(i + 1) % 3], c[(i + 2) % 3]];
            // Skip a bow-tie: both halves must face the same way as the quad.
            let pts: Vec<V3> = quad
                .iter()
                .filter_map(|v| self.model.vertices.get(v).copied())
                .collect();
            if pts.len() != 4
                || dot(
                    cross(sub(pts[1], pts[0]), sub(pts[3], pts[0])),
                    cross(sub(pts[3], pts[2]), sub(pts[1], pts[2])),
                ) <= 0.0
            {
                continue;
            }
            self.model.faces.insert(f, quad);
            self.model.faces.remove(&g);
            self.model.uvs.remove(&g);
            used.insert(f);
            used.insert(g);
            change.removed_faces.push(g);
        }
        self.prune_selection();
        Ok(change)
    }

    /// Open-border edges: those used by exactly one face (a hole's rim).
    #[must_use]
    pub fn boundary_edges(&self) -> BTreeSet<[u64; 2]> {
        let mut uses: BTreeMap<[u64; 2], usize> = BTreeMap::new();
        for c in self.model.faces.values() {
            for i in 0..c.len() {
                *uses.entry(key(c[i], c[(i + 1) % c.len()])).or_insert(0) += 1;
            }
        }
        uses.into_iter()
            .filter(|(_, n)| *n == 1)
            .map(|(e, _)| e)
            .collect()
    }

    /// Edges used by one face or by more than two, and their vertices, as
    /// Blender's Select Non-Manifold.
    #[must_use]
    pub fn non_manifold_edges(&self) -> BTreeSet<[u64; 2]> {
        let mut uses: BTreeMap<[u64; 2], usize> = BTreeMap::new();
        for c in self.model.faces.values() {
            for i in 0..c.len() {
                *uses.entry(key(c[i], c[(i + 1) % c.len()])).or_insert(0) += 1;
            }
        }
        uses.into_iter()
            .filter(|(_, n)| *n != 2)
            .map(|(e, _)| e)
            .collect()
    }

    /// The vertices along the shortest edge path from `from` to `to`, by
    /// length, ties to the lower id, as Blender's Select Shortest Path.
    ///
    /// # Errors
    /// Either vertex is missing, or no path joins them.
    pub fn shortest_path(&self, from: u64, to: u64) -> Result<Vec<u64>, String> {
        self.shortest_path_where(from, to, |_| true)
    }

    /// [`Mesh::shortest_path`] through vertices `allowed` accepts only (the
    /// ends always count).
    ///
    /// # Errors
    /// Either vertex is missing, or no allowed path joins them.
    pub fn shortest_path_where(
        &self,
        from: u64,
        to: u64,
        allowed: impl Fn(u64) -> bool,
    ) -> Result<Vec<u64>, String> {
        self.position(from)?;
        self.position(to)?;
        let mut around: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        for e in self.all_edges() {
            if !(allowed(e[0]) || e[0] == from || e[0] == to)
                || !(allowed(e[1]) || e[1] == from || e[1] == to)
            {
                continue;
            }
            around.entry(e[0]).or_default().insert(e[1]);
            around.entry(e[1]).or_default().insert(e[0]);
        }
        let mut best: BTreeMap<u64, (f64, u64)> = BTreeMap::from([(from, (0.0, from))]);
        let mut done = BTreeSet::new();
        loop {
            let next = best
                .iter()
                .filter(|(v, _)| !done.contains(*v))
                .min_by(|a, b| a.1 .0.total_cmp(&b.1 .0).then(a.0.cmp(b.0)))
                .map(|(v, (d, _))| (*v, *d));
            let Some((v, d)) = next else {
                return Err(format!("no path joins {from} and {to}"));
            };
            if v == to {
                break;
            }
            done.insert(v);
            for n in around.get(&v).into_iter().flatten() {
                let step = d + length(sub(self.position(*n)?, self.position(v)?));
                let better = best.get(n).is_none_or(|(old, via)| {
                    step < old - 1e-12 || ((step - old).abs() <= 1e-12 && v < *via)
                });
                if !done.contains(n) && better {
                    best.insert(*n, (step, v));
                }
            }
        }
        let mut path = vec![to];
        let mut at = to;
        while at != from {
            at = best.get(&at).map_or(from, |(_, via)| *via);
            path.push(at);
        }
        path.reverse();
        Ok(path)
    }
}
