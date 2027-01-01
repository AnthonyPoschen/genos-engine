//! Blender batch 4, detail on the selection: bisect, region inset,
//! individual extrude, and several loop cuts at once.

use std::collections::{BTreeMap, BTreeSet};

use crate::select::{Mode, SetOp};
use crate::vec3::{add, cross, dot, lerp, newell, scale, sub, unit, V3};
use crate::{Change, Mesh};

const ON_PLANE: f64 = 1e-9;

fn key(a: u64, b: u64) -> [u64; 2] {
    if a < b {
        [a, b]
    } else {
        [b, a]
    }
}

impl Mesh {
    /// Cut the selected faces along the plane through `point` with normal
    /// `normal`, as Blender's Bisect. Neighbouring faces get the new vertex
    /// on a shared edge too, so nothing is left with a T-junction. The cut
    /// edges are selected.
    ///
    /// # Errors
    /// No faces are selected, or the normal has no length.
    pub fn bisect_selection(&mut self, point: V3, normal: V3) -> Result<Change, String> {
        let plane = unit(normal).ok_or("the plane normal has no length")?;
        let faces: Vec<u64> = self.selection.faces.iter().copied().collect();
        if faces.is_empty() {
            return Err("no faces are selected".into());
        }
        let side = |p: V3| dot(sub(p, point), plane);
        let mut cuts: BTreeMap<[u64; 2], u64> = BTreeMap::new();
        let mut change = Change::default();
        for f in &faces {
            let corners = self.face(*f)?.clone();
            for i in 0..corners.len() {
                let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
                let e = key(a, b);
                if cuts.contains_key(&e) {
                    continue;
                }
                let (pa, pb) = (self.position(e[0])?, self.position(e[1])?);
                let (da, db) = (side(pa), side(pb));
                if (da > ON_PLANE && db < -ON_PLANE) || (da < -ON_PLANE && db > ON_PLANE) {
                    let t = da / (da - db);
                    let source = if t <= 0.5 { e[0] } else { e[1] };
                    let id = self.clone_vertex(source, lerp(pa, pb, t));
                    cuts.insert(e, id);
                    change.added_vertices.push(id);
                }
            }
        }
        // Put each new vertex into every face that uses its edge.
        let ids: Vec<u64> = self.model.faces.keys().copied().collect();
        for f in ids {
            let corners = self.model.faces[&f].clone();
            let mut out = Vec::with_capacity(corners.len() + 2);
            for i in 0..corners.len() {
                let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
                out.push(a);
                if let Some(&mid) = cuts.get(&key(a, b)) {
                    out.push(mid);
                    if let Some(uvs) = self.model.uvs.get_mut(&f) {
                        if let (Some(ua), Some(ub)) = (uvs.get(&a).copied(), uvs.get(&b).copied()) {
                            let (pa, pb, pm) = (
                                self.model.vertices[&a],
                                self.model.vertices[&b],
                                self.model.vertices[&mid],
                            );
                            let whole = crate::vec3::length(sub(pb, pa)).max(1e-12);
                            let t = crate::vec3::length(sub(pm, pa)) / whole;
                            uvs.insert(
                                mid,
                                [ua[0] + (ub[0] - ua[0]) * t, ua[1] + (ub[1] - ua[1]) * t],
                            );
                        }
                    }
                }
            }
            if out.len() != corners.len() {
                self.model.faces.insert(f, out);
            }
        }
        // Split each selected face across its two on-plane corners.
        let mut cut_edges = BTreeSet::new();
        for f in &faces {
            let corners = self.model.faces[f].clone();
            let on: Vec<usize> = (0..corners.len())
                .filter(|&i| side(self.model.vertices[&corners[i]]).abs() <= 1e-7)
                .collect();
            let [i, j] = on[..] else { continue };
            if j - i < 2 || (i == 0 && j == corners.len() - 1) {
                if j - i == 1 || (i == 0 && j == corners.len() - 1) {
                    cut_edges.insert(key(corners[i], corners[j]));
                }
                continue;
            }
            let first: Vec<u64> = corners[i..=j].to_vec();
            let mut second: Vec<u64> = corners[j..].to_vec();
            second.extend_from_slice(&corners[..=i]);
            let uvs = self.model.uvs.get(f).cloned();
            self.model.faces.insert(*f, first);
            let id = self.push_face(second);
            if let Some(uvs) = uvs {
                self.model.uvs.insert(id, uvs);
            }
            change.added_faces.push(id);
            cut_edges.insert(key(corners[i], corners[j]));
        }
        self.selection.mode = Mode::Edge;
        self.apply_selection(SetOp::Set, BTreeSet::new(), cut_edges, BTreeSet::new());
        Ok(change)
    }

    /// Inset the selected faces as one region, as Blender's Inset Faces
    /// with Individual off: the outline moves `thickness` inward along the
    /// surface and a ring of quads fills the gap. The inner faces stay selected.
    ///
    /// # Errors
    /// No faces, a thickness that is not positive, or the extrude is refused.
    pub fn inset_region(&mut self, thickness: f64) -> Result<Change, String> {
        if !(thickness.is_finite() && thickness > 0.0) {
            return Err("the inset thickness is above zero".into());
        }
        let change = self.extrude_selection(0.0, Some([0.0; 3]))?;
        let faces = self.selection.faces.clone();
        let mut directed: BTreeSet<(u64, u64)> = BTreeSet::new();
        for f in &faces {
            let c = &self.model.faces[f];
            for i in 0..c.len() {
                directed.insert((c[i], c[(i + 1) % c.len()]));
            }
        }
        let next: BTreeMap<u64, u64> = directed
            .iter()
            .filter(|(a, b)| !directed.contains(&(*b, *a)))
            .map(|(a, b)| (*a, *b))
            .collect();
        let prev: BTreeMap<u64, u64> = next.iter().map(|(a, b)| (*b, *a)).collect();
        let normals = self.normals_restricted(&faces);
        let mut moves = Vec::new();
        for (&v, &n_v) in &next {
            let (Some(&p_v), Some(&normal)) = (prev.get(&v), normals.get(&v)) else {
                continue;
            };
            let here = self.position(v)?;
            let e1 = unit(sub(here, self.position(p_v)?)).unwrap_or([0.0; 3]);
            let e2 = unit(sub(self.position(n_v)?, here)).unwrap_or([0.0; 3]);
            let (in1, in2) = (cross(normal, e1), cross(normal, e2));
            let Some(dir) = unit(add(in1, in2)) else {
                continue;
            };
            let reach = thickness / dot(dir, in1).max(0.1);
            moves.push((v, add(here, scale(dir, reach))));
        }
        for (v, p) in moves {
            self.model.vertices.insert(v, p);
        }
        Ok(change)
    }

    pub(crate) fn offset_inset(&mut self, distance: f64, rim: &[u64]) -> Result<(), String> {
        let normals = self.normals_restricted(&self.selection.faces);
        if normals.len() != self.selection.vertices.len() {
            return Err("inset relief needs a surface normal at every inner vertex".into());
        }
        for (id, normal) in normals {
            let point = add(self.position(id)?, scale(normal, distance));
            if !point.iter().all(|v| v.is_finite()) {
                return Err("inset relief exceeds the coordinate range".into());
            }
            self.model.vertices.insert(id, point);
        }
        self.check_inset_rim(rim)
    }

    pub(crate) fn check_inset_rim(&self, rim: &[u64]) -> Result<(), String> {
        for &id in rim {
            let [a, b, c, d] = self.face(id)?.as_slice() else {
                return Err(format!("expected a quad at inset rim face {id}"));
            };
            let outer = sub(self.position(*b)?, self.position(*a)?);
            let inner = sub(self.position(*c)?, self.position(*d)?);
            if dot(outer, inner) <= 0.0 {
                return Err(format!("inset relief collapses or reverses rim face {id}, reduce thickness or relief"));
            }
        }
        Ok(())
    }

    /// Normals at the corners of `faces`, from those faces only.
    fn normals_restricted(&self, faces: &BTreeSet<u64>) -> BTreeMap<u64, V3> {
        let mut sum: BTreeMap<u64, V3> = BTreeMap::new();
        for f in faces {
            let c = &self.model.faces[f];
            let pts: Vec<V3> = c
                .iter()
                .filter_map(|v| self.model.vertices.get(v).copied())
                .collect();
            let n = newell(&pts);
            for v in c {
                let s = sum.entry(*v).or_insert([0.0; 3]);
                *s = add(*s, n);
            }
        }
        sum.into_iter()
            .filter_map(|(v, n)| unit(n).map(|u| (v, u)))
            .collect()
    }

    /// Extrude each selected face on its own, as Blender's Extrude
    /// Individual Faces. The moved faces stay selected.
    ///
    /// # Errors
    /// No faces are selected, or an extrude is refused.
    pub fn extrude_individual(&mut self, distance: f64) -> Result<Change, String> {
        let faces: Vec<u64> = self.selection.faces.iter().copied().collect();
        if faces.is_empty() {
            return Err("no faces are selected".into());
        }
        let mut total = Change::default();
        for f in &faces {
            let c = self.extrude_faces(&[*f], distance)?;
            total.added_vertices.extend(c.added_vertices);
            total.added_faces.extend(c.added_faces);
            total.removed_vertices.extend(c.removed_vertices);
        }
        self.selection.mode = Mode::Face;
        self.apply_selection(
            SetOp::Set,
            BTreeSet::new(),
            BTreeSet::new(),
            faces.into_iter().collect(),
        );
        Ok(total)
    }

    /// `cuts` evenly spaced loop cuts across the one selected edge, as
    /// Blender's Loop Cut with Number of Cuts. The new loops are selected.
    ///
    /// # Errors
    /// Not one selected edge, cuts outside 1 to 64, or a cut is refused.
    pub fn loop_cuts(&mut self, cuts: u32) -> Result<Change, String> {
        if cuts == 0 || cuts > 64 {
            return Err("cuts is 1 to 64".into());
        }
        if self.selection.edges.len() != 1 {
            return Err(format!(
                "loop cut needs one selected edge, not {}",
                self.selection.edges.len()
            ));
        }
        let [mut a, b] = *self.selection.edges.iter().next().ok_or("no edge")?;
        let mut total = Change::default();
        let mut fresh = BTreeSet::new();
        for k in 0..cuts {
            let t = 1.0 / f64::from(cuts + 1 - k);
            let c = self.loop_cut([a, b], t)?;
            let edges = self.all_edges();
            a = c
                .added_vertices
                .iter()
                .copied()
                .find(|v| edges.contains(&key(*v, b)))
                .ok_or("the cut lost its edge")?;
            fresh.extend(c.added_vertices.iter().copied());
            total.added_vertices.extend(c.added_vertices);
            total.added_faces.extend(c.added_faces);
        }
        self.selection.mode = Mode::Vertex;
        self.apply_selection(SetOp::Set, fresh, BTreeSet::new(), BTreeSet::new());
        self.selection.mode = Mode::Edge;
        Ok(total)
    }

    /// Offset edge loop cut: two support loops, one each side of the edge
    /// loop through the single selected edge, each `offset` of the way
    /// from it: a fraction of the neighbouring edge (0 to 0.5 exclusive), or
    /// with `world` a distance in world units.
    /// The usual way to hold an edge's sharpness under subdivision: the
    /// closer the loops, the tighter the edge. An edge on the surface's
    /// border gets the one loop it has room for. The new loops are
    /// selected.
    ///
    /// # Errors
    /// Not one selected edge, an offset outside 0 to 0.5, a face beside the
    /// edge that is not a quad, or a cut refused.
    pub fn offset_loop_cut(&mut self, offset: f64, world: bool) -> Result<Change, String> {
        if !(offset > 0.0 && (world || offset < 0.5)) {
            return Err("the offset is above 0, and below 0.5 as a fraction of the neighbouring edge".into());
        }
        if self.selection.edges.len() != 1 {
            return Err(format!("offset loop cut needs one selected edge, not {}", self.selection.edges.len()));
        }
        let [a, b] = *self.selection.edges.iter().next().ok_or("no edge")?;
        let mut sides: Vec<u64> = Vec::new();
        for corners in self.model.faces.values() {
            let n = corners.len();
            let Some(i) = (0..n).find(|i| key(corners[*i], corners[(*i + 1) % n]) == key(a, b)) else {
                continue;
            };
            if n != 4 {
                return Err("a face beside the edge is not a quad".into());
            }
            // The corner after the edge's far end is joined to `a` by the
            // neighbouring edge when the edge runs a to b, or is `a`'s
            // other neighbour when it runs b to a.
            let across = if corners[i] == a { corners[(i + 3) % n] } else { corners[(i + 2) % n] };
            sides.push(across);
        }
        if sides.is_empty() {
            return Err("the edge is in no face".into());
        }
        let mut total = Change::default();
        let mut fresh = BTreeSet::new();
        for across in sides {
            if !self.all_edges().contains(&key(a, across)) {
                return Err("the first cut changed the neighbouring edge; cut the sides one at a time".into());
            }
            let t = if world {
                let at = |v: u64| self.model.vertices.get(&v).copied().unwrap_or([0.0; 3]);
                offset / crate::vec3::length(crate::vec3::sub(at(a), at(across))).max(f64::MIN_POSITIVE)
            } else {
                offset
            };
            let c = self.loop_cut([a, across], t)?;
            fresh.extend(c.added_vertices.iter().copied());
            total.added_vertices.extend(c.added_vertices);
            total.added_faces.extend(c.added_faces);
        }
        self.selection.mode = Mode::Vertex;
        self.apply_selection(SetOp::Set, fresh, BTreeSet::new(), BTreeSet::new());
        self.selection.mode = Mode::Edge;
        Ok(total)
    }
}
