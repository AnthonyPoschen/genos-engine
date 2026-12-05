//! Lines on the surface that real meshes break: an edge loop that carries on
//! through irregular vertices (poles, triangles) by going straightest, and a
//! path through points, so a lip line, a lid line or a panel seam can be
//! picked on any topology without vertex ids.

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{dot, length, sub, unit};
use crate::Mesh;

fn key(a: u64, b: u64) -> [u64; 2] {
    if a < b {
        [a, b]
    } else {
        [b, a]
    }
}

impl Mesh {
    /// The edge loop through `edge`. Across a four-edge vertex it takes the
    /// opposite edge, as Blender does. At any other vertex it stops, unless
    /// `max_turn` (degrees) is given: then it takes the straightest edge on
    /// that shares no face with the incoming one, if it turns by at most
    /// `max_turn`.
    ///
    /// # Errors
    /// `edge` is not an edge.
    pub fn edge_loop_turning(
        &self,
        edge: [u64; 2],
        max_turn: Option<f64>,
    ) -> Result<BTreeSet<[u64; 2]>, String> {
        let start = key(edge[0], edge[1]);
        let edge_faces = self.edge_faces();
        if !edge_faces.contains_key(&start) {
            return Err(format!("{}-{} is not an edge", edge[0], edge[1]));
        }
        let mut around: BTreeMap<u64, Vec<[u64; 2]>> = BTreeMap::new();
        for e in edge_faces.keys() {
            around.entry(e[0]).or_default().push(*e);
            around.entry(e[1]).or_default().push(*e);
        }
        let at = |v: u64| self.model.vertices.get(&v).copied().unwrap_or([0.0; 3]);
        let cos_limit = max_turn.map(|t| t.to_radians().cos());
        let mut out = BTreeSet::from([start]);
        for (from, to) in [(start[0], start[1]), (start[1], start[0])] {
            let (mut prev, mut here) = (from, to);
            loop {
                let edges = around.get(&here).cloned().unwrap_or_default();
                let incoming = key(prev, here);
                let faces_in: BTreeSet<u64> = edge_faces
                    .get(&incoming)
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .collect();
                let apart = |e: &[u64; 2]| {
                    *e != incoming
                        && edge_faces
                            .get(e)
                            .is_some_and(|fs| fs.iter().all(|f| !faces_in.contains(f)))
                };
                let other = |e: &[u64; 2]| if e[0] == here { e[1] } else { e[0] };
                let next = if edges.len() == 4 {
                    edges.iter().copied().find(|e| apart(e))
                } else if let Some(limit) = cos_limit {
                    let heading = unit(sub(at(here), at(prev))).unwrap_or([0.0; 3]);
                    let turn = |e: &[u64; 2]| {
                        dot(
                            heading,
                            unit(sub(at(other(e)), at(here))).unwrap_or([0.0; 3]),
                        )
                    };
                    edges
                        .iter()
                        .copied()
                        .filter(|e| apart(e))
                        .max_by(|a, b| turn(a).total_cmp(&turn(b)))
                        .filter(|e| turn(e) >= limit)
                } else {
                    None
                };
                let Some(next) = next else { break };
                if !out.insert(next) {
                    break;
                }
                prev = here;
                here = other(&next);
            }
        }
        Ok(out)
    }

    /// The vertex nearest `point`.
    #[must_use]
    pub fn vertex_nearest(&self, point: [f64; 3]) -> Option<u64> {
        self.model
            .vertices
            .iter()
            .min_by(|a, b| length(sub(*a.1, point)).total_cmp(&length(sub(*b.1, point))))
            .map(|(v, _)| *v)
    }

    /// The vertices along shortest edge paths joining the vertices nearest
    /// each of `points` in turn: a line drawn on the surface by waypoints.
    ///
    /// # Errors
    /// Fewer than two points, or no path joins two of them.
    pub fn path_through(&self, points: &[[f64; 3]]) -> Result<Vec<u64>, String> {
        self.path_through_facing(points, false, None)
    }

    /// [`Mesh::path_through`]; with `outward`, only through vertices that
    /// face the same way as the surface at the waypoints (normal within 80
    /// degrees of theirs), so a lip line or a seam beside an opening stays on
    /// the outside and never cuts through the inner walls. With `corridor`,
    /// only through vertices within that distance of the straight line
    /// between the two waypoints of each leg, so the path cannot detour
    /// through a layer behind the surface (the back of a mouth, the far wall
    /// of a slot) that faces the same way.
    ///
    /// # Errors
    /// Fewer than two points, or no such path joins two of them.
    pub fn path_through_facing(
        &self,
        points: &[[f64; 3]],
        outward: bool,
        corridor: Option<f64>,
    ) -> Result<Vec<u64>, String> {
        self.path_through_snapped(points, outward, corridor, None)
    }

    /// [`Mesh::path_through_facing`], with two helps for waypoints guessed
    /// by eye. With `snap` (the direction toward the viewer), each waypoint
    /// first moves to the outermost surface along that line of sight, so a
    /// point guessed a little inside a lip or a slot lands on the outside
    /// instead of on an inner wall. And a leg that finds no path inside the
    /// corridor widens it, doubling up to sixteen times its width, before it
    /// gives up; the refusal names the widest corridor tried.
    ///
    /// # Errors
    /// Fewer than two points, a snapped waypoint that misses the surface, or
    /// no path joins two of them even in the widest corridor.
    pub fn path_through_snapped(
        &self,
        points: &[[f64; 3]],
        outward: bool,
        corridor: Option<f64>,
        snap: Option<[f64; 3]>,
    ) -> Result<Vec<u64>, String> {
        if points.len() < 2 {
            return Err("a path needs at least two points".into());
        }
        let placed: Vec<[f64; 3]> = match snap.and_then(unit) {
            Some(toward) => points
                .iter()
                .map(|p| {
                    self.cast_toward(*p, toward)
                        .map(|h| h.point)
                        .ok_or_else(|| format!("the waypoint {p:?} misses the surface along snap"))
                })
                .collect::<Result<_, _>>()?,
            None => points.to_vec(),
        };
        let stops: Vec<u64> = placed
            .iter()
            .map(|p| self.vertex_nearest(*p).ok_or("the mesh has no vertices"))
            .collect::<Result<_, _>>()?;
        let mut path = vec![stops[0]];
        for pair in stops.windows(2) {
            if pair[0] == pair[1] {
                continue;
            }
            let facing = unit(crate::vec3::add(
                self.vertex_normal(pair[0]),
                self.vertex_normal(pair[1]),
            ))
            .unwrap_or([0.0; 3]);
            let at = |v: u64| self.model.vertices.get(&v).copied().unwrap_or([0.0; 3]);
            let (a, b) = (at(pair[0]), at(pair[1]));
            let faces_out = |v: u64| !outward || dot(self.vertex_normal(v), facing) > 0.17;
            let leg = |width: Option<f64>| {
                let near_line = |v: u64| {
                    width.is_none_or(|width| {
                        let along = sub(b, a);
                        let t = (dot(sub(at(v), a), along) / dot(along, along).max(1e-24))
                            .clamp(0.0, 1.0);
                        length(sub(at(v), crate::vec3::lerp(a, b, t))) <= width
                    })
                };
                self.shortest_path_where(pair[0], pair[1], |v| near_line(v) && faces_out(v))
            };
            let mut width = corridor;
            let found = loop {
                match (leg(width), width) {
                    (Ok(found), _) => break found,
                    (Err(_), Some(w)) if corridor.is_some_and(|c| w < c * 16.0) => {
                        width = Some(w * 2.0)
                    }
                    (Err(e), Some(w)) => return Err(format!("{e} (corridor widened up to {w})")),
                    (Err(e), None) => return Err(e),
                }
            };
            path.extend(found.into_iter().skip(1));
        }
        Ok(path)
    }
}
