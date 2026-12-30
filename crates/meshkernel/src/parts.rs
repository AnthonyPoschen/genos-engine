//! An agent-named part hierarchy over the mesh vertices.
//!
//! Parts nest, carry a relation (unique, a mirror of another part, or an
//! instance of a shared piece), and survive topology edits that clone or
//! weld their vertices. A later edit can target a part by name and, unless
//! the link is broken, the same operation is applied to its mirrors and
//! instances.

use std::collections::{BTreeMap, BTreeSet};

pub use genos_assets::recipe::MaterialRef;

use crate::vec3::{length, newell, sub};
use crate::{Change, Mesh};

fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// How a part relates to another.
#[derive(Clone, Debug, PartialEq)]
pub enum Relation {
    Unique,
    /// The counterpart of `of` across the named axis (0, 1 or 2) through `w`.
    Mirrored {
        of: String,
        axis: usize,
        w: f64,
    },
    /// A copy of the shared part `of`.
    Instance {
        of: String,
    },
}

impl Relation {
    fn of(&self) -> Option<&str> {
        match self {
            Self::Unique => None,
            Self::Mirrored { of, .. } | Self::Instance { of } => Some(of.as_str()),
        }
    }
}

/// A named region of the mesh, possibly nested under a parent.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub parent: Option<String>,
    pub vertices: BTreeSet<u64>,
    pub relation: Relation,
    /// Base colour (linear RGB, 0 to 1) the part draws in. `None` takes the
    /// parent's; a part with no coloured ancestor draws in the viewer's grey.
    pub color: Option<[f64; 3]>,
    /// The material the part's faces take (a name or a recipe reference).
    /// `None` takes the parent's.
    pub material: Option<MaterialRef>,
}

impl Mesh {
    /// Create a part over `vertices` (and the corners of `faces`), nested
    /// under `parent`.
    ///
    /// # Errors
    /// The name is empty or already used, the parent is unknown, or a vertex
    /// or face does not exist.
    pub fn add_part(
        &mut self,
        name: &str,
        parent: Option<&str>,
        vertices: &[u64],
        faces: &[u64],
    ) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("a part needs a name".into());
        }
        if self.parts.contains_key(name) {
            return Err(format!("{name} is already a part"));
        }
        if let Some(parent) = parent {
            if !self.parts.contains_key(parent) {
                return Err(format!("parent {parent} is not a part"));
            }
        }
        let mut ids = BTreeSet::new();
        for &id in vertices {
            if !self.model.vertices.contains_key(&id) {
                return Err(format!("vertex {id} does not exist"));
            }
            ids.insert(id);
        }
        for &face in faces {
            let corners = self.face(face)?.clone();
            for id in corners {
                ids.insert(id);
            }
        }
        self.parts.insert(
            name.to_owned(),
            Part {
                name: name.to_owned(),
                parent: parent.map(str::to_owned),
                vertices: ids,
                relation: Relation::Unique,
                color: None,
                material: None,
            },
        );
        Ok(())
    }

    /// Rename a part. References (parents, mirrors, instances) follow.
    ///
    /// # Errors
    /// The part is unknown, the new name is empty, or it is already used.
    pub fn rename_part(&mut self, name: &str, to: &str) -> Result<(), String> {
        let to = to.trim();
        if to.is_empty() {
            return Err("a part needs a name".into());
        }
        if to != name && self.parts.contains_key(to) {
            return Err(format!("{to} is already a part"));
        }
        let mut part = self
            .parts
            .remove(name)
            .ok_or_else(|| format!("{name} is not a part"))?;
        to.clone_into(&mut part.name);
        self.parts.insert(to.to_owned(), part);
        if let Some(texture) = self.part_textures.remove(name) {
            self.part_textures.insert(to.to_owned(), texture);
        }
        for part in self.parts.values_mut() {
            if part.parent.as_deref() == Some(name) {
                part.parent = Some(to.to_owned());
            }
            match &mut part.relation {
                Relation::Mirrored { of, .. } | Relation::Instance { of } if of == name => {
                    to.clone_into(of);
                }
                Relation::Unique | Relation::Mirrored { .. } | Relation::Instance { .. } => {}
            }
        }
        for seam in self.part_seams.values_mut() {
            for side in &mut seam.sides {
                if side == name {
                    to.clone_into(side);
                }
            }
        }
        Ok(())
    }

    /// Nest `name` under `parent`. A `None` parent makes it a root.
    ///
    /// # Errors
    /// Either name is unknown, or the parent would cycle.
    pub fn set_part_parent(&mut self, name: &str, parent: Option<&str>) -> Result<(), String> {
        if !self.parts.contains_key(name) {
            return Err(format!("{name} is not a part"));
        }
        if let Some(parent) = parent {
            if !self.parts.contains_key(parent) {
                return Err(format!("{parent} is not a part"));
            }
            if parent == name || self.part_is_ancestor(name, parent) {
                return Err(format!("parent {parent} would cycle under {name}"));
            }
        }
        if let Some(part) = self.parts.get_mut(name) {
            part.parent = parent.map(str::to_owned);
        }
        Ok(())
    }

    /// Set how `name` relates to another part.
    ///
    /// # Errors
    /// Either name is unknown, a mirrored part has a bad axis, or a part
    /// would relate to itself.
    pub fn set_part_relation(&mut self, name: &str, relation: Relation) -> Result<(), String> {
        if !self.parts.contains_key(name) {
            return Err(format!("{name} is not a part"));
        }
        if let Some(other) = relation.of() {
            if other == name {
                return Err("a part cannot relate to itself".into());
            }
            if !self.parts.contains_key(other) {
                return Err(format!("{other} is not a part"));
            }
        }
        if let Relation::Mirrored { axis, .. } = relation {
            if axis > 2 {
                return Err("axis is 0, 1 or 2".into());
            }
        }
        if let Some(part) = self.parts.get_mut(name) {
            part.relation = relation;
        }
        Ok(())
    }

    /// Set the colour part `name` draws in, or clear it with `None` so it
    /// takes its parent's.
    ///
    /// # Errors
    /// The part is unknown, or a channel is outside 0 to 1.
    pub fn set_part_color(&mut self, name: &str, color: Option<[f64; 3]>) -> Result<(), String> {
        if let Some(c) = color {
            if c.iter().any(|v| !(0.0..=1.0).contains(v)) {
                return Err(format!("color channels are 0 to 1, got {c:?}"));
            }
        }
        let part = self.parts.get_mut(name).ok_or_else(|| format!("{name} is not a part"))?;
        part.color = color;
        Ok(())
    }

    /// Set the material part `name`'s faces take, or clear it with `None` so
    /// they take the parent's.
    ///
    /// # Errors
    /// The part is unknown.
    pub fn set_part_material(&mut self, name: &str, material: Option<MaterialRef>) -> Result<(), String> {
        let part = self.parts.get_mut(name).ok_or_else(|| format!("{name} is not a part"))?;
        part.material = material;
        Ok(())
    }

    /// The material each face takes: that of the deepest part holding all its
    /// corners, or of that part's nearest ancestor with a material. A face of
    /// no such part is left out.
    #[must_use]
    pub fn face_materials(&self) -> BTreeMap<u64, MaterialRef> {
        let parent = |name: &str| self.parts.get(name).and_then(|p| p.parent.clone());
        let depth = |name: &str| {
            let mut d = 0usize;
            let mut at = parent(name);
            while let Some(n) = at {
                d += 1;
                if d > self.parts.len() {
                    break;
                }
                at = parent(&n);
            }
            d
        };
        let inherited = |name: &str| {
            let mut part = self.parts.get(name);
            for _ in 0..=self.parts.len() {
                let p = part?;
                if p.material.is_some() {
                    return p.material.clone();
                }
                part = p.parent.as_deref().and_then(|n| self.parts.get(n));
            }
            None
        };
        let mut ranked: Vec<(&Part, usize, Option<MaterialRef>)> = self.parts.values().map(|p| (p, depth(&p.name), inherited(&p.name))).collect();
        ranked.sort_by_key(|r| std::cmp::Reverse(r.1));
        let mut out = BTreeMap::new();
        for (&face, corners) in &self.model.faces {
            let owner = ranked.iter().find(|(p, _, _)| corners.iter().all(|v| p.vertices.contains(v)));
            if let Some((_, _, Some(m))) = owner {
                out.insert(face, m.clone());
            }
        }
        out
    }

    /// The part texture each face draws (`part_textures`): that of the
    /// deepest part holding all its corners, or of that part's nearest
    /// ancestor with one. A face of no such part is left out.
    #[must_use]
    pub fn face_part_textures(&self) -> BTreeMap<u64, String> {
        let mut out = BTreeMap::new();
        if self.part_textures.is_empty() {
            return out;
        }
        let parent = |name: &str| self.parts.get(name).and_then(|p| p.parent.clone());
        let depth = |name: &str| {
            let mut d = 0usize;
            let mut at = parent(name);
            while let Some(n) = at {
                d += 1;
                if d > self.parts.len() {
                    break;
                }
                at = parent(&n);
            }
            d
        };
        let inherited = |name: &str| {
            let mut at = Some(name.to_owned());
            for _ in 0..=self.parts.len() {
                let n = at?;
                if let Some(t) = self.part_textures.get(&n) {
                    return Some(t.clone());
                }
                at = parent(&n);
            }
            None
        };
        // Deepest part first: a face takes the deepest part holding all its corners.
        let mut ranked: Vec<(&Part, usize, Option<String>)> = self.parts.values().map(|p| (p, depth(&p.name), inherited(&p.name))).collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.name.cmp(&b.0.name)));
        for (id, corners) in &self.model.faces {
            if let Some((_, _, Some(t))) = ranked.iter().find(|(p, _, _)| corners.iter().all(|v| p.vertices.contains(v))) {
                out.insert(*id, t.clone());
            }
        }
        out
    }

    /// The colour each face draws in: that of the deepest part holding all
    /// its corners, or of that part's nearest coloured ancestor. A face of no
    /// coloured part is left out.
    #[must_use]
    pub fn face_colors(&self) -> BTreeMap<u64, [f64; 3]> {
        let parent = |name: &str| self.parts.get(name).and_then(|p| p.parent.clone());
        let depth = |name: &str| {
            let mut d = 0usize;
            let mut at = parent(name);
            while let Some(n) = at {
                d += 1;
                if d > self.parts.len() {
                    break;
                }
                at = parent(&n);
            }
            d
        };
        let colour = |name: &str| {
            let mut part = self.parts.get(name);
            for _ in 0..=self.parts.len() {
                let p = part?;
                if p.color.is_some() {
                    return p.color;
                }
                part = p.parent.as_deref().and_then(|n| self.parts.get(n));
            }
            None
        };
        let mut ranked: Vec<(&Part, usize, Option<[f64; 3]>)> =
            self.parts.values().map(|p| (p, depth(&p.name), colour(&p.name))).collect();
        ranked.sort_by_key(|r| std::cmp::Reverse(r.1));
        let mut out = BTreeMap::new();
        for (&face, corners) in &self.model.faces {
            let owner = ranked.iter().find(|(p, _, _)| corners.iter().all(|v| p.vertices.contains(v)));
            if let Some((_, _, Some(c))) = owner {
                out.insert(face, *c);
            }
        }
        out
    }

    /// Drop the part. Children become roots. Vertices stay on the mesh.
    ///
    /// # Errors
    /// The part is unknown.
    pub fn remove_part(&mut self, name: &str) -> Result<(), String> {
        self.parts
            .remove(name)
            .ok_or_else(|| format!("{name} is not a part"))?;
        self.part_textures.remove(name);
        for part in self.parts.values_mut() {
            if part.parent.as_deref() == Some(name) {
                part.parent = None;
            }
            if part.relation.of() == Some(name) {
                part.relation = Relation::Unique;
            }
        }
        Ok(())
    }

    /// Vertex ids of `name` and, when `descendants` is set, every child too.
    ///
    /// # Errors
    /// The part is unknown.
    pub fn part_vertices(&self, name: &str, descendants: bool) -> Result<BTreeSet<u64>, String> {
        if !self.parts.contains_key(name) {
            return Err(format!("{name} is not a part"));
        }
        let mut ids = BTreeSet::new();
        self.collect_vertices(name, descendants, &mut ids);
        Ok(ids)
    }

    /// Names of vertices that a part still lists but the mesh no longer has.
    #[must_use]
    pub fn part_breaks(&self, name: &str) -> Vec<u64> {
        self.parts.get(name).map_or(Vec::new(), |part| {
            let mut gone: Vec<u64> = part
                .vertices
                .iter()
                .copied()
                .filter(|id| !self.model.vertices.contains_key(id))
                .collect();
            gone.sort_unstable();
            gone
        })
    }

    /// Offset the part's vertices along their normals by `amount` times the
    /// part's mean radius (distance to its centroid). Linked mirrors and
    /// instances get the same operation unless their relation is unique.
    /// This is an inflate, not a shell: it does not add a back side or a rim
    /// (`select_solidify` does that). The document command is `inflate_part`.
    ///
    /// # Errors
    /// The part is unknown.
    pub fn inflate_part(&mut self, name: &str, amount: f64) -> Result<Change, String> {
        if !self.parts.contains_key(name) {
            return Err(format!("{name} is not a part"));
        }
        let changed = Change::default();
        let mut moved = BTreeSet::new();
        for target in self.linked_parts(name) {
            let Some(part) = self.parts.get(&target) else {
                continue;
            };
            let verts: Vec<u64> = part.vertices.iter().copied().collect();
            let points: Vec<[f64; 3]> = verts
                .iter()
                .filter_map(|id| self.model.vertices.get(id).copied())
                .collect();
            if points.is_empty() {
                continue;
            }
            let centroid = [
                points.iter().map(|p| p[0]).sum::<f64>() / count(points.len()),
                points.iter().map(|p| p[1]).sum::<f64>() / count(points.len()),
                points.iter().map(|p| p[2]).sum::<f64>() / count(points.len()),
            ];
            let radius = points
                .iter()
                .map(|p| length(sub(*p, centroid)))
                .sum::<f64>()
                / count(points.len());
            let delta = amount * radius;
            let normals = self.vertex_normals(&verts);
            for &id in &verts {
                if !moved.insert(id) {
                    continue;
                }
                let Some(p) = self.model.vertices.get_mut(&id) else {
                    continue;
                };
                let n = normals.get(&id).copied().unwrap_or([0.0, 0.0, 0.0]);
                *p = [
                    p[0] + n[0] * delta,
                    p[1] + n[1] * delta,
                    p[2] + n[2] * delta,
                ];
            }
        }
        Ok(changed)
    }

    /// Compact facts about a part: bounds, centroid, counts, driving bones,
    /// neighbouring parts and the seams between them, UV islands, and any
    /// vertices the last topology edit dropped.
    ///
    /// # Errors
    /// The part is unknown.
    pub fn part_summary(&self, name: &str, descendants: bool) -> Result<PartSummary, String> {
        let part = self
            .parts
            .get(name)
            .ok_or_else(|| format!("{name} is not a part"))?;
        let vertices = self.part_vertices(name, descendants)?;
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        let mut sum = [0.0; 3];
        let mut live = 0usize;
        for id in &vertices {
            let Some(&p) = self.model.vertices.get(id) else {
                continue;
            };
            live += 1;
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
                sum[k] += p[k];
            }
        }
        let centroid = if live == 0 {
            [0.0; 3]
        } else {
            [
                sum[0] / count(live),
                sum[1] / count(live),
                sum[2] / count(live),
            ]
        };
        let bounds = if live == 0 { None } else { Some((min, max)) };
        let faces: Vec<u64> = self
            .model
            .faces
            .iter()
            .filter(|(_, c)| c.iter().all(|v| vertices.contains(v)))
            .map(|(id, _)| *id)
            .collect();
        let mut bones: BTreeMap<String, f64> = BTreeMap::new();
        let mut weight_total = 0.0;
        for id in &vertices {
            for influence in self.model.weights.get(id).into_iter().flatten() {
                *bones.entry(influence.bone.clone()).or_insert(0.0) += influence.weight;
                weight_total += influence.weight;
            }
        }
        if weight_total > 1e-18 {
            for share in bones.values_mut() {
                *share /= weight_total;
            }
        }
        let mut neighbours: BTreeMap<String, usize> = BTreeMap::new();
        for corners in self.model.faces.values() {
            for i in 0..corners.len() {
                let a = corners[i];
                let b = corners[(i + 1) % corners.len()];
                let in_a = vertices.contains(&a);
                let in_b = vertices.contains(&b);
                if in_a == in_b {
                    continue;
                }
                let other = if in_a { b } else { a };
                for (other_name, other_part) in &self.parts {
                    if other_name == name {
                        continue;
                    }
                    if other_part.vertices.contains(&other) {
                        *neighbours.entry(other_name.clone()).or_insert(0) += 1;
                    }
                }
            }
        }
        let islands = uv_islands(self, &faces);
        Ok(PartSummary {
            name: name.to_owned(),
            parent: part.parent.clone(),
            relation: part.relation.clone(),
            color: part.color,
            material: part.material.clone(),
            vertices: live,
            faces: faces.len(),
            missing: self.part_breaks(name),
            bounds,
            centroid,
            bones,
            neighbours,
            uv_islands: islands,
        })
    }

    fn part_is_ancestor(&self, ancestor: &str, name: &str) -> bool {
        let mut current = name.to_owned();
        let mut guard = 0usize;
        while let Some(part) = self.parts.get(&current) {
            match part.parent.as_deref() {
                Some(parent) if parent == ancestor => return true,
                Some(parent) => {
                    current = parent.to_owned();
                    guard += 1;
                    if guard > self.parts.len() {
                        return true;
                    }
                }
                None => return false,
            }
        }
        false
    }

    fn collect_vertices(&self, name: &str, descendants: bool, into: &mut BTreeSet<u64>) {
        if let Some(part) = self.parts.get(name) {
            into.extend(&part.vertices);
        }
        if !descendants {
            return;
        }
        let children: Vec<String> = self
            .parts
            .values()
            .filter(|p| p.parent.as_deref() == Some(name))
            .map(|p| p.name.clone())
            .collect();
        for child in children {
            self.collect_vertices(&child, true, into);
        }
    }

    fn linked_parts(&self, name: &str) -> Vec<String> {
        let root = self
            .parts
            .get(name)
            .and_then(|p| p.relation.of())
            .filter(|of| self.parts.contains_key(*of))
            .unwrap_or(name);
        let mut names = vec![root.to_owned()];
        for part in self.parts.values() {
            if part.relation.of() == Some(root) && part.name != root {
                names.push(part.name.clone());
            }
        }
        if !names.iter().any(|n| n == name) {
            names.push(name.to_owned());
        }
        names.sort();
        names.dedup();
        names
    }

    fn vertex_normals(&self, vertices: &[u64]) -> BTreeMap<u64, [f64; 3]> {
        let want: BTreeSet<u64> = vertices.iter().copied().collect();
        let mut sums: BTreeMap<u64, [f64; 3]> = BTreeMap::new();
        for corners in self.model.faces.values() {
            let pts: Vec<[f64; 3]> = corners
                .iter()
                .filter_map(|id| self.model.vertices.get(id).copied())
                .collect();
            if pts.len() < 3 {
                continue;
            }
            let n = face_normal(&pts);
            for id in corners {
                if want.contains(id) {
                    let e = sums.entry(*id).or_insert([0.0; 3]);
                    e[0] += n[0];
                    e[1] += n[1];
                    e[2] += n[2];
                }
            }
        }
        for n in sums.values_mut() {
            let len = length(*n);
            if len > 1e-12 {
                *n = [n[0] / len, n[1] / len, n[2] / len];
            }
        }
        sums
    }

    /// Add `vertices` to the part `name`. Returns how many were new to it.
    ///
    /// # Errors
    /// The part is unknown or a vertex does not exist.
    pub fn part_add_vertices(&mut self, name: &str, vertices: &[u64]) -> Result<usize, String> {
        if let Some(missing) = vertices.iter().find(|v| !self.model.vertices.contains_key(v)) {
            return Err(format!("vertex {missing} does not exist"));
        }
        let part = self.parts.get_mut(name).ok_or_else(|| format!("{name} is not a part"))?;
        let before = part.vertices.len();
        part.vertices.extend(vertices.iter().copied());
        Ok(part.vertices.len() - before)
    }

    pub(crate) fn inherit_vertex(&mut self, source: u64, new: u64) {
        for object in self.model.objects.values_mut() {
            if object.vertices.contains(&source) && !object.vertices.contains(&new) {
                object.vertices.push(new);
            }
        }
        for part in self.parts.values_mut() {
            if part.vertices.contains(&source) {
                part.vertices.insert(new);
            }
        }
    }

    /// Whether `part` is `ancestor` or nested under it.
    #[must_use]
    pub fn part_is_within(&self, part: &str, ancestor: &str) -> bool {
        let mut at = Some(part.to_owned());
        for _ in 0..=self.parts.len() {
            let Some(name) = at else { return false };
            if name == ancestor {
                return true;
            }
            at = self.parts.get(&name).and_then(|p| p.parent.clone());
        }
        false
    }

    /// Put `new` in every part and object that holds all of `sources`: a
    /// vertex made between them (an edge cut, a face split) belongs where
    /// they do.
    pub(crate) fn join_parts_of(&mut self, sources: &[u64], new: u64) {
        for part in self.parts.values_mut() {
            if sources.iter().all(|s| part.vertices.contains(s)) {
                part.vertices.insert(new);
            }
        }
        for object in self.model.objects.values_mut() {
            if sources.iter().all(|s| object.vertices.contains(s)) && !object.vertices.contains(&new) {
                object.vertices.push(new);
            }
        }
    }

    pub(crate) fn remap_vertex(&mut self, from: u64, to: u64) {
        self.remap_seam_vertex(from, to);
        for part in self.parts.values_mut() {
            if part.vertices.remove(&from) {
                part.vertices.insert(to);
            }
        }
    }

    pub(crate) fn forget_part_vertex(&mut self, id: u64) {
        for part in self.parts.values_mut() {
            part.vertices.remove(&id);
        }
    }
}

/// Compact description of a part, as an agent first reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct PartSummary {
    pub name: String,
    pub parent: Option<String>,
    pub relation: Relation,
    pub color: Option<[f64; 3]>,
    pub material: Option<MaterialRef>,
    pub vertices: usize,
    pub faces: usize,
    pub missing: Vec<u64>,
    pub bounds: Option<([f64; 3], [f64; 3])>,
    pub centroid: [f64; 3],
    pub bones: BTreeMap<String, f64>,
    pub neighbours: BTreeMap<String, usize>,
    pub uv_islands: usize,
}

fn face_normal(pts: &[[f64; 3]]) -> [f64; 3] {
    newell(pts)
}

fn uv_islands(mesh: &Mesh, faces: &[u64]) -> usize {
    if faces.is_empty() {
        return 0;
    }
    if faces.iter().all(|f| !mesh.model.uvs.contains_key(f)) {
        return 0;
    }
    // Faces that share a vertex with a UV on both are one island.
    let mut parent: BTreeMap<u64, u64> = faces.iter().map(|f| (*f, *f)).collect();
    let find = |parent: &BTreeMap<u64, u64>, mut id: u64| {
        while parent.get(&id).copied().unwrap_or(id) != id {
            id = parent[&id];
        }
        id
    };
    let mut at_vertex: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for &face in faces {
        let Some(uvs) = mesh.model.uvs.get(&face) else {
            continue;
        };
        for v in uvs.keys() {
            at_vertex.entry(*v).or_default().push(face);
        }
    }
    for group in at_vertex.values() {
        let root = find(&parent, group[0]);
        for &face in group.iter().skip(1) {
            let other = find(&parent, face);
            if other != root {
                parent.insert(other, root);
            }
        }
    }
    let mut roots = BTreeSet::new();
    for &face in faces {
        if mesh.model.uvs.contains_key(&face) {
            roots.insert(find(&parent, face));
        }
    }
    roots.len()
}

impl Mesh {
    pub(crate) fn array_source(&mut self, root: &str, copies: u32) -> Result<Vec<String>, String> {
        let faces = self.part_faces(root)?;
        if faces.is_empty() {
            return Err(format!("{root} has no complete faces"));
        }
        let names: Vec<_> = self.parts.keys().filter(|name| self.part_is_within(name, root)).cloned().collect();
        for name in &names {
            for index in 2..=copies + 1 {
                let target = format!("{name}_{index}");
                if self.parts.contains_key(&target) {
                    return Err(format!("{target} is already a part"));
                }
            }
        }
        self.set_selected_faces(faces.into_iter().collect());
        if self.part_vertices(root, true)? != self.selection.vertices {
            return Err(format!("{root} contains vertices outside its complete faces"));
        }
        Ok(names)
    }

    pub(crate) fn split_array_parts(&mut self, root: &str, names: &[String], copies: usize, vertices: &[u64]) {
        // Duplication appends one block per copy and inherits source membership.
        // Move each block out of the source tree before assigning new names.
        for (i, block) in vertices.chunks_exact(vertices.len() / copies).enumerate() {
            let suffix = i + 2;
            for name in names {
                let Some(source) = self.parts.get_mut(name) else { continue };
                let part = Part {
                    name: format!("{name}_{suffix}"),
                    parent: if name == root {
                        source.parent.clone()
                    } else {
                        source.parent.as_ref().map(|p| format!("{p}_{suffix}"))
                    },
                    vertices: block.iter().copied().filter(|id| source.vertices.remove(id)).collect(),
                    relation: Relation::Unique,
                    color: source.color,
                    material: source.material.clone(),
                };
                if let Some(path) = self.part_textures.get(name) {
                    self.part_textures.insert(part.name.clone(), path.clone());
                }
                self.parts.insert(part.name.clone(), part);
            }
        }
    }
}
