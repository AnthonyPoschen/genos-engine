//! `conform_warp`: bring a whole form to reference outlines by warping every
//! in-scope vertex, never by snapping the silhouette vertices alone.
//!
//! Each round scores every view with `contour_deviation` and pulls each
//! view's silhouette vertices toward the reference outline in that view's
//! plane (depth along the view axis is free), pulls landmark pins toward
//! their targets, holds locked and out-of-scope vertices, and applies the
//! displacement that minimises the bi-Laplacian (bending) energy over the
//! surface, solved by conjugate gradients. The field has no slice, row or
//! axis structure, so it cannot band along mesh rows; a broad pass takes the
//! running median of the gaps and a short-reach detail pass the rest, so a
//! profile bump stays local. A round that makes the worst view worse, or
//! adds more unintended face ripple (band, not form) than the tolerance, is undone and the run
//! stops.

use std::collections::{BTreeMap, BTreeSet};

use crate::contour_deviation::{Deviation, Options};
use crate::shade::Camera;
use crate::vec3::{dot, sub};
use crate::Mesh;

type V3 = [f64; 3];

/// Scales (world units) of the ripple guard: fine enough to see bands, coarse
/// enough not to read a change of shape as ripple.
pub const GUARD_SCALES: [f64; 2] = [0.008, 0.016];

/// Radius over which a round's displacement is smoothed to call it intended:
/// a fitted form or a feature is broader than this, a band is not.
pub const GUARD_SMOOTH: f64 = 0.008;

/// One view to conform to: its camera and the reference outline in `[right, up]`.
#[derive(Clone, Debug)]
pub struct View {
    pub camera: Camera,
    pub radius: f64,
    pub outline: Vec<[f64; 2]>,
    pub options: Options,
}

/// A mesh vertex that must land on `target` (`[right, up]`) in view `view`.
#[derive(Clone, Copy, Debug)]
pub struct Pin {
    pub vertex: u64,
    pub view: usize,
    pub target: [f64; 2],
}

/// How to run.
#[derive(Clone, Debug)]
pub struct Params {
    pub rounds: usize,
    /// Share of each round's gap closed, 0 to 1.
    pub strength: f64,
    /// Stop when every view's p95 (and half its max) is within this, world units.
    pub tolerance: f64,
    /// Held exactly; the bending energy fades the warp out round them.
    pub locked: BTreeSet<u64>,
    /// Vertices the ripple guard watches (the face); `None`: the whole scope.
    pub ripple_scope: Option<BTreeSet<u64>>,
    /// A round is undone if its unintended ripple at 8 and 16 mm (the
    /// surface's ripple over that of the start moved by the round's own
    /// displacement smoothed over `GUARD_SMOOTH`) exceeds this, degrees.
    pub ripple_tolerance: f64,
    /// the outline gaps are averaged over this arc for the broad
    /// pass; the rest is the detail pass.
    pub base_window: f64,
    /// how far a detail correction (a nose, a lip) spreads.
    pub detail_reach: f64,
    /// weight of the outline pull against the bending energy.
    pub pull: f64,
    /// The detail pass's pull as a multiple of `pull`.
    pub detail_pull: f64,
    /// Close only these outline spans (names as `outline_deviation` gives
    /// them); every other scored sample holds its silhouette where it is, so
    /// the warp still moves the whole volume but changes one span's gap.
    /// `None`: every span.
    pub only_spans: Option<BTreeSet<String>>,
}

/// A view's score.
#[derive(Clone, Copy, Debug)]
pub struct ViewScore {
    pub p95: f64,
    pub max: f64,
    pub mean_abs: f64,
}

/// The numbers after a round.
#[derive(Clone, Debug)]
pub struct Round {
    pub views: Vec<ViewScore>,
    /// Mean and max distance of pins from their targets.
    pub pins: Option<[f64; 2]>,
    /// Mean and max ring roughness (degrees) over the scope.
    pub roughness: [f64; 2],
    /// Largest vertex move this round.
    pub moved_max: f64,
    /// Ripple index (worst p95 normal swing over several scales, degrees) over the scope.
    pub ripple: f64,
    /// Ripple this round added beyond what its smoothed (intended) displacement explains.
    pub ripple_excess: f64,
    pub kept: bool,
}

/// The run.
#[derive(Clone, Debug)]
pub struct Report {
    pub before: Round,
    pub rounds: Vec<Round>,
    pub stopped: String,
}

/// A scored outline sample: reference point, mesh edge, outward normal, gap.
type Gap = ([f64; 2], [f64; 2], [f64; 2], f64);

fn f(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

impl Mesh {
    /// One biharmonic round: every view's silhouette vertices are pulled in
    /// that view's plane toward the reference outline (depth free), pins
    /// toward their targets, locked and out-of-scope vertices held, and the
    /// displacement that minimises the bi-Laplacian energy is applied. A broad
    /// pass takes the running median of the outline gaps over `base_window` (a narrow bump drops out
    /// of it); a detail pass takes the rest with a short reach, so a profile bump stays local.
    fn biharmonic_round(
        &mut self,
        views: &[View],
        pins: &[Pin],
        faces: &BTreeSet<u64>,
        scope: &BTreeSet<u64>,
        params: &Params,
        strength: f64,
    ) -> Result<(), String> {
        use crate::biharmonic::{anchor_for, Constraint, Field};
        let ids: Vec<u64> = self.model.vertices.keys().copied().collect();
        let index: BTreeMap<u64, usize> = ids.iter().enumerate().map(|(i, v)| (*v, i)).collect();
        let mut sets: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); ids.len()];
        for face in self.model.faces.values() {
            for (k, a) in face.iter().enumerate() {
                let b = face[(k + 1) % face.len()];
                if let (Some(&i), Some(&j)) = (index.get(a), index.get(&b)) {
                    if i != j {
                        sets[i].insert(j);
                        sets[j].insert(i);
                    }
                }
            }
        }
        let pos: Vec<V3> = ids
            .iter()
            .map(|v| self.model.vertices.get(v).copied().unwrap_or([0.0; 3]))
            .collect();
        let neighbours: Vec<Vec<(usize, f64)>> = sets
            .into_iter()
            .enumerate()
            .map(|(i, s)| {
                let raw: Vec<(usize, f64)> = s
                    .into_iter()
                    .map(|j| {
                        let d = sub(pos[i], pos[j]);
                        (j, 1.0 / dot(d, d).sqrt().max(1e-9))
                    })
                    .collect();
                let total: f64 = raw.iter().map(|(_, w)| w).sum();
                raw.into_iter()
                    .map(|(j, w)| (j, w / total.max(1e-300)))
                    .collect()
            })
            .collect();
        let free: Vec<bool> = ids
            .iter()
            .map(|v| scope.contains(v) && !params.locked.contains(v))
            .collect();
        let (mut total, mut count) = (0.0, 0_usize);
        for (i, nb) in neighbours.iter().enumerate().filter(|(i, _)| free[*i]) {
            for (j, _) in nb {
                let d = sub(pos[i], pos[*j]);
                total += dot(d, d).sqrt();
                count += 1;
            }
        }
        if count == 0 {
            return Ok(());
        }
        let edge = total / f(count);
        let (mut broad, mut detail) = (Vec::new(), Vec::new());
        for view in views {
            let dev = self.contour_deviation(
                &view.camera,
                view.radius,
                &view.outline,
                faces,
                &view.options,
            )?;
            let (right, up, _) = view.camera.axes();
            let flat: Vec<[f64; 2]> = pos
                .iter()
                .map(|p| {
                    let d = sub(*p, view.camera.center);
                    [dot(d, right), dot(d, up)]
                })
                .collect();
            let mut scored: Vec<Gap> = Vec::new();
            let mut k = 0;
            for s in &dev.samples {
                if let Some(t) = s.deviation {
                    let e = dev.mesh_edge.get(k).copied().unwrap_or(s.point);
                    k += 1;
                    if !s.capped {
                        // Outside the targeted spans the silhouette holds.
                        let held = params
                            .only_spans
                            .as_ref()
                            .is_some_and(|only| !only.contains(&s.span));
                        scored.push((s.point, e, s.normal, if held { 0.0 } else { t }));
                    }
                }
            }
            let n = scored.len();
            let step = view.options.step.max(1e-9);
            let half = (0..n)
                .take_while(|j| f(*j) * step < params.base_window * 0.5)
                .count();
            let reach = 1.5 * edge;
            for (i, (point, e, normal, t)) in scored.iter().enumerate() {
                let mut window: Vec<f64> = (0..=(2 * half))
                    .map(|j| scored[(i + n * 2 + j - half) % n].3)
                    .collect();
                window.sort_by(f64::total_cmp);
                let tb = window[half];
                let out =
                    |q: &[f64; 2]| (q[0] - point[0]) * normal[0] + (q[1] - point[1]) * normal[1];
                let near: Vec<usize> = flat
                    .iter()
                    .enumerate()
                    .filter(|(j, q)| free[*j] && (q[0] - e[0]).hypot(q[1] - e[1]) < reach)
                    .map(|(j, _)| j)
                    .collect();
                let Some(top) = near.iter().map(|j| out(&flat[*j])).max_by(f64::total_cmp) else {
                    continue;
                };
                let rim: Vec<usize> = near
                    .into_iter()
                    .filter(|j| out(&flat[*j]) > top - 0.5 * edge)
                    .collect();
                let a: V3 = std::array::from_fn(|c| normal[0] * right[c] + normal[1] * up[c]);
                let w = params.pull / f(rim.len().max(1));
                for vertex in rim {
                    broad.push(Constraint {
                        vertex,
                        a,
                        g: -tb * strength,
                        w,
                    });
                    detail.push(Constraint {
                        vertex,
                        a,
                        g: -(t - tb) * strength,
                        w: w * params.detail_pull,
                    });
                }
            }
        }
        for pin in pins {
            let (Some((rr, ru)), Some(&vertex)) =
                (self.pin_residual(views, pin), index.get(&pin.vertex))
            else {
                continue;
            };
            let (right, up, _) = views[pin.view].camera.axes();
            broad.push(Constraint {
                vertex,
                a: right,
                g: rr * strength,
                w: 4.0,
            });
            broad.push(Constraint {
                vertex,
                a: up,
                g: ru * strength,
                w: 4.0,
            });
        }
        let radius = views.iter().map(|v| v.radius).fold(0.0, f64::max);
        let iterations = 20 * ids.len().max(200);
        let wide = Field {
            neighbours: &neighbours,
            free: &free,
            eps: anchor_for(edge, radius),
        }
        .solve(&broad, iterations.min(6000), 1e-7);
        let near = Field {
            neighbours: &neighbours,
            free: &free,
            eps: anchor_for(edge, params.detail_reach),
        }
        .solve(&detail, iterations.min(3000), 1e-7);
        for (i, id) in ids.iter().enumerate().filter(|(i, _)| free[*i]) {
            if let Some(p) = self.model.vertices.get_mut(id) {
                *p = std::array::from_fn(|c| pos[i][c] + wide[i][c] + near[i][c]);
            }
        }
        Ok(())
    }

    /// Ripple (index at [`GUARD_SCALES`] over `watch`) the surface has beyond
    /// that of `before` moved by the same displacement smoothed over
    /// `radius`: the part of a change that is band, not form. A smooth fit or
    /// a feature broader than `radius` scores about zero however much it
    /// reshapes; bands narrower than it score their full ripple.
    #[must_use]
    pub fn unintended_ripple(
        &self,
        before: &BTreeMap<u64, V3>,
        watch: &BTreeSet<u64>,
        radius: f64,
    ) -> f64 {
        let ids: Vec<u64> = self.model.vertices.keys().copied().collect();
        let index: BTreeMap<u64, usize> = ids.iter().enumerate().map(|(i, v)| (*v, i)).collect();
        let mut around: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); ids.len()];
        for face in self.model.faces.values() {
            for (k, a) in face.iter().enumerate() {
                if let (Some(&i), Some(&j)) = (index.get(a), index.get(&face[(k + 1) % face.len()]))
                {
                    around[i].insert(j);
                    around[j].insert(i);
                }
            }
        }
        let mut disp: Vec<V3> = ids
            .iter()
            .map(|v| {
                before
                    .get(v)
                    .map_or([0.0; 3], |b| sub(self.model.vertices[v], *b))
            })
            .collect();
        let (mut total, mut count) = (0.0, 0_usize);
        for (i, nb) in around.iter().enumerate() {
            for j in nb {
                let d = sub(self.model.vertices[&ids[i]], self.model.vertices[&ids[*j]]);
                total += dot(d, d).sqrt();
                count += 1;
            }
        }
        let edge = if count > 0 { total / f(count) } else { radius };
        let steps = (0..400)
            .take_while(|k| f(*k) * edge * edge < radius * radius)
            .count()
            .max(1);
        for _ in 0..steps {
            disp = around
                .iter()
                .enumerate()
                .map(|(i, nb)| {
                    if nb.is_empty() {
                        return disp[i];
                    }
                    let n = f(nb.len() + 1);
                    std::array::from_fn(|c| {
                        (disp[i][c] + nb.iter().map(|j| disp[*j][c]).sum::<f64>()) / n
                    })
                })
                .collect();
        }
        let mut reference = self.clone();
        for (i, id) in ids.iter().enumerate() {
            if let Some(b) = before.get(id) {
                reference.model.vertices.insert(
                    *id,
                    [b[0] + disp[i][0], b[1] + disp[i][1], b[2] + disp[i][2]],
                );
            }
        }
        (self.ripple(watch, &GUARD_SCALES).index() - reference.ripple(watch, &GUARD_SCALES).index())
            .max(0.0)
    }

    fn conform_scores(
        &self,
        views: &[View],
        faces: &BTreeSet<u64>,
    ) -> Result<(Vec<ViewScore>, Vec<Deviation>), String> {
        let mut scores = Vec::new();
        let mut all = Vec::new();
        for v in views {
            let d = self.contour_deviation(&v.camera, v.radius, &v.outline, faces, &v.options)?;
            scores.push(ViewScore {
                p95: d.p95,
                max: d.max,
                mean_abs: d.mean_abs,
            });
            all.push(d);
        }
        Ok((scores, all))
    }

    fn pin_errors(&self, views: &[View], pins: &[Pin]) -> Option<[f64; 2]> {
        if pins.is_empty() {
            return None;
        }
        let errs: Vec<f64> = pins
            .iter()
            .filter_map(|p| self.pin_residual(views, p).map(|r| r.0.hypot(r.1)))
            .collect();
        let mean = errs.iter().sum::<f64>() / f(errs.len().max(1));
        Some([mean, errs.iter().copied().fold(0.0, f64::max)])
    }

    /// Where the pin's vertex is against its target, in the view's `[right, up]`.
    fn pin_residual(&self, views: &[View], pin: &Pin) -> Option<(f64, f64)> {
        let view = views.get(pin.view)?;
        let (right, up, _) = view.camera.axes();
        let d = sub(*self.model.vertices.get(&pin.vertex)?, view.camera.center);
        Some((pin.target[0] - dot(d, right), pin.target[1] - dot(d, up)))
    }

    fn conform_round_stats(
        &self,
        scope: &BTreeSet<u64>,
        watch: &BTreeSet<u64>,
        views: &[View],
        faces: &BTreeSet<u64>,
        pins: &[Pin],
        moved_max: f64,
    ) -> Result<Round, String> {
        let (scores, _) = self.conform_scores(views, faces)?;
        let rough = self.roughness();
        let values: Vec<f64> = scope.iter().filter_map(|v| rough.get(v).copied()).collect();
        let mean = values.iter().sum::<f64>() / f(values.len().max(1));
        Ok(Round {
            views: scores,
            pins: self.pin_errors(views, pins),
            roughness: [mean, values.iter().copied().fold(0.0, f64::max)],
            moved_max,
            ripple: self.ripple(watch, &GUARD_SCALES).index(),
            ripple_excess: 0.0,
            kept: true,
        })
    }

    /// Conform the in-scope vertices of `faces` to `views` and `pins`.
    ///
    /// # Errors
    /// No views, a view has no outline, or a pin names a missing vertex.
    pub fn conform_warp(
        &mut self,
        views: &[View],
        pins: &[Pin],
        faces: &BTreeSet<u64>,
        params: &Params,
    ) -> Result<Report, String> {
        if views.is_empty() {
            return Err("conform_warp needs at least one view with a reference outline".into());
        }
        let scope: BTreeSet<u64> = faces
            .iter()
            .filter_map(|id| self.model.faces.get(id))
            .flatten()
            .copied()
            .collect();
        for p in pins {
            if !self.model.vertices.contains_key(&p.vertex) {
                return Err(format!("pin vertex {} does not exist", p.vertex));
            }
        }
        let watch: BTreeSet<u64> = params.ripple_scope.as_ref().map_or_else(
            || scope.clone(),
            |w| w.intersection(&scope).copied().collect(),
        );
        let strength = params.strength.clamp(0.0, 1.0);
        let before = self.conform_round_stats(&scope, &watch, views, faces, pins, 0.0)?;
        let worst =
            |r: &Round| r.views.iter().map(|v| v.p95).sum::<f64>() + r.pins.map_or(0.0, |p| p[0]);
        let within = |r: &Round| {
            r.views
                .iter()
                .all(|v| v.p95 <= params.tolerance && v.max <= params.tolerance * 2.0)
                && r.pins.is_none_or(|p| p[1] <= params.tolerance)
        };
        let mut report = Report {
            before: before.clone(),
            rounds: Vec::new(),
            stopped: String::new(),
        };
        let mut last = before;
        if within(&last) {
            report.stopped = "already within tolerance".into();
            return Ok(report);
        }
        for _ in 0..params.rounds.max(1) {
            let saved: BTreeMap<u64, V3> = scope
                .iter()
                .filter_map(|v| self.model.vertices.get(v).map(|p| (*v, *p)))
                .collect();
            self.biharmonic_round(views, pins, faces, &scope, params, strength)?;
            let moved_max = scope
                .iter()
                .filter_map(|v| {
                    self.model.vertices.get(v).map(|p| {
                        let d = sub(*p, saved[v]);
                        dot(d, d).sqrt()
                    })
                })
                .fold(0.0, f64::max);
            let mut round =
                self.conform_round_stats(&scope, &watch, views, faces, pins, moved_max)?;
            round.ripple_excess = self.unintended_ripple(&saved, &watch, GUARD_SMOOTH);
            let ripple_rose = round.ripple_excess > params.ripple_tolerance;
            if worst(&round) > worst(&last) || ripple_rose {
                for (v, p) in &saved {
                    self.model.vertices.insert(*v, *p);
                }
                round.kept = false;
                report.rounds.push(round);
                report.stopped = if ripple_rose {
                    "a round raised the surface ripple: undone, stopped".into()
                } else {
                    "a round made the worst view worse: undone, stopped".into()
                };
                return Ok(report);
            }
            let gain = worst(&last) - worst(&round);
            report.rounds.push(round.clone());
            let done = within(&round);
            let small = gain < 0.01 * worst(&last);
            last = round;
            if done {
                report.stopped = "within tolerance".into();
                return Ok(report);
            }
            if small {
                report.stopped = "no longer improving".into();
                return Ok(report);
            }
        }
        report.stopped = "rounds used up".into();
        Ok(report)
    }
}
