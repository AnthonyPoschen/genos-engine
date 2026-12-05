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
use crate::vec3::{add, cross, dot, length, lerp, scale, sub, V3};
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
    /// Fade the bulge to nothing at the parting line's ends (lip and lid
    /// corners); off for a groove whose sides stay full to its ends (a
    /// philtrum, a panel seam).
    pub taper: bool,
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

/// Depth at `at` blended from points `(place, depth)`, nearest weighing most
/// (inverse square distance): a smooth membrane over an outline.
fn blend(points: &[([f64; 2], f64)], at: [f64; 2]) -> f64 {
    let (mut sum, mut weight) = (0.0, 0.0);
    for (q, d) in points {
        let w = 1.0 / ((q[0] - at[0]).powi(2) + (q[1] - at[1]).powi(2)).max(1e-14);
        sum += w * d;
        weight += w;
    }
    sum / weight.max(1e-300)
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
        // The parting line lies across the opening the outline spans, not on
        // whatever the view ray meets through it (the back of a mouth or a
        // slot): its depth is blended from the outline's, nearest weighing most.
        let parting: Option<(Vec<V3>, f64)> = match &patch.inner {
            Inner::Parting { line, depth } => {
                let rim_flat: Vec<([f64; 2], f64)> = rim
                    .iter()
                    .map(|p| (flat(*p), dot(sub(*p, cam.center), toward)))
                    .collect();
                let pts: Vec<V3> = line
                    .iter()
                    .map(|at| {
                        add(
                            cam.center,
                            add(
                                add(scale(right, at[0]), scale(up, at[1])),
                                scale(toward, blend(&rim_flat, *at)),
                            ),
                        )
                    })
                    .collect();
                Some((pts, *depth))
            }
            Inner::Centre | Inner::Open(_) => None,
        };
        let mut change = Change::default();
        let mut closed = rim.clone();
        closed.push(rim[0]);
        let cut = self.knife(&closed, None)?;
        let cut_in: BTreeSet<u64> = cut.added_vertices.iter().copied().collect();
        change.added_vertices.extend(cut.added_vertices);
        // Clear the faces inside the outline, back to `depth` behind it,
        // measured from the outline's own depth near each face (blended from
        // the rim, nearest weighing most), not from its front-most point:
        // where the surface turns away from the view the far side of the
        // outline lies deeper than `depth` behind the near side.
        let rim_depth: Vec<([f64; 2], f64)> = rim
            .iter()
            .map(|p| (flat(*p), dot(sub(*p, cam.center), toward)))
            .collect();
        let doomed: Vec<u64> = self
            .model
            .faces
            .iter()
            .filter(|(_, c)| {
                let pts: Vec<V3> = c
                    .iter()
                    .filter_map(|v| self.model.vertices.get(v).copied())
                    .collect();
                if pts.is_empty() {
                    return false;
                }
                let n = 1.0 / f64::from(u32::try_from(pts.len()).unwrap_or(1));
                let centre = pts.iter().fold([0.0; 3], |s, p| add(s, scale(*p, n)));
                inside(flat(centre), &patch.outline)
                    && dot(sub(centre, cam.center), toward)
                        >= blend(&rim_depth, flat(centre)) - patch.depth
            })
            .map(|(f, _)| *f)
            .collect();
        // The surface as it was, to lay an opening's rings on:
        // in its own frame, not along the view, which crowds and crosses
        // them where the surface turns away.
        let under: Vec<V3> = doomed
            .iter()
            .filter_map(|f| self.model.faces.get(f))
            .flatten()
            .filter_map(|v| self.model.vertices.get(v).copied())
            .collect();
        let frozen = crate::rings::Surface::around(self, &under, 1e-9);
        let removed = self.delete_faces(&doomed)?;
        change.removed_faces.extend(removed.removed_faces);
        change.removed_vertices.extend(removed.removed_vertices);
        let hole = self.hole_loop_near(&rim, &flat)?;
        let hole = self.merge_crowded_border(&hole, &rim, &flat, &mut change)?;
        let added = self.fill_rings(&hole, patch, parting, &flat, &frozen)?;
        self.split_folded_cut_quads(&cut_in, &mut change);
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
    /// A quad the cut left with one corner nearly on the line between its
    /// neighbours, on a slope where that corner bends past it, folds when
    /// fanned from its first corner; split each such quad on its other
    /// diagonal instead.
    fn split_folded_cut_quads(&mut self, cut_in: &BTreeSet<u64>, change: &mut Change) {
        let folded: Vec<(u64, Vec<u64>)> = self
            .model
            .faces
            .iter()
            .filter(|(_, c)| c.len() == 4 && c.iter().any(|v| cut_in.contains(v)))
            .filter(|(_, c)| {
                let p: Vec<V3> = c
                    .iter()
                    .map(|v| self.model.vertices.get(v).copied().unwrap_or([0.0; 3]))
                    .collect();
                let one = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                let two = cross(sub(p[2], p[0]), sub(p[3], p[0]));
                dot(one, two) < 0.0
            })
            .map(|(f, c)| (*f, c.clone()))
            .collect();
        for (face, c) in folded {
            self.model.faces.remove(&face);
            change.removed_faces.push(face);
            change
                .added_faces
                .push(self.push_face(vec![c[1], c[2], c[3]]));
            change
                .added_faces
                .push(self.push_face(vec![c[1], c[3], c[0]]));
        }
    }

    /// An outline corner the cut put within a fifth of the border's mean
    /// edge of an old vertex leaves a needle edge the strip folds across
    /// where the surface turns away from the view; join each such pair
    /// into the older vertex and trace the hole again.
    fn merge_crowded_border(
        &mut self,
        hole: &[u64],
        rim: &[V3],
        flat: &impl Fn(V3) -> [f64; 2],
        change: &mut Change,
    ) -> Result<Vec<u64>, String> {
        let at = |v: &u64| self.model.vertices.get(v).copied().unwrap_or([0.0; 3]);
        let count = hole.len();
        let gaps: Vec<f64> = (0..count)
            .map(|i| length(sub(at(&hole[i]), at(&hole[(i + 1) % count]))))
            .collect();
        let mean = gaps.iter().sum::<f64>() / f64::from(u32::try_from(count.max(1)).unwrap_or(1));
        let mut root: BTreeMap<u64, u64> = BTreeMap::new();
        for i in 0..count {
            let (a, b) = (hole[i], hole[(i + 1) % count]);
            if gaps[i] < 0.2 * mean
                && !root.contains_key(&a)
                && !root.contains_key(&b)
                && count - root.len() > 3
            {
                let (keep, gone) = if a < b { (a, b) } else { (b, a) };
                root.insert(gone, keep);
            }
        }
        if root.is_empty() {
            return Ok(hole.to_vec());
        }
        let merged = self.merge_into(&root);
        change.removed_faces.extend(merged.removed_faces);
        change.removed_vertices.extend(merged.removed_vertices);
        self.hole_loop_near(rim, flat)
    }

    fn hole_loop_near(
        &self,
        rim: &[V3],
        flat: &impl Fn(V3) -> [f64; 2],
    ) -> Result<Vec<u64>, String> {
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
            target
                .iter()
                .map(|q| (p[0] - q[0]).hypot(p[1] - q[1]))
                .fold(f64::MAX, f64::min)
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
            let score = ring.iter().map(|v| near(*v)).sum::<f64>()
                / f64::from(u32::try_from(ring.len()).unwrap_or(1));
            if best.as_ref().is_none_or(|(s, _)| score < *s) {
                best = Some((score, ring));
            }
        }
        best.map(|(_, r)| r)
            .ok_or_else(|| "no hole outline found after clearing".into())
    }

    /// Fill the hole `border_ids` (boundary vertices in the winding of the
    /// faces beside it) with rings toward the patch's inner shape. The cut
    /// leaves the border unevenly spaced, so the first ring is laid at even
    /// steps along it and joined to the border by a strip of triangles; from
    /// there every ring has the same count, and with a parting line both
    /// sides have one vertex across from each line vertex, so the rings close
    /// onto it as quads.
    fn fill_rings(
        &mut self,
        border_ids: &[u64],
        patch: &OutlinePatch,
        parting: Option<(Vec<V3>, f64)>,
        flat: &impl Fn(V3) -> [f64; 2],
        frozen: &crate::rings::Surface,
    ) -> Result<Change, String> {
        let (_, _, toward) = patch.camera.axes();
        let border: Vec<V3> = border_ids
            .iter()
            .map(|v| self.model.vertices.get(v).copied().unwrap_or([0.0; 3]))
            .collect();
        let ups: Vec<f64> = patch.outline.iter().map(|p| p[1]).collect();
        let height = ups.iter().copied().fold(f64::MIN, f64::max)
            - ups.iter().copied().fold(f64::MAX, f64::min);
        let plan = stations(&border, patch, parting.as_ref(), flat)?;
        let n = patch.rings;
        let last = if matches!(patch.inner, Inner::Open(_)) {
            n
        } else {
            n - 1
        };
        let lift = |t: f64| -> f64 {
            match patch.inner {
                Inner::Parting { .. } => (std::f64::consts::PI * t).sin(),
                Inner::Centre => (std::f64::consts::FRAC_PI_2 * t).sin(),
                Inner::Open(_) => (std::f64::consts::PI * t).sin() * 0.5,
            }
        };
        // The rings lie on a smooth membrane spanning the border (its depth
        // blended from the border's, nearest weighing most), not on straight
        // runs from the border to the line, which fold along the corners of
        // a short wide outline into a tent.
        let (right, up, _) = patch.camera.axes();
        let rim: Vec<([f64; 2], f64)> = border
            .iter()
            .map(|p| (flat(*p), dot(sub(*p, patch.camera.center), toward)))
            .collect();
        let sink = parting.as_ref().map_or(0.0, |(_, d)| *d);
        let membrane = |from: V3, to: V3, t: f64| {
            let (a, b) = (flat(from), flat(to));
            let at = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            let depth = blend(&rim, at) - sink * t * t;
            add(
                patch.camera.center,
                add(
                    add(scale(right, at[0]), scale(up, at[1])),
                    scale(toward, depth),
                ),
            )
        };
        let mut change = Change::default();
        let mut rings: Vec<Vec<u64>> = Vec::new();
        for k in 1..=last {
            let t =
                f64::from(u32::try_from(k).unwrap_or(0)) / f64::from(u32::try_from(n).unwrap_or(1));
            let ring: Vec<u64> = plan
                .stations
                .iter()
                .map(|st| {
                    let p = add(
                        ring_base(st, t, (patch, frozen, toward), &membrane),
                        scale(toward, st.bulge * height * lift(t)),
                    );
                    let id = self.add_vertex(p);
                    change.added_vertices.push(id);
                    id
                })
                .collect();
            rings.push(ring);
        }
        // The border to the first ring, one chain at a time.
        for (chain, steps) in &plan.joins {
            let ids: Vec<u64> = chain.iter().map(|i| border_ids[*i]).collect();
            let fc = fractions(&chain.iter().map(|i| border[*i]).collect::<Vec<_>>());
            let to: Vec<u64> = steps.iter().map(|s| rings[0][*s]).collect();
            let fs = even(to.len());
            for face in zip([&ids, &to], [&fc, &fs], true) {
                change.added_faces.push(self.push_face(face));
            }
        }
        let count = plan.stations.len();
        for pair in rings.windows(2) {
            for i in 0..count {
                let j = (i + 1) % count;
                change
                    .added_faces
                    .push(self.push_face(vec![pair[0][j], pair[0][i], pair[1][i], pair[1][j]]));
            }
        }
        let inner_ring = rings[rings.len() - 1].clone();
        match (&patch.inner, parting) {
            (Inner::Parting { .. }, Some((line, depth))) => {
                let span = plan.span;
                let line_ids: Vec<u64> = (0..=span)
                    .map(|j| match j {
                        0 => inner_ring[0],
                        _ if j == span => inner_ring[span],
                        _ => {
                            let f = f64::from(u32::try_from(j).unwrap_or(0))
                                / f64::from(u32::try_from(span).unwrap_or(1));
                            let id = self.add_vertex(sub(along(&line, f), scale(toward, depth)));
                            change.added_vertices.push(id);
                            id
                        }
                    })
                    .collect();
                self.mark_feature_path(&line_ids);
                // Ring index and line index side by side, in ring order.
                let ring_at = |m: usize| if m <= span { (m, m) } else { (m, 2 * span - m) };
                for m in 0..count {
                    let (_, li) = ring_at(m);
                    let (_, lj) = ring_at((m + 1) % count);
                    let mut quad = vec![
                        inner_ring[(m + 1) % count],
                        inner_ring[m],
                        line_ids[li],
                        line_ids[lj],
                    ];
                    quad.dedup();
                    if quad.first() == quad.last() {
                        quad.pop();
                    }
                    if quad.len() >= 3 {
                        change.added_faces.push(self.push_face(quad));
                    }
                }
            }
            (Inner::Centre, _) => {
                let mean = plan.stations.iter().fold([0.0; 3], |s, st| {
                    add(
                        s,
                        scale(st.to, 1.0 / f64::from(u32::try_from(count).unwrap_or(1))),
                    )
                });
                let centre = self.add_vertex(add(mean, scale(toward, patch.bulge[0] * height)));
                change.added_vertices.push(centre);
                for i in 0..count {
                    let j = (i + 1) % count;
                    change.added_faces.push(self.push_face(vec![
                        inner_ring[j],
                        inner_ring[i],
                        centre,
                    ]));
                }
            }
            (Inner::Parting { .. } | Inner::Open(_), _) => {}
        }
        Ok(change)
    }
}

/// One place round the rings: on the border, where it heads, how much it
/// bulges.
/// Where a station's ring point lies before any bulge: an opening's on the
/// surface as it was, stepped in its own frame and projected back onto it;
/// otherwise on the membrane across the border.
fn ring_base(
    st: &Station,
    t: f64,
    (patch, frozen, toward): (&OutlinePatch, &crate::rings::Surface, V3),
    membrane: &impl Fn(V3, V3, f64) -> V3,
) -> V3 {
    if matches!(patch.inner, Inner::Open(_)) && !frozen.is_empty() {
        frozen.project(add(st.from, scale(sub(st.to, st.from), t)), toward)
    } else {
        membrane(st.from, st.to, t)
    }
}

struct Station {
    from: V3,
    to: V3,
    bulge: f64,
}

/// The rings' stations in ring order; which border vertices (by index, in
/// ring order) join which stations; and, with a parting line, the steps
/// along each side (the corners are stations 0 and `span`).
struct Plan {
    stations: Vec<Station>,
    joins: Vec<(Vec<usize>, Vec<usize>)>,
    span: usize,
}

/// `n` even fractions from 0 to 1, for `n` points.
fn even(n: usize) -> Vec<f64> {
    let last = f64::from(u32::try_from(n.saturating_sub(1).max(1)).unwrap_or(1));
    (0..n)
        .map(|j| f64::from(u32::try_from(j).unwrap_or(0)) / last)
        .collect()
}

fn stations(
    border: &[V3],
    patch: &OutlinePatch,
    parting: Option<&(Vec<V3>, f64)>,
    flat: &impl Fn(V3) -> [f64; 2],
) -> Result<Plan, String> {
    let count = border.len();
    let mean = scale(
        border.iter().fold([0.0; 3], |a, p| add(a, *p)),
        1.0 / f64::from(u32::try_from(count).unwrap_or(1)),
    );
    let Some((line, _)) = parting else {
        let mut closed = border.to_vec();
        closed.push(border[0]);
        let fs = even(count + 1);
        let stations = fs[..count]
            .iter()
            .map(|f| {
                let from = along(&closed, *f);
                let to = match patch.inner {
                    Inner::Open(open) => lerp(from, mean, open),
                    Inner::Centre | Inner::Parting { .. } => mean,
                };
                Station {
                    from,
                    to,
                    bulge: patch.bulge[0],
                }
            })
            .collect();
        let chain: Vec<usize> = (0..count).chain([0]).collect();
        let steps: Vec<usize> = (0..count).chain([0]).collect();
        return Ok(Plan {
            stations,
            joins: vec![(chain, steps)],
            span: 0,
        });
    };
    let nearest = |p: [f64; 2]| {
        (0..count)
            .min_by(|a, b| {
                let (pa, pb) = (flat(border[*a]), flat(border[*b]));
                (pa[0] - p[0])
                    .hypot(pa[1] - p[1])
                    .total_cmp(&(pb[0] - p[0]).hypot(pb[1] - p[1]))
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
    let mean_up = |c: &[usize]| {
        c.iter().map(|i| flat(border[*i])[1]).sum::<f64>()
            / f64::from(u32::try_from(c.len()).unwrap_or(1))
    };
    let (bulge_a, bulge_b) = if mean_up(&a) >= mean_up(&b) {
        (patch.bulge[0], patch.bulge[1])
    } else {
        (patch.bulge[1], patch.bulge[0])
    };
    let span = a.len().max(b.len()) - 1;
    let fs = even(span + 1);
    let (pa, pb): (Vec<V3>, Vec<V3>) = (
        a.iter().map(|i| border[*i]).collect(),
        b.iter().map(|i| border[*i]).collect(),
    );
    // Where the two sides meet the rings would pile onto one point; they
    // head for the line a little in from its ends instead, so the loops
    // wrap round the corner, and the bulge fades to nothing there, so the
    // corners tuck in as lips and lids do.
    let inset = 0.6 / f64::from(u32::try_from(span.max(1)).unwrap_or(1)).max(1.0);
    let on_line = |f: f64| along(line, inset + (1.0 - 2.0 * inset) * f);
    let taper = |f: f64| {
        if patch.taper {
            (std::f64::consts::PI * f).sin().max(0.0).sqrt()
        } else {
            1.0
        }
    };
    let mut stations: Vec<Station> = fs
        .iter()
        .map(|f| Station {
            from: along(&pa, *f),
            to: on_line(*f),
            bulge: bulge_a * taper(*f),
        })
        .collect();
    stations.extend(fs[1..span].iter().map(|f| Station {
        from: along(&pb, *f),
        to: on_line(1.0 - f),
        bulge: bulge_b * taper(*f),
    }));
    let steps_a: Vec<usize> = (0..=span).collect();
    let steps_b: Vec<usize> = (span..2 * span).chain([0]).collect();
    Ok(Plan {
        stations,
        joins: vec![(a, steps_a), (b, steps_b)],
        span,
    })
}
/// Triangles joining a chain (whose own edges already run from one vertex to
/// the next in the chain's order when `along_chain`, else against it) to a
/// line of shared vertices, both from one end to the other at the given arc
/// fractions, advancing whichever is further behind.
fn zip([chain, line]: [&[u64]; 2], [fc, fl]: [&[f64]; 2], along_chain: bool) -> Vec<Vec<u64>> {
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
