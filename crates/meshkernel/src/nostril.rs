//! A nostril (or any small blind opening) cut into an underside.
//!
//! The oval is cut into the surface first, so the hole's edge follows it
//! however coarse or fine the mesh is:
//!
//! 1. Take the faces the oval covers, facing the opening's way, and grow
//!    them until their outer boundary is one loop clear of the oval.
//! 2. Remove them, and lay a ring of points on the oval, dropped along the
//!    facing onto the removed surface.
//! 3. Zip the old boundary to the oval ring with triangles, in order of
//!    angle round the centre.
//! 4. Close the oval with one face, inset it so a rim circles the hole, and
//!    push the floor in.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;

use crate::select::{Mode, SetOp};
use crate::vec3::{add, cross, dot, scale, sub, unit, V3};
use crate::{Change, Mesh};

/// The cut: `centre` on the surface, `facing` the way the opening points
/// (the surface normal there when `None`), `across` and `along` the
/// opening's half-widths, `depth` how far in, all in world units.
#[derive(Clone, Copy, Debug)]
pub struct Nostril {
    pub centre: V3,
    pub facing: Option<V3>,
    pub across: f64,
    pub along: f64,
    pub depth: f64,
}

/// The oval's frame: where a point sits relative to it.
struct Frame {
    centre: V3,
    facing: V3,
    side: V3,
    ahead: V3,
    across: f64,
    along: f64,
}

impl Frame {
    /// (normalised oval radius, angle) of `p` in the oval's plane.
    fn polar(&self, p: V3) -> (f64, f64) {
        let d = sub(p, self.centre);
        let (u, v) = (
            dot(d, self.side) / self.across,
            dot(d, self.ahead) / self.along,
        );
        ((u * u + v * v).sqrt(), v.atan2(u))
    }

    fn on_oval(&self, angle: f64) -> V3 {
        add(
            self.centre,
            add(
                scale(self.side, self.across * angle.cos()),
                scale(self.ahead, self.along * angle.sin()),
            ),
        )
    }
}

fn key(a: u64, b: u64) -> [u64; 2] {
    [a.min(b), a.max(b)]
}

/// Where the ray from `from` along `dir` meets triangle `t`, as a distance.
fn ray_hit(from: V3, dir: V3, tri: [V3; 3]) -> Option<f64> {
    let (e1, e2) = (sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    let pv = cross(dir, e2);
    let det = dot(e1, pv);
    if det.abs() < 1e-18 {
        return None;
    }
    let tv = sub(from, tri[0]);
    let bu = dot(tv, pv) / det;
    let qv = cross(tv, e1);
    let bv = dot(dir, qv) / det;
    let eps = 1e-9;
    (bu >= -eps && bv >= -eps && bu + bv <= 1.0 + eps).then(|| dot(e2, qv) / det)
}

/// Triangles joining `rim` (outer, angles `phi` from 0 up to below a full
/// turn) to `ring` (inner, evenly spaced by `step` from the same start),
/// taking whichever side comes next round the centre.
fn zip(rim: &[u64], phi: &[f64], ring: &[u64], step: f64) -> Vec<Vec<u64>> {
    let at_ring = |k: usize| step * f64::from(u32::try_from(k).unwrap_or(0));
    let at_rim = |k: usize| phi.get(k).copied().unwrap_or(TAU);
    let (outer, inner) = (rim.len(), ring.len());
    let (mut on_rim, mut on_ring) = (0, 0);
    let mut faces = Vec::with_capacity(outer + inner);
    while on_rim < outer || on_ring < inner {
        if on_ring >= inner || (on_rim < outer && at_rim(on_rim + 1) <= at_ring(on_ring + 1)) {
            faces.push(vec![
                rim[on_rim % outer],
                rim[(on_rim + 1) % outer],
                ring[on_ring % inner],
            ]);
            on_rim += 1;
        } else {
            faces.push(vec![
                rim[on_rim % outer],
                ring[(on_ring + 1) % inner],
                ring[on_ring % inner],
            ]);
            on_ring += 1;
        }
    }
    faces
}

impl Mesh {
    /// The faces the oval covers, grown until their boundary is clear of it.
    fn oval_region(&self, frame: &Frame) -> Result<BTreeSet<u64>, String> {
        let reach = frame.across.max(frame.along);
        let usable = |f: u64| {
            self.face_normal(f)
                .is_some_and(|n| dot(n, frame.facing) > 0.3)
                && self.model.faces[&f].iter().all(|v| {
                    self.model.vertices.get(v).is_some_and(|p| {
                        dot(sub(*p, frame.centre), frame.facing).abs() <= 2.0 * reach
                    })
                })
        };
        let pos = |v: &u64| self.model.vertices.get(v).copied().unwrap_or_default();
        let mut region: BTreeSet<u64> = self
            .model
            .faces
            .iter()
            .filter(|(f, c)| usable(**f) && c.iter().any(|v| frame.polar(pos(v)).0 < 1.0))
            .map(|(f, _)| *f)
            .collect();
        if let Some(nearest) = self.vertex_nearest(frame.centre) {
            region.extend(
                self.model
                    .faces
                    .iter()
                    .filter(|(f, c)| usable(**f) && c.contains(&nearest))
                    .map(|(f, _)| *f),
            );
        }
        let edge_faces = self.edge_faces();
        let mut by_vertex: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for (&f, c) in &self.model.faces {
            for &v in c {
                by_vertex.entry(v).or_default().push(f);
            }
        }
        for _ in 0..32 {
            let mut uses: BTreeMap<[u64; 2], usize> = BTreeMap::new();
            for f in &region {
                let c = &self.model.faces[f];
                for (i, &a) in c.iter().enumerate() {
                    *uses.entry(key(a, c[(i + 1) % c.len()])).or_insert(0) += 1;
                }
            }
            let mut grow = BTreeSet::new();
            for (e, n) in uses {
                if n != 1 {
                    continue;
                }
                let (p, q) = (pos(&e[0]), pos(&e[1]));
                let close = [0.0, 0.25, 0.5, 0.75, 1.0]
                    .iter()
                    .any(|t| frame.polar(add(scale(p, 1.0 - t), scale(q, *t))).0 < 1.12);
                if close {
                    grow.extend(
                        edge_faces
                            .get(&e)
                            .into_iter()
                            .flatten()
                            .filter(|f| !region.contains(f)),
                    );
                    for v in e {
                        if frame.polar(pos(&v)).0 < 1.12 {
                            grow.extend(
                                by_vertex
                                    .get(&v)
                                    .into_iter()
                                    .flatten()
                                    .filter(|f| !region.contains(f)),
                            );
                        }
                    }
                }
            }
            if grow.is_empty() {
                return Ok(region);
            }
            if let Some(bad) = grow.iter().find(|f| !usable(**f)) {
                return Err(format!(
                    "the oval runs onto face {bad}, which does not face the opening's way: make the opening smaller or build the underside first"
                ));
            }
            region.extend(grow);
        }
        Err("the oval region did not settle: the opening is too large for this surface".into())
    }

    /// The region's boundary, followed in its own faces' direction: the way
    /// a face filling the hole must run.
    fn region_rim(&self, region: &BTreeSet<u64>) -> Result<Vec<u64>, String> {
        let mut next: BTreeMap<u64, u64> = BTreeMap::new();
        let mut uses: BTreeMap<[u64; 2], usize> = BTreeMap::new();
        for f in region {
            let c = &self.model.faces[f];
            for (i, &a) in c.iter().enumerate() {
                *uses.entry(key(a, c[(i + 1) % c.len()])).or_insert(0) += 1;
            }
        }
        for f in region {
            let c = &self.model.faces[f];
            for (i, &a) in c.iter().enumerate() {
                let b = c[(i + 1) % c.len()];
                if uses[&key(a, b)] == 1 && next.insert(a, b).is_some() {
                    return Err(
                        "the faces under the oval pinch at a vertex; subdivide there first".into(),
                    );
                }
            }
        }
        let start = *next
            .keys()
            .next()
            .ok_or("the faces under the oval have no edge")?;
        let mut rim = vec![start];
        while let Some(&n) = next.get(rim.last().unwrap_or(&start)) {
            if n == start {
                break;
            }
            if rim.len() > next.len() {
                return Err("the faces under the oval have no single edge loop".into());
            }
            rim.push(n);
        }
        if rim.len() != next.len() {
            return Err(
                "the faces under the oval are not one patch (they have a hole or several edges)"
                    .into(),
            );
        }
        Ok(rim)
    }

    /// Cut a nostril; the inner (floor) faces are selected after.
    ///
    /// # Errors
    /// Sizes that are not positive, no faces round the point face the
    /// opening's way, or the faces under the oval are not a simple patch.
    pub fn nostril_cut(&mut self, cut: Nostril) -> Result<Change, String> {
        if !(cut.across > 0.0 && cut.along > 0.0 && cut.depth > 0.0) {
            return Err("across, along and depth are above zero".into());
        }
        let facing = if let Some(given) = cut.facing {
            unit(given).ok_or("facing has no length")?
        } else {
            let nearest = self.vertex_nearest(cut.centre).ok_or("the mesh is empty")?;
            unit(self.vertex_normal(nearest)).ok_or("no surface normal at the point")?
        };
        let side = unit(cross(facing, [0.0, 0.0, 1.0]))
            .or_else(|| unit(cross(facing, [1.0, 0.0, 0.0])))
            .ok_or("facing has no length")?;
        let ahead = unit(cross(side, facing)).ok_or("facing has no length")?;
        let frame = Frame {
            centre: cut.centre,
            facing,
            side,
            ahead,
            across: cut.across,
            along: cut.along,
        };
        let region = self.oval_region(&frame)?;
        if region.is_empty() {
            return Err(
                "no faces round the point face the opening's way: build the underside first".into(),
            );
        }
        let rim = self.region_rim(&region)?;
        let surface: Vec<[V3; 3]> = region
            .iter()
            .flat_map(|f| {
                let p: Vec<V3> = self.model.faces[f]
                    .iter()
                    .filter_map(|v| self.model.vertices.get(v).copied())
                    .collect();
                (1..p.len().saturating_sub(1))
                    .map(move |k| [p[0], p[k], p[k + 1]])
                    .collect::<Vec<_>>()
            })
            .collect();
        // Angles round the centre, unwrapped in the rim's own direction.
        let raw: Vec<f64> = rim
            .iter()
            .map(|v| frame.polar(self.model.vertices[v]).1)
            .collect();
        let mut turn = 0.0;
        for k in 0..raw.len() {
            let mut d = raw[(k + 1) % raw.len()] - raw[k];
            d -= TAU * (d / TAU).round();
            turn += d;
        }
        let sense = if turn >= 0.0 { 1.0 } else { -1.0 };
        if (turn.abs() - TAU).abs() > 0.5 {
            return Err("the faces under the oval do not go once round it".into());
        }
        // A staircase boundary can step back a little; the zip needs the
        // angles in order, so a step back counts as no step.
        let mut phi = vec![0.0];
        let mut unwrapped = 0.0;
        for k in 1..raw.len() {
            let mut d = sense * (raw[k] - raw[k - 1]);
            d -= TAU * (d / TAU).round();
            unwrapped += d;
            phi.push(f64::max(phi[k - 1], unwrapped.min(TAU)));
        }
        let ring_count = rim.len().clamp(12, 64);
        let step = TAU / f64::from(u32::try_from(ring_count).unwrap_or(12));
        let mut change = self.delete_faces(&region.iter().copied().collect::<Vec<_>>())?;
        let mut ring = Vec::with_capacity(ring_count);
        for j in 0..ring_count {
            let angle = raw[0] + sense * step * f64::from(u32::try_from(j).unwrap_or(0));
            let flat = frame.on_oval(angle);
            let above = add(flat, scale(facing, 4.0 * frame.across.max(frame.along)));
            let drop = surface
                .iter()
                .filter_map(|t| ray_hit(above, scale(facing, -1.0), *t))
                .filter(|d| *d > 0.0)
                .fold(f64::INFINITY, f64::min);
            let at = if drop.is_finite() {
                sub(above, scale(facing, drop))
            } else {
                flat
            };
            let id = self.add_vertex(at);
            change.added_vertices.push(id);
            ring.push(id);
        }
        for face in zip(&rim, &phi, &ring, step) {
            change.added_faces.push(self.push_face(face));
        }
        let lid = self.push_face(ring.clone());
        change.added_faces.push(lid);
        self.selection.mode = Mode::Face;
        self.apply_selection(
            SetOp::Set,
            BTreeSet::new(),
            BTreeSet::new(),
            BTreeSet::from([lid]),
        );
        let lip = 0.3 * cut.across.min(cut.along);
        let inset = self.inset_region(lip)?;
        let pushed = self.extrude_selection(cut.depth, Some(scale(facing, -cut.depth)))?;
        for part in [inset, pushed] {
            change.added_vertices.extend(part.added_vertices);
            change.added_faces.extend(part.added_faces);
            change.removed_faces.extend(part.removed_faces);
            change.removed_vertices.extend(part.removed_vertices);
        }
        Ok(change)
    }
}
