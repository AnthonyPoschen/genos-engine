//! Re-blocking a feature from an outline traced in a view: the lips from
//! their vermilion border, an eye from its lid opening, a hatch from its
//! panel outline. The outline (and an optional parting line inside it) is
//! drawn as `[right, up]` offsets in a view, projected onto the surface, cut
//! in, and everything inside it (with any inner pocket behind it) is
//! replaced by rings of quads that follow the outline in toward the parting
//! line, as a modeller lays loops round a mouth or an eye. Sculpting then
//! acts on topology that matches the form.

use std::collections::{BTreeMap, BTreeSet};

use crate::shade::Camera;
use crate::vec3::{add, dot, length, lerp, scale, sub, V3};
use crate::{Change, Mesh};

/// What fills the outline.
#[derive(Clone, Debug)]
pub enum Inner {
    /// Rings close onto this line, drawn as `[right, up]` from one corner to
    /// the other: lips meeting at a parting line, sunk `depth` in.
    Parting { line: Vec<[f64; 2]>, depth: f64 },
    /// Rings close onto the centre: a dome or a boss.
    Centre,
    /// Rings stop at this fraction of the way in and leave a hole: an eye
    /// or a vent opening.
    Open(f64),
}

/// The patch to lay.
#[derive(Clone, Debug)]
pub struct OutlinePatch {
    pub camera: Camera,
    pub outline: Vec<[f64; 2]>,
    pub inner: Inner,
    /// Rings from the outline in, 2 or more.
    pub rings: usize,
    /// How far the rings rise toward the viewer, as a fraction of the
    /// outline's height: one value per side of the parting line (the upper
    /// one first), or the same for both.
    pub bulge: [f64; 2],
    /// How far behind the outline faces are cleared (world units).
    pub depth: f64,
}

fn inside(point: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let mut yes = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > point[1]) != (b[1] > point[1])
            && point[0] < (b[0] - a[0]) * (point[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            yes = !yes;
        }
        j = i;
    }
    yes
}

/// The point `fraction` (0 to 1) of the way along a polyline, by length.
fn along(line: &[V3], fraction: f64) -> V3 {
    let total: f64 = line.windows(2).map(|w| length(sub(w[1], w[0]))).sum();
    let mut left = fraction.clamp(0.0, 1.0) * total;
    for w in line.windows(2) {
        let step = length(sub(w[1], w[0]));
        if left <= step && step > 0.0 {
            return lerp(w[0], w[1], left / step);
        }
        left -= step;
    }
    line.last().copied().unwrap_or([0.0; 3])
}

/// Arc fractions along a chain of points.
fn fractions(chain: &[V3]) -> Vec<f64> {
    let mut run = vec![0.0];
    for w in chain.windows(2) {
        run.push(run.last().copied().unwrap_or(0.0) + length(sub(w[1], w[0])));
    }
    let total = run.last().copied().unwrap_or(0.0).max(1e-12);
    run.into_iter().map(|d| d / total).collect()
}

impl Mesh {
    fn view_point(&self, camera: &Camera, at: [f64; 2]) -> Result<V3, String> {
        let (right, up, toward) = camera.axes();
        let on_plane = add(camera.center, add(scale(right, at[0]), scale(up, at[1])));
        self.cast_toward(on_plane, toward)
            .map(|h| h.point)
            .ok_or_else(|| format!("the outline point {at:?} misses the surface"))
    }

    /// Lay `patch`: cut its outline in, clear inside, fill with rings.
    /// Returns the change; the new faces are selected.
    ///
    /// # Errors
    /// Fewer than three outline points, a point that misses the surface,
    /// fewer than two rings, or no hole outline found after clearing.
    pub fn outline_patch(&mut self, patch: &OutlinePatch) -> Result<Change, String> {
        if patch.outline.len() < 3 {
            return Err("the outline needs at least three points".into());
        }
        if patch.rings < 2 {
            return Err("rings is 2 or more".into());
        }
        let cam = &patch.camera;
        let (right, up, toward) = cam.axes();
        let flat = |p: V3| {
            let d = sub(p, cam.center);
            [dot(d, right), dot(d, up)]
        };
        let rim: Vec<V3> = patch
            .outline
            .iter()
            .map(|at| self.view_point(cam, *at))
            .collect::<Result<_, _>>()?;
        // The parting line, sampled densely before the surface under it goes.
        let parting: Option<(Vec<V3>, f64)> = match &patch.inner {
            Inner::Parting { line, depth } => {
                let pts: Vec<V3> = line.iter().map(|at| self.view_point(cam, *at)).collect::<Result<_, _>>()?;
                Some((pts, *depth))
            }
            Inner::Centre | Inner::Open(_) => None,
        };
        let mut change = Change::default();
        let mut closed = rim.clone();
        closed.push(rim[0]);
        let cut = self.knife(&closed, None)?;
        change.added_vertices.extend(cut.added_vertices);
        // Clear the faces inside the outline, back to `depth` behind it.
        let front = rim.iter().map(|p| dot(sub(*p, cam.center), toward)).fold(f64::MIN, f64::max);
        let doomed: Vec<u64> = self
            .model
            .faces
            .iter()
            .filter(|(_, c)| {
                let pts: Vec<V3> = c.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
                if pts.is_empty() {
                    return false;
                }
                let n = 1.0 / f64::from(u32::try_from(pts.len()).unwrap_or(1));
                let centre = pts.iter().fold([0.0; 3], |s, p| add(s, scale(*p, n)));
                inside(flat(centre), &patch.outline)
                    && dot(sub(centre, cam.center), toward) >= front - patch.depth
            })
            .map(|(f, _)| *f)
            .collect();
        let removed = self.delete_faces(&doomed)?;
        change.removed_faces.extend(removed.removed_faces);
        change.removed_vertices.extend(removed.removed_vertices);
        let hole = self.hole_loop_near(&rim, &flat)?;
        let added = self.fill_rings(&hole, patch, parting, &flat)?;
        change.added_vertices.extend(added.added_vertices);
        change.added_faces.extend(added.added_faces.iter().copied());
        self.selection.mode = crate::select::Mode::Face;
        self.apply_selection(
            crate::select::SetOp::Set,
            BTreeSet::new(),
            BTreeSet::new(),
            added.added_faces.into_iter().collect(),
        );
        Ok(change)
    }

    /// The open boundary loop (in the winding of the faces beside it) whose
    /// vertices lie nearest the projected outline.
    fn hole_loop_near(&self, rim: &[V3], flat: &impl Fn(V3) -> [f64; 2]) -> Result<Vec<u64>, String> {
        let mut directed: BTreeSet<(u64, u64)> = BTreeSet::new();
        for c in self.model.faces.values() {
            for i in 0..c.len() {
                directed.insert((c[i], c[(i + 1) % c.len()]));
            }
        }
        let next: BTreeMap<u64, u64> = directed
            .iter()
            .filter(|(a, b)| !directed.contains(&(*b, *a)))
            .map(|(a, b)| (*a, *b))
            .collect();
        let target: Vec<[f64; 2]> = rim.iter().map(|p| flat(*p)).collect();
        let near = |v: u64| {
            let p = flat(self.model.vertices.get(&v).copied().unwrap_or([0.0; 3]));
            target.iter().map(|q| (p[0] - q[0]).hypot(p[1] - q[1])).fold(f64::MAX, f64::min)
        };
        let mut seen = BTreeSet::new();
        let mut best: Option<(f64, Vec<u64>)> = None;
        for &start in next.keys() {
            if seen.contains(&start) {
                continue;
            }
            let mut ring = vec![start];
            seen.insert(start);
            let mut at = next[&start];
            while at != start && ring.len() <= next.len() {
                if !seen.insert(at) {
                    break;
                }
                ring.push(at);
                at = next.get(&at).copied().unwrap_or(start);
            }
            if ring.len() < 3 {
                continue;
            }
            let score = ring.iter().map(|v| near(*v)).sum::<f64>() / f64::from(u32::try_from(ring.len()).unwrap_or(1));
            if best.as_ref().is_none_or(|(s, _)| score < *s) {
                best = Some((score, ring));
            }
        }
        best.map(|(_, r)| r).ok_or_else(|| "no hole outline found after clearing".into())
    }

    /// Fill the hole `border_ids` (boundary vertices in the winding of the faces
    /// beside it) with rings toward the patch's inner shape.
    fn fill_rings(
        &mut self,
        border_ids: &[u64],
        patch: &OutlinePatch,
        parting: Option<(Vec<V3>, f64)>,
        flat: &impl Fn(V3) -> [f64; 2],
    ) -> Result<Change, String> {
        let (_, _, toward) = patch.camera.axes();
        let count = border_ids.len();
        let border: Vec<V3> = border_ids.iter().map(|v| self.model.vertices.get(v).copied().unwrap_or([0.0; 3])).collect();
        let ups: Vec<f64> = patch.outline.iter().map(|p| p[1]).collect();
        let height = ups.iter().copied().fold(f64::MIN, f64::max) - ups.iter().copied().fold(f64::MAX, f64::min);
        let Heads { target, side, chains } = heads(&border, patch, parting.as_ref(), flat)?;
        let n = patch.rings;
        let open = matches!(patch.inner, Inner::Open(_));
        let last = if open { n } else { n - 1 };
        let lift = |k: usize| -> f64 {
            let f = f64::from(u32::try_from(k).unwrap_or(0));
            let all = f64::from(u32::try_from(last.max(1)).unwrap_or(1));
            match patch.inner {
                Inner::Parting { .. } => (std::f64::consts::PI * 0.8 * f / all).sin().max(0.0).powf(0.7),
                Inner::Centre => (std::f64::consts::FRAC_PI_2 * f / f64::from(u32::try_from(n).unwrap_or(1))).sin(),
                Inner::Open(_) => (std::f64::consts::PI * f / all).sin() * 0.5,
            }
        };
        let mut change = Change::default();
        let mut rings: Vec<Vec<u64>> = vec![border_ids.to_vec()];
        for k in 1..=last {
            let t = f64::from(u32::try_from(k).unwrap_or(0)) / f64::from(u32::try_from(n).unwrap_or(1));
            let ring: Vec<u64> = (0..count)
                .map(|i| {
                    let p = add(lerp(border[i], target[i], t), scale(toward, side[i] * height * lift(k)));
                    let id = self.add_vertex(p);
                    change.added_vertices.push(id);
                    id
                })
                .collect();
            rings.push(ring);
        }
        for k in 0..last {
            for i in 0..count {
                let j = (i + 1) % count;
                let quad = vec![rings[k][j], rings[k][i], rings[k + 1][i], rings[k + 1][j]];
                change.added_faces.push(self.push_face(quad));
            }
        }
        let inner_ring = rings[last].clone();
        let centre = add(target[0], scale(toward, patch.bulge[0] * height));
        self.close_inner(&inner_ring, &patch.inner, parting.zip(chains), [centre, toward], &mut change);
        Ok(change)
    }

    /// Close the innermost ring: zip it to a sunk parting line, fan it to a
    /// centre, or leave it open.
    fn close_inner(
        &mut self,
        inner_ring: &[u64],
        inner: &Inner,
        split: Option<Split>,
        [centre, toward]: [V3; 2],
        change: &mut Change,
    ) {
        match (inner, split) {
            (Inner::Parting { .. }, Some(((line, depth), (a, b)))) => {
                let span = a.len().max(b.len()) - 1;
                // The line's ends are the corners where the rings meet.
                let (first, end) = (inner_ring[a[0]], inner_ring[a[a.len() - 1]]);
                let line_ids: Vec<u64> = (0..=span)
                    .map(|j| {
                        if j == 0 {
                            return first;
                        }
                        if j == span {
                            return end;
                        }
                        let f = f64::from(u32::try_from(j).unwrap_or(0)) / f64::from(u32::try_from(span).unwrap_or(1));
                        let p = sub(along(&line, f), scale(toward, depth));
                        let id = self.add_vertex(p);
                        change.added_vertices.push(id);
                        id
                    })
                    .collect();
                let upper: Vec<u64> = a.iter().map(|i| inner_ring[*i]).collect();
                let lower: Vec<u64> = b.iter().rev().map(|i| inner_ring[*i]).collect();
                for face in self.zip(&upper, &line_ids, true).into_iter().chain(self.zip(&lower, &line_ids, false)) {
                    change.added_faces.push(self.push_face(face));
                }
            }
            (Inner::Centre, _) => {
                let centre = self.add_vertex(centre);
                change.added_vertices.push(centre);
                for i in 0..inner_ring.len() {
                    let j = (i + 1) % inner_ring.len();
                    change.added_faces.push(self.push_face(vec![inner_ring[j], inner_ring[i], centre]));
                }
            }
            (Inner::Parting { .. } | Inner::Open(_), _) => {}
        }
    }

    /// Triangles joining a chain (whose own edges already run from one
    /// vertex to the next in `chain`'s order when `along_chain`, else
    /// against it) to a line of shared vertices, both from one end to the
    /// other, advancing whichever is further behind.
    fn zip(&self, chain: &[u64], line: &[u64], along_chain: bool) -> Vec<Vec<u64>> {
        let at = |v: u64| self.model.vertices.get(&v).copied().unwrap_or([0.0; 3]);
        let fc = fractions(&chain.iter().map(|v| at(*v)).collect::<Vec<_>>());
        let fl = fractions(&line.iter().map(|v| at(*v)).collect::<Vec<_>>());
        let (mut i, mut j) = (0, 0);
        let mut out = Vec::new();
        while i + 1 < chain.len() || j + 1 < line.len() {
            let step_chain = j + 1 >= line.len() || (i + 1 < chain.len() && fc[i + 1] <= fl[j + 1]);
            if step_chain {
                out.push(if along_chain {
                    vec![chain[i + 1], chain[i], line[j]]
                } else {
                    vec![chain[i], chain[i + 1], line[j]]
                });
                i += 1;
            } else {
                out.push(if along_chain {
                    vec![line[j], line[j + 1], chain[i]]
                } else {
                    vec![line[j + 1], line[j], chain[i]]
                });
                j += 1;
            }
        }
        // Where the chain and the line share an end, the step there makes a
        // triangle with a repeated corner: drop it.
        out.retain(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]);
        out
    }
}

/// The parting line (points, depth) and the border split into its two chains.
type Split = ((Vec<V3>, f64), (Vec<usize>, Vec<usize>));

/// Where each border vertex's rings head and how much that side bulges;
/// with a parting line, the border split into its two chains.
struct Heads {
    target: Vec<V3>,
    side: Vec<f64>,
    chains: Option<(Vec<usize>, Vec<usize>)>,
}

fn heads(border: &[V3], patch: &OutlinePatch, parting: Option<&(Vec<V3>, f64)>, flat: &impl Fn(V3) -> [f64; 2]) -> Result<Heads, String> {
let count = border.len();
    let mean = scale(border.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / f64::from(u32::try_from(count).unwrap_or(1)));
    // Per border vertex: where its rings head, and which side it is on.
    let mut target = vec![mean; count];
    let mut side = vec![0.0_f64; count];
    let mut chains: Option<(Vec<usize>, Vec<usize>)> = None;
    if let Some((line, _)) = parting {
        let nearest = |p: [f64; 2]| {
            (0..count)
                .min_by(|a, b| {
                    let (pa, pb) = (flat(border[*a]), flat(border[*b]));
                    (pa[0] - p[0]).hypot(pa[1] - p[1]).total_cmp(&(pb[0] - p[0]).hypot(pb[1] - p[1]))
                })
                .unwrap_or(0)
        };
        let (start, end) = (nearest(flat(line[0])), nearest(flat(line[line.len() - 1])));
        if start == end {
            return Err("the parting line's ends meet the outline at one point".into());
        }
        let walk = |from: usize, to: usize| {
            let mut out = vec![from];
            let mut i = from;
            while i != to {
                i = (i + 1) % count;
                out.push(i);
            }
            out
        };
        let (a, b) = (walk(start, end), walk(end, start));
        let mean_up = |c: &[usize]| c.iter().map(|i| flat(border[*i])[1]).sum::<f64>() / f64::from(u32::try_from(c.len()).unwrap_or(1));
        let a_upper = mean_up(&a) >= mean_up(&b);
        for (chain, forward, upper) in [(&a, true, a_upper), (&b, false, !a_upper)] {
            let pts: Vec<V3> = chain.iter().map(|i| border[*i]).collect();
            for (i, f) in chain.iter().zip(fractions(&pts)) {
                target[*i] = along(line, if forward { f } else { 1.0 - f });
                side[*i] = if upper { patch.bulge[0] } else { patch.bulge[1] };
            }
        }
        for i in [start, end] {
            side[i] = f64::midpoint(patch.bulge[0], patch.bulge[1]);
        }
        chains = Some((a, b));
    } else {
        for i in 0..count {
            side[i] = patch.bulge[0];
            if let Inner::Open(f) = patch.inner {
                target[i] = lerp(border[i], mean, f);
            }
        }
    }
    Ok(Heads { target, side, chains })
}
