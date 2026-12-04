//! `conform_warp`: bring a whole form to reference outlines by warping every
//! in-scope vertex, never by snapping the silhouette vertices alone.
//!
//! Each round scores every view with `contour_deviation`, turns the outline
//! gaps into a smooth map per slice of the view (the mesh's two edges in a
//! row go to the reference's two edges: a scale about the row's centre and a
//! shift, blended smoothly between rows, and the same for columns), and moves
//! all vertices through that map, so a point inside the form keeps its
//! proportional place and a curved surface stays curved. The depth along a
//! view's axis is untouched by that view, so front and side warps compose.
//! Locked vertices stay put and the warp fades out round them; landmark pins
//! (a mesh vertex to a place on the reference) add a smooth pull. A round that
//! makes the worst view worse is undone and the run stops.

use std::collections::{BTreeMap, BTreeSet};

use crate::contour_deviation::{Deviation, Options};
use crate::shade::Camera;
use crate::vec3::{dot, sub};
use crate::Mesh;

type V3 = [f64; 3];

/// Scales (world units) of the ripple guard: fine enough to see bands, coarse
/// enough not to read a change of shape as ripple.
pub const GUARD_SCALES: [f64; 2] = [0.008, 0.016];

/// One view to conform to: its camera and the reference outline in `[right, up]`.
#[derive(Clone, Debug)]
pub struct View {
    pub camera: Camera,
    pub radius: f64,
    pub outline: Vec<[f64; 2]>,
    pub options: Options,
    /// Also correct the form's height and depth in the view plane (columns).
    pub vertical: bool,
    /// `None`: the fine part of the map applies everywhere. `Some`: it applies
    /// only inside these spans, within each span's lateral window, so a profile
    /// feature is not smeared across the width; a span with no width is not
    /// applied and the report says so.
    pub features: Option<Vec<Feature>>,
}

/// A named run of rows of a view whose fine correction (a brow, nose, lip or
/// chin bump) applies only within `half_width` of the view's axis.
#[derive(Clone, Debug)]
pub struct Feature {
    pub name: String,
    /// `[low, high]` along the slice axis, in the view's up units.
    pub rows: [f64; 2],
    /// Half the lateral width, from front landmarks or given; `None`: not applied.
    pub half_width: Option<f64>,
    /// Distance over which the span fades in along the rows.
    pub feather: f64,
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
    /// Slice height in view units.
    pub slice: f64,
    /// Blend width in slices.
    pub smooth: f64,
    pub locked: BTreeSet<u64>,
    /// Distance over which the warp fades in from a locked vertex.
    pub lock_falloff: f64,
    /// Distance over which a pin's pull fades out.
    pub pin_radius: f64,
    /// Passes that smooth each view's displacement field over the mesh.
    pub regularise: usize,
    /// Vertices the ripple guard watches (the face); `None`: the whole scope.
    pub ripple_scope: Option<BTreeSet<u64>>,
    /// A round is undone if it raises the ripple at 8 and 16 mm by more than this, degrees.
    pub ripple_tolerance: f64,
    pub mode: Mode,
    /// Biharmonic: the outline gaps are averaged over this arc for the broad
    /// pass; the rest is the detail pass.
    pub base_window: f64,
    /// Biharmonic: how far a detail correction (a nose, a lip) spreads.
    pub detail_reach: f64,
    /// Biharmonic: weight of the outline pull against the bending energy.
    pub pull: f64,
}

/// How a round turns outline gaps into vertex moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Bi-Laplacian energy over the surface with the silhouette vertices
    /// pulled in each view plane, pins pulled, locked vertices held.
    Biharmonic,
    /// Per-slice scale and shift maps (superseded; bands along the rows).
    Slice,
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
    pub kept: bool,
}

/// The run.
#[derive(Clone, Debug)]
pub struct Report {
    pub before: Round,
    pub rounds: Vec<Round>,
    pub stopped: String,
    /// Spans left unapplied and the largest fine correction not applied, world units.
    pub notes: Vec<String>,
    pub unapplied: f64,
}

fn f(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// A smooth per-slice map `x -> a x + b` along one axis, over the other.
struct SliceMap {
    start: f64,
    step: f64,
    /// The smooth base map and the finer detail on top of it.
    a: Vec<f64>,
    b: Vec<f64>,
    a_detail: Vec<f64>,
    b_detail: Vec<f64>,
}

impl SliceMap {
    /// `(scale, shift)` of the base and of the detail at `along`.
    fn at(&self, along: f64) -> ((f64, f64), (f64, f64)) {
        let x = ((along - self.start) / self.step - 0.5).clamp(0.0, f(self.a.len().saturating_sub(1)));
        let lo = (0..self.a.len()).rev().find(|i| f(*i) <= x).unwrap_or(0);
        let hi = (lo + 1).min(self.a.len() - 1);
        let t = x - f(lo);
        let lerp = |v: &[f64]| v[lo] * (1.0 - t) + v[hi] * t;
        ((lerp(&self.a), lerp(&self.b)), (lerp(&self.a_detail), lerp(&self.b_detail)))
    }
}

/// The map that sends the mesh's two edges in each slice to the reference's.
/// `across` is 0 to map right by up-slices, 1 to map up by right-slices.
fn slice_map(dev: &Deviation, across: usize, slice: f64, smooth: f64) -> Option<SliceMap> {
    let along = 1 - across;
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for s in &dev.samples {
        lo = lo.min(s.point[along]);
        hi = hi.max(s.point[along]);
    }
    let bins = (floor_index((hi - lo) / slice, 4096) + 1).max(2);
    // (reference high, mesh high, count) and the same for the low edge.
    let mut high = vec![(0.0, 0.0, 0.0); bins];
    let mut low = vec![(0.0, 0.0, 0.0); bins];
    for s in &dev.samples {
        let (Some(d), false) = (s.deviation, s.capped) else { continue };
        let n = s.normal[across];
        if n.abs() < 0.7 {
            continue;
        }
        let bin = floor_index((s.point[along] - lo) / slice, bins);
        let mesh = s.point[across] + d / n;
        let side = if n > 0.0 { &mut high[bin] } else { &mut low[bin] };
        *side = (side.0 + s.point[across], side.1 + mesh, side.2 + 1.0);
    }
    let mut raw = vec![(1.0, 0.0, 0.0); bins];
    for i in 0..bins {
        let ((rh, mh, nh), (rl, ml, nl)) = (high[i], low[i]);
        if nh > 0.0 && nl > 0.0 {
            let (rh, mh, rl, ml) = (rh / nh, mh / nh, rl / nl, ml / nl);
            if (mh - ml).abs() > 1e-6 {
                let a = ((rh - rl) / (mh - ml)).clamp(0.5, 2.0);
                raw[i] = (a, rh - a * mh, 1.0);
            }
        }
    }
    if raw.iter().all(|r| r.2 == 0.0) {
        return None;
    }
    // Whittaker smoother: fit a(u) and b(u) to the raw per-slice values with a
    // second-difference (curvature) penalty, so noisy slice edges cannot leave
    // row-to-row steps that show as bands. Slices with no data lean on identity.
    let lambda = smooth.powi(4).max(1e-6);
    let weights: Vec<f64> = raw.iter().map(|r| if r.2 > 0.0 { 1.0 } else { 0.02 }).collect();
    let scale_raw: Vec<f64> = raw.iter().map(|r| if r.2 > 0.0 { r.0 } else { 1.0 }).collect();
    let shift_raw: Vec<f64> = raw.iter().map(|r| if r.2 > 0.0 { r.1 } else { 0.0 }).collect();
    let stiff = (6.0 * smooth).powi(4);
    let (a, b) = (whittaker(&scale_raw, &weights, stiff), whittaker(&shift_raw, &weights, stiff));
    let (fine_a, fine_b) = (whittaker(&scale_raw, &weights, lambda), whittaker(&shift_raw, &weights, lambda));
    let a_detail = fine_a.iter().zip(&a).map(|(x, y)| x - y).collect();
    let b_detail = fine_b.iter().zip(&b).map(|(x, y)| x - y).collect();
    Some(SliceMap { start: lo, step: slice, a, b, a_detail, b_detail })
}

/// The weight of the fine correction at a row `height` and lateral offset `depth`.
fn feature_window(list: &[Feature], height: f64, depth: f64) -> f64 {
    list.iter()
        .filter_map(|f| {
            let half = f.half_width?;
            let feather = f.feather.max(1e-9);
            let rows = smoothstep((height - f.rows[0] + feather) / feather) * smoothstep((f.rows[1] + feather - height) / feather);
            let across = smoothstep(((depth.abs() - 0.6 * half) / (0.8 * half).max(1e-9)).clamp(0.0, 1.0));
            Some(rows * (1.0 - across))
        })
        .fold(0.0, f64::max)
}

/// 0 at a locked vertex, rising smoothly to 1 at `falloff` away.
fn lock_fade(locked: &[V3], at: V3, falloff: f64) -> f64 {
    if locked.is_empty() {
        return 1.0;
    }
    let near = locked.iter().map(|l| sub(at, *l)).map(|e| dot(e, e).sqrt()).fold(f64::MAX, f64::min);
    smoothstep(near / falloff.max(1e-9))
}

/// The largest index below `limit` that is not above `x`.
fn floor_index(x: f64, limit: usize) -> usize {
    (0..limit).rev().find(|i| f(*i) <= x).unwrap_or(0)
}

/// Minimise `sum w (z - y)^2 + lambda sum (second difference of z)^2`.
fn whittaker(target: &[f64], weight: &[f64], lambda: f64) -> Vec<f64> {
    let count = target.len();
    let mut system = vec![vec![0.0; count + 1]; count];
    for i in 0..count {
        system[i][i] += weight[i];
        system[i][count] += weight[i] * target[i];
    }
    for i in 0..count.saturating_sub(2) {
        let stencil = [(i, 1.0), (i + 1, -2.0), (i + 2, 1.0)];
        for (row, c_row) in stencil {
            for (col, c_col) in stencil {
                system[row][col] += lambda * c_row * c_col;
            }
        }
    }
    for col in 0..count {
        let pivot = system[col][col];
        if pivot.abs() < 1e-12 {
            continue;
        }
        for row in col + 1..count {
            let ratio = system[row][col] / pivot;
            if ratio != 0.0 {
                for k in col..=count {
                    let above = system[col][k];
                    system[row][k] -= ratio * above;
                }
            }
        }
    }
    let mut out = vec![0.0; count];
    for row in (0..count).rev() {
        let tail: f64 = (row + 1..count).map(|k| system[row][k] * out[k]).sum();
        out[row] = if system[row][row].abs() < 1e-12 { target[row] } else { (system[row][count] - tail) / system[row][row] };
    }
    out
}

fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Mesh {
    /// Move `scope` through one view's slice maps, as the mesh now stands.
    fn warp_view(&mut self, view: &View, faces: &BTreeSet<u64>, scope: &BTreeSet<u64>, params: &Params, locked: &[V3], strength: f64) -> Result<f64, String> {
        let mut unapplied = 0.0_f64;
        let dev = self.contour_deviation(&view.camera, view.radius, &view.outline, faces, &view.options)?;
        let (right, up, toward) = view.camera.axes();
        let rows = slice_map(&dev, 0, params.slice, params.smooth);
        let cols = if view.vertical { slice_map(&dev, 1, params.slice, params.smooth) } else { None };
        let now: BTreeMap<u64, V3> = scope.iter().filter_map(|id| self.model.vertices.get(id).map(|p| (*id, *p))).collect();
        let mut step: BTreeMap<u64, V3> = BTreeMap::new();
        let mut lock_weights: BTreeMap<u64, f64> = BTreeMap::new();
        for (id, at) in &now {
            let offset = sub(*at, view.camera.center);
            let (across, height) = (dot(offset, right), dot(offset, up));
            let depth = dot(offset, toward);
            let window = view.features.as_ref().map_or(1.0, |list| feature_window(list, height, depth));
            if window < 1e-6 {
                if let Some(map) = rows.as_ref() {
                    let (_, (scale_d, shift_d)) = map.at(height);
                    unapplied = unapplied.max(((scale_d * across) + shift_d).abs());
                }
            }
            let along_right = rows.as_ref().map_or(0.0, |map| {
                let ((scale, shift), (scale_d, shift_d)) = map.at(height);
                (scale + window * scale_d - 1.0) * across + shift + window * shift_d
            });
            let along_up = cols.as_ref().map_or(0.0, |map| {
                let ((scale, shift), (scale_d, shift_d)) = map.at(across);
                let cols_window = if view.features.is_some() { 0.0 } else { 1.0 };
                (scale + cols_window * scale_d - 1.0) * height + shift + cols_window * shift_d
            });
            step.insert(*id, std::array::from_fn(|k| strength * (right[k] * along_right + up[k] * along_up)));
            lock_weights.insert(*id, lock_fade(locked, *at, params.lock_falloff));
        }
        // Regularise: smooth the displacement field over the mesh, so no ripple
        // finer than the rings survives, then fade it out round locked vertices.
        let mut around: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for corners in faces.iter().filter_map(|id| self.model.faces.get(id)) {
            for (i, a) in corners.iter().enumerate() {
                around.entry(*a).or_default().push(corners[(i + 1) % corners.len()]);
                around.entry(corners[(i + 1) % corners.len()]).or_default().push(*a);
            }
        }
        for _ in 0..params.regularise {
            let next: BTreeMap<u64, V3> = step
                .iter()
                .map(|(id, d)| {
                    let near: Vec<&V3> = around.get(id).map_or_else(Vec::new, |n| n.iter().filter_map(|j| step.get(j)).collect());
                    if near.is_empty() {
                        return (*id, *d);
                    }
                    let n = f(near.len());
                    (*id, std::array::from_fn(|k| 0.5 * d[k] + 0.5 * near.iter().map(|p| p[k]).sum::<f64>() / n))
                })
                .collect();
            step = next;
        }
        for (id, at) in &now {
            let (d, fade) = (step[id], lock_weights[id]);
            if let Some(p) = self.model.vertices.get_mut(id) {
                *p = [at[0] + d[0] * fade, at[1] + d[1] * fade, at[2] + d[2] * fade];
            }
        }
        Ok(unapplied)
    }

    /// One biharmonic round: every view's silhouette vertices are pulled in
    /// that view's plane toward the reference outline (depth free), pins
    /// toward their targets, locked and out-of-scope vertices held, and the
    /// displacement that minimises the bi-Laplacian energy is applied. A broad
    /// pass takes the running median of the outline gaps over `base_window` (a narrow bump drops out of it); a detail pass
    /// takes the rest with a short reach, so a profile bump stays local.
    fn biharmonic_round(&mut self, views: &[View], pins: &[Pin], faces: &BTreeSet<u64>, scope: &BTreeSet<u64>, params: &Params, strength: f64) -> Result<(), String> {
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
        let neighbours: Vec<Vec<usize>> = sets.into_iter().map(|s| s.into_iter().collect()).collect();
        let free: Vec<bool> = ids.iter().map(|v| scope.contains(v) && !params.locked.contains(v)).collect();
        let pos: Vec<V3> = ids.iter().map(|v| self.model.vertices.get(v).copied().unwrap_or([0.0; 3])).collect();
        let (mut total, mut count) = (0.0, 0_usize);
        for (i, nb) in neighbours.iter().enumerate().filter(|(i, _)| free[*i]) {
            for j in nb {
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
            let dev = self.contour_deviation(&view.camera, view.radius, &view.outline, faces, &view.options)?;
            let (right, up, _) = view.camera.axes();
            let flat: Vec<[f64; 2]> = pos.iter().map(|p| { let d = sub(*p, view.camera.center); [dot(d, right), dot(d, up)] }).collect();
            let mut scored: Vec<([f64; 2], [f64; 2], [f64; 2], f64)> = Vec::new();
            let mut k = 0;
            for s in &dev.samples {
                if let Some(t) = s.deviation {
                    let e = dev.mesh_edge.get(k).copied().unwrap_or(s.point);
                    k += 1;
                    if !s.capped {
                        scored.push((s.point, e, s.normal, t));
                    }
                }
            }
            let n = scored.len();
            let step = view.options.step.max(1e-9);
            let half = (0..n).take_while(|j| f(*j) * step < params.base_window * 0.5).count();
            let reach = 1.5 * edge;
            for (i, (point, e, normal, t)) in scored.iter().enumerate() {
                let mut window: Vec<f64> = (0..=(2 * half)).map(|j| scored[(i + n * 2 + j - half) % n].3).collect();
                window.sort_by(f64::total_cmp);
                let tb = window[half];
                let out = |q: &[f64; 2]| (q[0] - point[0]) * normal[0] + (q[1] - point[1]) * normal[1];
                let near: Vec<usize> = flat.iter().enumerate().filter(|(j, q)| free[*j] && (q[0] - e[0]).hypot(q[1] - e[1]) < reach).map(|(j, _)| j).collect();
                let Some(top) = near.iter().map(|j| out(&flat[*j])).max_by(f64::total_cmp) else { continue };
                let rim: Vec<usize> = near.into_iter().filter(|j| out(&flat[*j]) > top - 0.5 * edge).collect();
                let a: V3 = std::array::from_fn(|c| normal[0] * right[c] + normal[1] * up[c]);
                let w = params.pull / f(rim.len().max(1));
                for vertex in rim {
                    broad.push(Constraint { vertex, a, g: -tb * strength, w });
                    detail.push(Constraint { vertex, a, g: -(t - tb) * strength, w });
                }
            }
        }
        for pin in pins {
            let (Some((rr, ru)), Some(&vertex)) = (self.pin_residual(views, pin), index.get(&pin.vertex)) else { continue };
            let (right, up, _) = views[pin.view].camera.axes();
            broad.push(Constraint { vertex, a: right, g: rr * strength, w: 4.0 });
            broad.push(Constraint { vertex, a: up, g: ru * strength, w: 4.0 });
        }
        let radius = views.iter().map(|v| v.radius).fold(0.0, f64::max);
        let iterations = 20 * ids.len().max(200);
        let wide = Field { neighbours: &neighbours, free: &free, eps: anchor_for(edge, radius) }.solve(&broad, iterations.min(6000), 1e-7);
        let near = Field { neighbours: &neighbours, free: &free, eps: anchor_for(edge, params.detail_reach) }.solve(&detail, iterations.min(3000), 1e-7);
        for (i, id) in ids.iter().enumerate().filter(|(i, _)| free[*i]) {
            if let Some(p) = self.model.vertices.get_mut(id) {
                *p = std::array::from_fn(|c| pos[i][c] + wide[i][c] + near[i][c]);
            }
        }
        Ok(())
    }

    fn conform_scores(&self, views: &[View], faces: &BTreeSet<u64>) -> Result<(Vec<ViewScore>, Vec<Deviation>), String> {
        let mut scores = Vec::new();
        let mut all = Vec::new();
        for v in views {
            let d = self.contour_deviation(&v.camera, v.radius, &v.outline, faces, &v.options)?;
            scores.push(ViewScore { p95: d.p95, max: d.max, mean_abs: d.mean_abs });
            all.push(d);
        }
        Ok((scores, all))
    }

    fn pin_errors(&self, views: &[View], pins: &[Pin]) -> Option<[f64; 2]> {
        if pins.is_empty() {
            return None;
        }
        let errs: Vec<f64> = pins.iter().filter_map(|p| self.pin_residual(views, p).map(|r| r.0.hypot(r.1))).collect();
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

    fn conform_round_stats(&self, scope: &BTreeSet<u64>, watch: &BTreeSet<u64>, views: &[View], faces: &BTreeSet<u64>, pins: &[Pin], moved_max: f64) -> Result<Round, String> {
        let (scores, _) = self.conform_scores(views, faces)?;
        let rough = self.roughness();
        let values: Vec<f64> = scope.iter().filter_map(|v| rough.get(v).copied()).collect();
        let mean = values.iter().sum::<f64>() / f(values.len().max(1));
        Ok(Round { views: scores, pins: self.pin_errors(views, pins), roughness: [mean, values.iter().copied().fold(0.0, f64::max)], moved_max, ripple: self.ripple(watch, &GUARD_SCALES).index(), kept: true })
    }

    /// Conform the in-scope vertices of `faces` to `views` and `pins`.
    ///
    /// # Errors
    /// No views, a view has no outline, or a pin names a missing vertex.
    pub fn conform_warp(&mut self, views: &[View], pins: &[Pin], faces: &BTreeSet<u64>, params: &Params) -> Result<Report, String> {
        if views.is_empty() {
            return Err("conform_warp needs at least one view with a reference outline".into());
        }
        let scope: BTreeSet<u64> = faces.iter().filter_map(|id| self.model.faces.get(id)).flatten().copied().collect();
        for p in pins {
            if !self.model.vertices.contains_key(&p.vertex) {
                return Err(format!("pin vertex {} does not exist", p.vertex));
            }
        }
        let watch: BTreeSet<u64> = params.ripple_scope.as_ref().map_or_else(|| scope.clone(), |w| w.intersection(&scope).copied().collect());
        let strength = params.strength.clamp(0.0, 1.0);
        let before = self.conform_round_stats(&scope, &watch, views, faces, pins, 0.0)?;
        let worst = |r: &Round| r.views.iter().map(|v| v.p95).sum::<f64>() + r.pins.map_or(0.0, |p| p[0]);
        let within = |r: &Round| r.views.iter().all(|v| v.p95 <= params.tolerance && v.max <= params.tolerance * 2.0) && r.pins.is_none_or(|p| p[1] <= params.tolerance);
        let mut report = Report { before: before.clone(), rounds: Vec::new(), stopped: String::new(), notes: Vec::new(), unapplied: 0.0 };
        for view in views {
            for f in view.features.iter().flatten().filter(|f| f.half_width.is_none()) {
                report.notes.push(format!("feature {} has no width (no landmark pair or half_width): its fine correction is not applied", f.name));
            }
        }
        let mut unapplied = 0.0_f64;
        let mut last = before;
        if within(&last) {
            report.stopped = "already within tolerance".into();
            return Ok(report);
        }
        let locked: Vec<V3> = params.locked.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
        for _ in 0..params.rounds.max(1) {
            let saved: BTreeMap<u64, V3> = scope.iter().filter_map(|v| self.model.vertices.get(v).map(|p| (*v, *p))).collect();
            if params.mode == Mode::Biharmonic {
                self.biharmonic_round(views, pins, faces, &scope, params, strength)?;
            } else {
                for view in views {
                    unapplied = unapplied.max(self.warp_view(view, faces, &scope, params, &locked, strength)?);
                }
            }
            for pin in pins.iter().filter(|_| params.mode == Mode::Slice) {
                let Some((rr, ru)) = self.pin_residual(views, pin) else { continue };
                let (right, up, _) = views[pin.view].camera.axes();
                let at = self.model.vertices.get(&pin.vertex).copied().unwrap_or([0.0; 3]);
                let now: BTreeMap<u64, V3> = scope.iter().filter_map(|v| self.model.vertices.get(v).map(|p| (*v, *p))).collect();
                for v in &scope {
                    let e = sub(now[v], at);
                    let w = (1.0 - dot(e, e).sqrt() / params.pin_radius.max(1e-9)).max(0.0).powi(2) * lock_fade(&locked, now[v], params.lock_falloff);
                    if w > 0.0 {
                        if let Some(p) = self.model.vertices.get_mut(v) {
                            let step: V3 = std::array::from_fn(|k| strength * w * (right[k] * rr + up[k] * ru));
                            *p = [now[v][0] + step[0], now[v][1] + step[1], now[v][2] + step[2]];
                        }
                    }
                }
            }
            let moved_max = scope.iter().filter_map(|v| self.model.vertices.get(v).map(|p| { let d = sub(*p, saved[v]); dot(d, d).sqrt() })).fold(0.0, f64::max);
            let mut round = self.conform_round_stats(&scope, &watch, views, faces, pins, moved_max)?;
            let ripple_rose = round.ripple > last.ripple + params.ripple_tolerance;
            if worst(&round) > worst(&last) || ripple_rose {
                for (v, p) in &saved {
                    self.model.vertices.insert(*v, *p);
                }
                round.kept = false;
                report.rounds.push(round);
                report.unapplied = unapplied;
                report.stopped = if ripple_rose { "a round raised the surface ripple: undone, stopped".into() } else { "a round made the worst view worse: undone, stopped".into() };
                return Ok(report);
            }
            let gain = worst(&last) - worst(&round);
            report.unapplied = unapplied;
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
