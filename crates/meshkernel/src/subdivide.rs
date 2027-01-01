//! Catmull-Clark subdivision with semi-sharp creases (`DeRose`, Kass and Truong 1998).
//!
//! One level makes a face point (the average of a face's corners), an edge point and a new
//! position for every old vertex, then replaces each n-sided face with n quads. Old vertices keep
//! their ids; the face points and edge points are new vertices; every old face goes and every
//! quad is new.
//!
//! An edge has a sharpness: 0 is smooth, 1 or more is sharp for that level. Each level takes one
//! off a crease's sharpness, so a crease of 2 is sharp for two levels and smooth after. A boundary
//! edge (one face) is always sharp. A fractional sharpness blends the smooth and sharp rules.
//! Edge point: the average of the ends and the two face points, blended with the midpoint by the
//! sharpness. Vertex with fewer than two sharp edges: `(F + 2R + (n - 3)P) / n`. With two: the
//! crease rule `(a + 6P + b) / 8` (a corner, held in place, when it has only those two edges),
//! blended by the mean sharpness. With three or more: held in place, blended likewise.
//!
//! UVs are subdivided linearly at the corners (so a UV island's outline stays put), skin weights
//! are averaged onto the new vertices (four influences at most, summing as the parts did), seams
//! split with their edges, and a new vertex joins a named object when all its parents are in it.

use std::collections::{BTreeMap, BTreeSet};

use genos_meshcheck::model::Influence;
use genos_meshcheck::topology;

use crate::vec3::{add, lerp, scale, V3};
use crate::{Change, Mesh};

type Key = (u64, u64);

fn key(a: u64, b: u64) -> Key {
    (a.min(b), a.max(b))
}

fn average(points: &[V3]) -> V3 {
    let sum = points.iter().fold([0.0; 3], |total, point| add(total, *point));
    scale(sum, 1.0 / count(points.len()))
}

fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

impl Mesh {
    /// Every edge whose two faces turn by more than `degrees` (the angle between
    /// their normals), each once as a vertex pair. A hard-surface model's
    /// corners, for creases that hold through [`Mesh::subdivide`] while its
    /// bevels and curves smooth. An edge with one face or three is left out.
    #[must_use]
    pub fn sharp_edges(&self, degrees: f64) -> Vec<[u64; 2]> {
        let mut faces_of: BTreeMap<Key, Vec<u64>> = BTreeMap::new();
        for (&id, c) in &self.model.faces {
            for i in 0..c.len() {
                faces_of.entry(key(c[i], c[(i + 1) % c.len()])).or_default().push(id);
            }
        }
        let limit = degrees.to_radians().cos();
        faces_of
            .into_iter()
            .filter_map(|((a, b), faces)| {
                let [f, g] = faces[..] else { return None };
                let (n, m) = (self.face_normal(f)?, self.face_normal(g)?);
                (n[0] * m[0] + n[1] * m[1] + n[2] * m[2] < limit).then_some([a, b])
            })
            .collect()
    }

    /// Subdivide the whole mesh `levels` times (1 to 4). `creases` are edges (pairs of vertex
    /// ids) with a sharpness each, 0 or more.
    ///
    /// # Errors
    /// A level count outside 1 to 4, a crease edge that is not in the mesh or has a sharpness that
    /// is negative or not a number, no faces, an edge with three or more faces, a result over
    /// the `max_faces` setting ([`crate::settings::MeshSettings`], 10 million by default), or a result the topology check names when the mesh was clean before.
    pub fn subdivide(&mut self, levels: usize, creases: &[([u64; 2], f64)]) -> Result<Change, String> {
        self.subdivide_scope(levels, creases, &BTreeSet::new())
    }

    pub(crate) fn subdivide_scope(&mut self, levels: usize, creases: &[([u64; 2], f64)], scope: &BTreeSet<u64>) -> Result<Change, String> {
        if !(1..=4).contains(&levels) {
            return Err("levels is a whole number from 1 to 4".into());
        }
        let mut keep = BTreeSet::new();
        if !scope.is_empty() {
            for (&face, corners) in &self.model.faces {
                let selected = corners.iter().filter(|v| scope.contains(*v)).count();
                if selected == 0 {
                    keep.insert(face);
                } else if selected != corners.len() {
                    return Err(format!("face {face} crosses the subdivision scope; include all parts sharing the seam"));
                }
            }
        }
        if self.model.faces.len() == keep.len() {
            return Err("there are no faces to subdivide".into());
        }
        let selected = self.model.faces.iter().filter(|(id, _)| !keep.contains(*id)).map(|(_, corners)| corners);
        let corners: usize = selected.clone().map(Vec::len).sum();
        let most = self.settings.max_faces;
        let made = corners.saturating_mul(4_usize.pow(u32::try_from(levels - 1).unwrap_or(0))).saturating_add(keep.len());
        if made > most {
            return Err(format!("{levels} levels would make {made} faces, more than the max_faces setting of {most}; raise it with set_mesh_settings or use fewer levels"));
        }
        let edges: BTreeSet<Key> = selected.flat_map(|c| (0..c.len()).map(|i| key(c[i], c[(i + 1) % c.len()]))).collect();
        let mut sharp: BTreeMap<Key, f64> = BTreeMap::new();
        for &([a, b], sharpness) in creases {
            if !(sharpness >= 0.0 && sharpness.is_finite()) {
                return Err("a crease's sharpness is a number, 0 or more".into());
            }
            if !edges.contains(&key(a, b)) {
                if !scope.is_empty() {
                    return Err(format!("edge {a} to {b} is not in the selected parts"));
                }
                return Err(format!("edge {a} to {b} is not in the mesh"));
            }
            if sharpness > 0.0 {
                sharp.insert(key(a, b), sharpness);
            }
        }
        let was_clean = topology::check(&self.model).failures().is_empty();
        let before = self.clone();
        let result = (0..levels).try_for_each(|_| self.level(&mut sharp, &keep));
        let clean_now = result.is_ok() && topology::check(&self.model).failures().is_empty();
        if result.is_err() || (was_clean && !clean_now) {
            *self = before;
            return result.and(Err("the subdivision would leave an open or tangled surface; nothing changed".into()));
        }
        Ok(Change {
            added_vertices: self.model.vertices.keys().filter(|id| !before.model.vertices.contains_key(id)).copied().collect(),
            removed_vertices: Vec::new(),
            added_faces: self.model.faces.keys().filter(|id| !keep.contains(*id)).copied().collect(),
            removed_faces: before.model.faces.keys().filter(|id| !keep.contains(*id)).copied().collect(),
        })
    }

    fn level(&mut self, sharp: &mut BTreeMap<Key, f64>, keep: &BTreeSet<u64>) -> Result<(), String> {
        let faces: Vec<(u64, Vec<u64>)> = self.model.faces.iter().filter(|(id, _)| !keep.contains(*id)).map(|(id, c)| (*id, c.clone())).collect();
        let mut edge_faces: BTreeMap<Key, Vec<usize>> = BTreeMap::new();
        let mut vertex_faces: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
        for (at, (_, corners)) in faces.iter().enumerate() {
            for (i, &v) in corners.iter().enumerate() {
                edge_faces.entry(key(v, corners[(i + 1) % corners.len()])).or_default().push(at);
                vertex_faces.entry(v).or_default().push(at);
            }
        }
        if let Some(((a, b), list)) = edge_faces.iter().find(|(_, list)| list.len() > 2) {
            return Err(format!("edge {a} to {b} has {} faces; subdivision needs at most two", list.len()));
        }
        let mut face_point = Vec::with_capacity(faces.len());
        for (_, corners) in &faces {
            face_point.push(average(&self.corner_points(corners)?));
        }
        let edge_sharp: BTreeMap<Key, f64> = edge_faces.iter().map(|(edge, list)| (*edge, if list.len() == 1 { f64::INFINITY } else { sharp.get(edge).copied().unwrap_or(0.0) })).collect();
        // Edge points.
        let mut edge_point: BTreeMap<Key, V3> = BTreeMap::new();
        for (edge, list) in &edge_faces {
            let (a, b) = (self.position(edge.0)?, self.position(edge.1)?);
            let middle = lerp(a, b, 0.5);
            let smooth = if let [first, second] = list[..] { average(&[a, b, face_point[first], face_point[second]]) } else { middle };
            edge_point.insert(*edge, lerp(smooth, middle, edge_sharp[edge].min(1.0)));
        }
        let moved = self.moved_vertices(&edge_faces, &vertex_faces, &face_point, &edge_sharp)?;
        // Write: new vertices, then the quads.
        let mut edge_vertex: BTreeMap<Key, u64> = BTreeMap::new();
        for (edge, point) in &edge_point {
            let id = self.add_vertex(*point);
            let weights = self.blend_weights(&[edge.0, edge.1]);
            self.set_weights_of(id, weights);
            edge_vertex.insert(*edge, id);
        }
        let mut face_vertex = Vec::with_capacity(faces.len());
        for ((_, corners), point) in faces.iter().zip(&face_point) {
            let id = self.add_vertex(*point);
            let weights = self.blend_weights(corners);
            self.set_weights_of(id, weights);
            face_vertex.push(id);
        }
        for (vertex, point) in &moved {
            self.model.vertices.insert(*vertex, *point);
        }
        // A part keeps the new points inside it: an edge point whose two ends
        // are in it and a face point whose corners all are.
        for part in self.parts.values_mut() {
            let edge_ids = edge_vertex.iter().filter(|((a, b), _)| part.vertices.contains(a) && part.vertices.contains(b)).map(|(_, id)| *id);
            let face_ids = faces.iter().zip(&face_vertex).filter(|((_, c), _)| c.iter().all(|v| part.vertices.contains(v))).map(|(_, id)| *id);
            let added: Vec<u64> = edge_ids.chain(face_ids).collect();
            part.vertices.extend(added);
        }
        for (at, (id, corners)) in faces.iter().enumerate() {
            self.model.faces.remove(id);
            let previous = self.model.uvs.remove(id);
            let uv = previous.as_ref().filter(|map| corners.iter().all(|c| map.contains_key(c)));
            let n = corners.len();
            let corner_uv = |i: usize| uv.and_then(|map| map.get(&corners[i % n]).copied());
            let face_uv = uv.map(|_| {
                let sum = (0..n).filter_map(corner_uv).fold([0.0; 2], |t, p| [t[0] + p[0], t[1] + p[1]]);
                [sum[0] / count(n), sum[1] / count(n)]
            });
            for i in 0..n {
                let (here, next, before) = (corners[i], corners[(i + 1) % n], corners[(i + n - 1) % n]);
                let (next_edge, before_edge) = (edge_vertex[&key(here, next)], edge_vertex[&key(before, here)]);
                let new = self.push_face(vec![here, next_edge, face_vertex[at], before_edge]);
                if let (Some(me), Some(ahead), Some(behind), Some(middle)) = (corner_uv(i), corner_uv(i + 1), corner_uv(i + n - 1), face_uv) {
                    let halfway = |p: [f64; 2], q: [f64; 2]| [f64::midpoint(p[0], q[0]), f64::midpoint(p[1], q[1])];
                    self.model.uvs.insert(new, BTreeMap::from([(here, me), (next_edge, halfway(me, ahead)), (face_vertex[at], middle), (before_edge, halfway(behind, me))]));
                }
            }
        }
        self.split_seams(&edge_vertex);
        self.join_objects(&edge_vertex, &faces, &face_vertex);
        // Sharpness of each half of a crease is one less.
        let carried: BTreeMap<Key, f64> = sharp.iter().filter(|(_, s)| **s > 1.0).map(|(edge, s)| (*edge, *s - 1.0)).collect();
        sharp.clear();
        for (edge, s) in carried {
            if let Some(&middle) = edge_vertex.get(&edge) {
                sharp.insert(key(edge.0, middle), s);
                sharp.insert(key(middle, edge.1), s);
            }
        }
        Ok(())
    }

    /// Where each old vertex goes: the smooth rule, the crease rule or held in place, by its sharp edges.
    fn moved_vertices(&self, edge_faces: &BTreeMap<Key, Vec<usize>>, vertex_faces: &BTreeMap<u64, Vec<usize>>, face_point: &[V3], edge_sharp: &BTreeMap<Key, f64>) -> Result<BTreeMap<u64, V3>, String> {
        let mut vertex_edges: BTreeMap<u64, Vec<Key>> = BTreeMap::new();
        for edge in edge_faces.keys() {
            vertex_edges.entry(edge.0).or_default().push(*edge);
            vertex_edges.entry(edge.1).or_default().push(*edge);
        }
        let mut moved: BTreeMap<u64, V3> = BTreeMap::new();
        for (&vertex, around) in &vertex_edges {
            let at = self.position(vertex)?;
            let touching = vertex_faces.get(&vertex).map_or(&[][..], Vec::as_slice);
            let valence = count(around.len());
            let mut smooth = at;
            if around.len() >= 3 {
                let from_faces = average(&touching.iter().map(|&f| face_point[f]).collect::<Vec<_>>());
                let mut midpoints = Vec::with_capacity(around.len());
                for edge in around {
                    midpoints.push(lerp(self.position(edge.0)?, self.position(edge.1)?, 0.5));
                }
                let from_edges = average(&midpoints);
                smooth = scale(add(add(from_faces, scale(from_edges, 2.0)), scale(at, valence - 3.0)), 1.0 / valence);
            }
            let creased: Vec<(Key, f64)> = around.iter().map(|edge| (*edge, edge_sharp[edge])).filter(|(_, s)| *s > 0.0).collect();
            let mean = creased.iter().map(|(_, s)| *s).sum::<f64>() / count(creased.len().max(1));
            let weight = mean.min(1.0);
            let point = match creased[..] {
                [] | [_] => smooth,
                [(first, _), (second, _)] if around.len() > 2 => {
                    let other = |edge: Key| self.position(if edge.0 == vertex { edge.1 } else { edge.0 });
                    let crease = scale(add(add(other(first)?, scale(at, 6.0)), other(second)?), 0.125);
                    lerp(smooth, crease, weight)
                }
                _ => lerp(smooth, at, weight),
            };
            moved.insert(vertex, point);
        }
        Ok(moved)
    }

    /// The skin of a vertex that sits among `parts`: their influences averaged, the strongest four.
    fn blend_weights(&self, parts: &[u64]) -> Option<Vec<Influence>> {
        let skinned: Vec<&Vec<Influence>> = parts.iter().filter_map(|p| self.model.weights.get(p)).collect();
        if skinned.is_empty() {
            return None;
        }
        let share = 1.0 / count(parts.len());
        let mut sum: BTreeMap<&str, f64> = BTreeMap::new();
        for influences in &skinned {
            for influence in *influences {
                *sum.entry(influence.bone.as_str()).or_default() += influence.weight * share;
            }
        }
        let target: f64 = sum.values().sum();
        let mut ranked: Vec<(&str, f64)> = sum.into_iter().collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        ranked.truncate(4);
        let kept: f64 = ranked.iter().map(|(_, w)| *w).sum();
        let fix = if kept > 0.0 { target / kept } else { 1.0 };
        Some(ranked.into_iter().map(|(bone, weight)| Influence { bone: bone.to_owned(), weight: weight * fix }).collect())
    }

    fn set_weights_of(&mut self, id: u64, weights: Option<Vec<Influence>>) {
        if let Some(weights) = weights {
            self.model.weights.insert(id, weights);
        }
    }

    fn split_seams(&mut self, edge_vertex: &BTreeMap<Key, u64>) {
        let old = std::mem::take(&mut self.seams);
        for [a, b] in old {
            match edge_vertex.get(&(a, b)) {
                Some(&middle) => {
                    self.seams.insert([a.min(middle), a.max(middle)]);
                    self.seams.insert([b.min(middle), b.max(middle)]);
                }
                None => {
                    self.seams.insert([a, b]);
                }
            }
        }
    }

    fn join_objects(&mut self, edge_vertex: &BTreeMap<Key, u64>, faces: &[(u64, Vec<u64>)], face_vertex: &[u64]) {
        for object in self.model.objects.values_mut() {
            let members: BTreeSet<u64> = object.vertices.iter().copied().collect();
            let mut joined: Vec<u64> = edge_vertex.iter().filter(|(edge, _)| members.contains(&edge.0) && members.contains(&edge.1)).map(|(_, id)| *id).collect();
            joined.extend(faces.iter().zip(face_vertex).filter(|((_, corners), _)| corners.iter().all(|c| members.contains(c))).map(|(_, id)| *id));
            object.vertices.extend(joined);
        }
    }
}
