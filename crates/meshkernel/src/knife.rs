//! A knife along a path of points on the surface: a lip line, a lid line, a
//! panel seam or a hatch outline cut across whatever faces lie under it, with
//! an optional groove pressed in along the cut.
//!
//! Each segment between two waypoints cuts with the plane that holds the
//! segment and the surface normal there, limited to the faces whose centre
//! lies along that segment and within a face's size of it, so the plane
//! never reaches the far side of the model. A crossing near an edge's end
//! moves that vertex onto the cut instead of making a sliver. The cut edges
//! are selected.

use std::collections::{BTreeMap, BTreeSet};

use crate::select::{Mode, SetOp};
use crate::vec3::{add, cross, dot, length, lerp, scale, sub, unit, V3};
use crate::{Change, Mesh};

/// A groove pressed in along the cut: `depth` into the surface at the line,
/// easing to nothing `width` away from it.
#[derive(Clone, Copy, Debug)]
pub struct Groove {
    pub depth: f64,
    pub width: f64,
}

impl Mesh {
    fn face_centre_size(&self, f: u64) -> Option<(V3, f64)> {
        let c = self.model.faces.get(&f)?;
        let pts: Vec<V3> = c
            .iter()
            .filter_map(|v| self.model.vertices.get(v).copied())
            .collect();
        if pts.is_empty() {
            return None;
        }
        let n = 1.0 / f64::from(u32::try_from(pts.len()).unwrap_or(u32::MAX));
        let centre = pts.iter().fold([0.0; 3], |s, p| add(s, scale(*p, n)));
        let size = pts
            .iter()
            .map(|p| length(sub(*p, centre)))
            .fold(0.0, f64::max);
        Some((centre, size))
    }

    /// Cut along `points` (waypoints, pressed onto the surface's tangent plane
    /// at the nearest vertex) and
    /// select the cut edges; with `groove`, press the cut in.
    ///
    /// # Errors
    /// Fewer than two points, or the path crosses no faces.
    pub fn knife(&mut self, points: &[V3], groove: Option<Groove>) -> Result<Change, String> {
        if points.len() < 2 {
            return Err("the knife needs at least two points".into());
        }
        let stops: Vec<V3> = points
            .iter()
            .map(|p| {
                let v = self.vertex_nearest(*p).ok_or("the mesh has no vertices")?;
                let q = self.model.vertices.get(&v).copied().unwrap_or(*p);
                let n = self.vertex_normal(v);
                Ok::<V3, String>(sub(*p, scale(n, dot(sub(*p, q), n))))
            })
            .collect::<Result<_, _>>()?;
        let mut total = Change::default();
        let mut cut: BTreeSet<[u64; 2]> = BTreeSet::new();
        for (k, pair) in stops.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            let along = sub(b, a);
            let span = length(along);
            if span < 1e-12 {
                continue;
            }
            let normal = self.surface_normal_near(lerp(a, b, 0.5));
            let Some(plane) = unit(cross(along, normal)) else {
                continue;
            };
            let last = k + 2 == stops.len();
            let faces: BTreeSet<u64> = self
                .model
                .faces
                .keys()
                .copied()
                .filter(|f| {
                    self.face_centre_size(*f).is_some_and(|(c, size)| {
                        let t = dot(sub(c, a), along) / (span * span);
                        let near = lerp(a, b, t.clamp(0.0, 1.0));
                        let inside = t >= 0.0 && (t < 1.0 || (last && t <= 1.0));
                        let reach = t >= -size / span && t <= 1.0 + size / span;
                        (inside || reach) && length(sub(c, near)) <= size * 1.2
                    })
                })
                .filter(|f| self.face_normal(*f).is_some_and(|n| dot(n, normal) > 0.3))
                .collect();
            let faces: BTreeSet<u64> = (0..=4_u8)
                .flat_map(|i| self.connected_to_nearest(&faces, lerp(a, b, f64::from(i) / 4.0)))
                .collect();
            if faces.is_empty() {
                continue;
            }
            self.snap_near_crossings(&faces, a, plane);
            self.selection.mode = Mode::Face;
            self.apply_selection(SetOp::Set, BTreeSet::new(), BTreeSet::new(), faces);
            let change = self.bisect_selection(a, plane)?;
            total.added_vertices.extend(change.added_vertices);
            total.added_faces.extend(change.added_faces);
            cut.extend(self.selection.edges.iter().copied().filter(|e| {
                [e[0], e[1]].iter().all(|v| {
                    self.model.vertices.get(v).is_some_and(|p| {
                        let t = dot(sub(*p, a), along) / (span * span);
                        (-1e-6..=1.0 + 1e-6).contains(&t)
                    })
                })
            }));
        }
        if cut.is_empty() {
            return Err("the knife path crosses no faces".into());
        }
        // A face beside the cut that took a new vertex on its edge without
        // being split is now five-sided or more; rebuild it as quads round
        // a centre, so it shades as cleanly as the rest.
        let added: BTreeSet<u64> = total.added_vertices.iter().copied().collect();
        let swollen: Vec<(u64, Vec<u64>)> = self
            .model
            .faces
            .iter()
            .filter(|(_, c)| c.len() > 4 && c.iter().any(|v| added.contains(v)))
            .map(|(f, c)| (*f, c.clone()))
            .collect();
        for (face, ring) in swollen {
            let corners: Vec<u64> = ring
                .iter()
                .copied()
                .filter(|v| !added.contains(v))
                .collect();
            self.close_with_transition(face, &corners, &ring, &mut total)?;
        }
        if let Some(g) = groove {
            self.press_groove(&cut, g);
            self.mark_feature_edges(cut.iter().copied().collect::<Vec<_>>());
        }
        self.selection.mode = Mode::Edge;
        self.apply_selection(SetOp::Set, BTreeSet::new(), cut, BTreeSet::new());
        Ok(total)
    }

    /// The part of `faces` joined by shared edges to the one whose centre is
    /// nearest `point` (the knife seeds this at several points along each
    /// segment, so a crumpled patch that splits the strip loses nothing): the surface being drawn on, not a layer behind it.
    fn connected_to_nearest(&self, faces: &BTreeSet<u64>, point: V3) -> BTreeSet<u64> {
        let gap = |f: &u64| {
            self.face_centre_size(*f)
                .map_or(f64::MAX, |(c, _)| length(sub(c, point)))
        };
        let Some(seed) = faces
            .iter()
            .copied()
            .min_by(|x, y| gap(x).total_cmp(&gap(y)))
        else {
            return BTreeSet::new();
        };
        let mut by_edge: BTreeMap<[u64; 2], Vec<u64>> = BTreeMap::new();
        for f in faces {
            if let Some(c) = self.model.faces.get(f) {
                for i in 0..c.len() {
                    let (a, b) = (c[i], c[(i + 1) % c.len()]);
                    by_edge
                        .entry(if a < b { [a, b] } else { [b, a] })
                        .or_default()
                        .push(*f);
                }
            }
        }
        let mut kept = BTreeSet::from([seed]);
        let mut queue = vec![seed];
        while let Some(f) = queue.pop() {
            let Some(c) = self.model.faces.get(&f) else {
                continue;
            };
            for i in 0..c.len() {
                let (a, b) = (c[i], c[(i + 1) % c.len()]);
                for g in by_edge
                    .get(&if a < b { [a, b] } else { [b, a] })
                    .into_iter()
                    .flatten()
                {
                    if kept.insert(*g) {
                        queue.push(*g);
                    }
                }
            }
        }
        kept
    }

    /// Where the cut would cross an edge within a fifth of its length of
    /// one end, move that end onto the cutting plane instead, so the cut runs
    /// through the existing vertex: no sliver faces or needle edges, which
    /// shade as torn silver lines and tear when a groove presses them.
    fn snap_near_crossings(&mut self, faces: &BTreeSet<u64>, point: V3, plane: V3) {
        let side = |p: V3| dot(sub(p, point), plane);
        let mut moves: BTreeMap<u64, V3> = BTreeMap::new();
        for f in faces {
            let Some(ring) = self.model.faces.get(f) else {
                continue;
            };
            for i in 0..ring.len() {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                let (Some(&pa), Some(&pb)) =
                    (self.model.vertices.get(&a), self.model.vertices.get(&b))
                else {
                    continue;
                };
                let (da, db) = (side(pa), side(pb));
                if da * db >= 0.0 {
                    continue;
                }
                let t = da / (da - db);
                let (near, at, off) = if t < 0.2 {
                    (a, pa, da)
                } else if t > 0.8 {
                    (b, pb, db)
                } else {
                    continue;
                };
                moves
                    .entry(near)
                    .or_insert_with(|| sub(at, scale(plane, off)));
            }
        }
        for (v, at) in moves {
            self.model.vertices.insert(v, at);
        }
    }

    /// The mean vertex normal of the vertices nearest `point`.
    fn surface_normal_near(&self, point: V3) -> V3 {
        let mut near: Vec<(f64, u64)> = self
            .model
            .vertices
            .iter()
            .map(|(v, p)| (length(sub(*p, point)), *v))
            .collect();
        near.sort_by(|x, y| x.0.total_cmp(&y.0));
        let sum = near
            .iter()
            .take(6)
            .fold([0.0; 3], |s, (_, v)| add(s, self.vertex_normal(*v)));
        unit(sum).unwrap_or([0.0, 0.0, 1.0])
    }

    /// Move vertices into the surface along the cut: the full `depth` on the
    /// line, easing (smoothstep) to nothing at `width` from it. Distance is
    /// walked along edges from the cut, so a separate layer close behind the
    /// surface (the inside of a mouth, the far wall of a thin panel) is left
    /// alone.
    fn press_groove(&mut self, cut: &BTreeSet<[u64; 2]>, groove: Groove) {
        let width = groove.width.max(1e-9);
        let mut around: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for c in self.model.faces.values() {
            for i in 0..c.len() {
                let (a, b) = (c[i], c[(i + 1) % c.len()]);
                around.entry(a).or_default().push(b);
                around.entry(b).or_default().push(a);
            }
        }
        let at = |v: u64| self.model.vertices.get(&v).copied().unwrap_or([0.0; 3]);
        // Dijkstra from every cut vertex, carrying the normal of the cut
        // vertex it started from.
        let mut best: BTreeMap<u64, (f64, V3)> = cut
            .iter()
            .flat_map(|e| [e[0], e[1]])
            .map(|v| (v, (0.0, self.vertex_normal(v))))
            .collect();
        let mut queue: Vec<u64> = best.keys().copied().collect();
        while let Some(v) = queue.pop() {
            let (d, n) = best[&v];
            for w in around.get(&v).into_iter().flatten() {
                let step = d + length(sub(at(*w), at(v)));
                if step <= width && best.get(w).is_none_or(|(old, _)| step < *old) {
                    best.insert(*w, (step, n));
                    queue.push(*w);
                }
            }
        }
        let moves: Vec<(u64, V3)> = best
            .into_iter()
            .map(|(v, (gap, normal))| {
                let x = 1.0 - (gap / width).min(1.0);
                let ease = x * x * (3.0 - 2.0 * x);
                (v, sub(at(v), scale(normal, groove.depth * ease)))
            })
            .collect();
        for (v, p) in moves {
            self.model.vertices.insert(v, p);
        }
    }
}
