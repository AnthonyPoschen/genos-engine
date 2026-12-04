//! Open an eyelid: slide an eye opening's rim over its eyeball to a target
//! width and height, keeping every rim vertex on the ball.
//!
//! The rim is the selected open-boundary loop. The ball is a part, fitted
//! as a sphere (centre the mean of its vertices, radius their mean distance
//! from it). The rim is laid out in the plane across the gaze (from the ball
//! centre through the rim's centre, or `facing`) round a lens shape of
//! semi-axes `width / 2` and `height / 2` as seen along the gaze. Each rim
//! vertex keeps its angle round the rim, so the loop keeps its order. Each
//! point is then lifted onto the ball at `offset` from its surface. A
//! fissure is wider than the ball's visible cap: rim points past the cap (the
//! corners) are not refused but held in front of the ball's middle, on the
//! skin and never inside the ball. Width may be up to twice the ball's
//! diameter; height must be under it. Skin
//! within `falloff` of the rim follows by a smooth weight of its distance to
//! the nearest rim vertex, sliding along the surface as it was (projected
//! back onto it, never pushed straight out of the ball); a move that would
//! end inside the ball is shortened until it clears.

use std::collections::{BTreeMap, BTreeSet};

use crate::Mesh;

type V3 = [f64; 3];

/// What [`Mesh::open_lid`] is asked for.
#[derive(Clone, Debug)]
pub struct LidOpen {
    /// The eyeball part.
    pub ball: String,
    /// Corner-to-corner width of the opening seen along the gaze.
    pub width: f64,
    /// Lid-to-lid height of the opening seen along the gaze.
    pub height: f64,
    /// Gap kept between the rim and the ball surface.
    pub offset: f64,
    /// How far the skin round the rim follows it.
    pub falloff: f64,
    /// Corner sharpness, 0 (an ellipse) to 0.9 (a pointed lens).
    pub corner: f64,
    /// The opening's centre (world); `None` keeps the rim's own centre.
    pub center: Option<V3>,
    /// The gaze; `None` is from the ball centre through the rim's centre.
    pub facing: Option<V3>,
}

/// What [`Mesh::open_lid`] did, measured after the move.
#[derive(Clone, Copy, Debug, Default)]
pub struct LidReport {
    pub rim: usize,
    pub skin_moved: usize,
    /// Skin moves shortened so the vertex stays clear of the ball.
    pub skin_shortened: usize,
    /// The falloff used: the asked one, widened to twice the largest rim
    /// move so the skin cannot fold.
    pub falloff_used: f64,
    pub width: f64,
    pub height: f64,
    /// The largest distance of an on-ball rim vertex from `radius + offset`.
    pub off_ball: f64,
    /// Rim vertices past the ball's front cap (the corners), held on the skin.
    pub corners_off_ball: usize,
    /// How far the deepest rim vertex is inside `radius + offset` (0: none).
    pub deepest_inside: f64,
}

/// Rim past the ball's silhouette stays this share of the radius in front of
/// the ball's middle, as the canthi lie on the skin beside the ball.
const CORNER_DEPTH: f64 = 0.3;

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V3) -> Option<V3> {
    let len = dot(a, a).sqrt();
    (len > 1e-15).then(|| scale(a, 1.0 / len))
}
fn mean(points: &[V3]) -> V3 {
    let total = points.iter().fold([0.0; 3], |acc, p| add(acc, *p));
    let count = points.iter().fold(0.0, |n, _| n + 1.0);
    scale(total, 1.0 / f64::max(count, 1.0))
}

impl Mesh {
    /// The selected vertices that lie on an open boundary, as one loop in order.
    pub(crate) fn selected_rim(&self) -> Result<Vec<u64>, String> {
        let mut uses: BTreeMap<[u64; 2], u32> = BTreeMap::new();
        for corners in self.model.faces.values() {
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
            }
        }
        let chosen = &self.selection.vertices;
        let mut links: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for (edge, n) in &uses {
            if *n == 1 && chosen.contains(&edge[0]) && chosen.contains(&edge[1]) {
                links.entry(edge[0]).or_default().push(edge[1]);
                links.entry(edge[1]).or_default().push(edge[0]);
            }
        }
        let Some(&first) = links.keys().next() else {
            return Err("select the opening's rim: no selected vertices lie on an open boundary".into());
        };
        if links.values().any(|l| l.len() != 2) {
            return Err("the selected rim is not one closed loop (select the whole rim of one opening)".into());
        }
        let mut order = vec![first];
        let mut seen: BTreeSet<u64> = BTreeSet::from([first]);
        let mut at = first;
        while let Some(&next) = links.get(&at).and_then(|l| l.iter().find(|v| !seen.contains(v))) {
            order.push(next);
            seen.insert(next);
            at = next;
        }
        if order.len() != links.len() {
            return Err(format!("the selection holds more than one open loop ({} rim vertices, {} in the first loop); select one opening", links.len(), order.len()));
        }
        Ok(order)
    }

    /// Slide the selected rim over the ball part to the asked opening; see
    /// the module notes.
    ///
    /// # Errors
    /// No such part, a rim that is not one loop, a size that is not positive
    /// or wider than the ball, or a bad offset, falloff or corner.
    pub fn open_lid(&mut self, ask: &LidOpen) -> Result<LidReport, String> {
        if !(ask.width.is_finite() && ask.width > 0.0 && ask.height.is_finite() && ask.height > 0.0) {
            return Err("width and height are world sizes above zero".into());
        }
        if !(ask.offset.is_finite() && ask.offset >= 0.0 && ask.falloff.is_finite() && ask.falloff >= 0.0) {
            return Err("offset and falloff are 0 or more".into());
        }
        if !(0.0..=0.9).contains(&ask.corner) {
            return Err("corner is 0 (ellipse) to 0.9 (pointed)".into());
        }
        let ball_ids = self.part_vertices(&ask.ball, false)?;
        let ball: Vec<V3> = ball_ids.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
        let centre = mean(&ball);
        let radius = mean(&ball.iter().map(|p| [dot(sub(*p, centre), sub(*p, centre)).sqrt(), 0.0, 0.0]).collect::<Vec<_>>())[0];
        let reach = radius + ask.offset;
        if ask.width.max(ask.height) >= 4.0 * reach || ask.height >= 2.0 * reach {
            return Err(format!("an opening {:.1} by {:.1} mm cannot sit round a ball {:.1} mm across (width up to twice the ball, height under it)", ask.width * 1e3, ask.height * 1e3, 2e3 * reach));
        }
        let rim = self.selected_rim()?;
        let rim_points: Vec<V3> = rim.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
        let rim_centre = ask.center.unwrap_or_else(|| mean(&rim_points));
        let gaze = unit(ask.facing.unwrap_or_else(|| sub(mean(&rim_points), centre))).ok_or("the rim's centre is at the ball's centre; give facing")?;
        let helper = if gaze[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let across = unit(cross(helper, gaze)).ok_or("facing is degenerate")?;
        let up = cross(gaze, across);
        let flat = |p: V3| {
            let d = sub(p, centre);
            (dot(d, across), dot(d, up))
        };
        let (cx, cy) = flat(rim_centre);
        let targets = Self::lid_targets(&rim, &rim_points, ask, (cx, cy), flat, reach, (centre, gaze, across, up));
        let deltas: Vec<(V3, V3)> = rim_points.iter().zip(&targets).map(|(p, q)| (*p, sub(*q, *p))).collect();
        let skin_points: Vec<V3> = rim_points.clone();
        let surface = crate::rings::Surface::around(self, &skin_points, 2.0 * ask.falloff + 2.0 * ask.width);
        // The fade (1 − t²)² falls at most 1.54 / falloff per unit of
        // distance, so a falloff under 1.54 times the largest rim move lets
        // near skin overtake far skin: a fold. Widen it to twice the move.
        let largest = deltas.iter().map(|(_, d)| dot(*d, *d).sqrt()).fold(0.0, f64::max);
        let falloff = if ask.falloff > 0.0 { ask.falloff.max(2.0 * largest) } else { 0.0 };
        let (skin_moved, skin_shortened) = self.follow_rim(&rim, &ball_ids, &deltas, falloff, centre, reach, &surface);
        for (v, q) in rim.iter().zip(&targets) {
            self.model.vertices.insert(*v, *q);
        }
        let after: Vec<(f64, f64)> = targets.iter().map(|q| flat(*q)).collect();
        let span = |pick: fn(&(f64, f64)) -> f64| {
            let lo = after.iter().map(pick).fold(f64::INFINITY, f64::min);
            let hi = after.iter().map(pick).fold(f64::NEG_INFINITY, f64::max);
            hi - lo
        };
        let gaps: Vec<f64> = targets.iter().map(|q| dot(sub(*q, centre), sub(*q, centre)).sqrt() - reach).collect();
        let on_ball: Vec<f64> = targets.iter().zip(&gaps).filter(|(q, _)| dot(sub(**q, centre), gaze) > CORNER_DEPTH * reach + 1e-12).map(|(_, g)| g.abs()).collect();
        let off_ball = on_ball.iter().copied().fold(0.0, f64::max);
        let inside = gaps.iter().copied().fold(0.0, f64::min);
        Ok(LidReport { rim: rim.len(), skin_moved, skin_shortened, falloff_used: falloff, width: span(|p| p.0), height: span(|p| p.1), off_ball, corners_off_ball: rim.len() - on_ball.len(), deepest_inside: -inside })
    }

    /// Where each rim vertex goes: its angle round the rim's centre kept, on
    /// the lens, lifted onto the ball.
    fn lid_targets(rim: &[u64], rim_points: &[V3], ask: &LidOpen, middle: (f64, f64), flat: impl Fn(V3) -> (f64, f64), reach: f64, frame: (V3, V3, V3, V3)) -> Vec<V3> {
        let (centre, gaze, across, up) = frame;
        let (half_w, half_h) = (ask.width / 2.0, ask.height / 2.0);
        let mut out = Vec::with_capacity(rim.len());
        for point in rim_points {
            let (px, py) = flat(*point);
            let angle = (py - middle.1).atan2((px - middle.0) / half_w * half_h);
            let (sin, cos) = angle.sin_cos();
            let lens = half_h * sin * (1.0 - ask.corner * cos * cos);
            let (x, y) = (middle.0 + half_w * cos, middle.1 + lens);
            // On the ball where its front cap reaches; past that (the
            // corners, which lie on the skin beyond the ball's silhouette)
            // the rim stays a corner depth in front of the ball's middle.
            let on_ball = (reach * reach - x * x - y * y).max(0.0).sqrt();
            let depth = on_ball.max(CORNER_DEPTH * reach);
            out.push(add(centre, add(scale(gaze, depth), add(scale(across, x), scale(up, y)))));
        }
        out
    }

    /// Slide the skin within `falloff` of the rim by the nearest rim deltas,
    /// weighted smoothly by distance, along the surface as it was (each move
    /// is projected back onto it). A move that would take a vertex inside the
    /// ball is shortened until it clears. Returns (moved, shortened).
    #[expect(clippy::too_many_arguments, reason = "the rim, the ball and the frozen surface")]
    fn follow_rim(&mut self, rim: &[u64], ball: &BTreeSet<u64>, deltas: &[(V3, V3)], falloff: f64, centre: V3, reach: f64, surface: &crate::rings::Surface) -> (usize, usize) {
        if falloff <= 0.0 {
            return (0, 0);
        }
        let on_rim: BTreeSet<u64> = rim.iter().copied().collect();
        let normals = self.lid_normals();
        let mut planned: Vec<(u64, V3)> = Vec::new();
        let mut shortened = 0;
        for (v, p) in &self.model.vertices {
            if on_rim.contains(v) || ball.contains(v) {
                continue;
            }
            // The nearest point on the rim polyline, and the rim move there
            // (interpolated along that rim edge, not blended across the
            // opening, so skin by a corner follows the corner).
            let mut nearest = f64::INFINITY;
            let mut there = [0.0; 3];
            for k in 0..deltas.len() {
                let (a, da) = deltas[k];
                let (b, db) = deltas[(k + 1) % deltas.len()];
                let edge = sub(b, a);
                let along = (dot(sub(*p, a), edge) / dot(edge, edge).max(1e-24)).clamp(0.0, 1.0);
                let foot = add(a, scale(edge, along));
                let gap = dot(sub(*p, foot), sub(*p, foot)).sqrt();
                if gap < nearest {
                    nearest = gap;
                    there = add(scale(da, 1.0 - along), scale(db, along));
                }
            }
            if nearest >= falloff {
                continue;
            }
            let t = nearest / falloff;
            let fade = (1.0 - t * t).powi(2);
            let facing = normals.get(v).copied().unwrap_or([0.0, 0.0, 1.0]);
            let step = scale(there, fade);
            let clears = |q: V3| dot(sub(q, centre), sub(q, centre)).sqrt() >= reach;
            let mut share = 1.0;
            let mut moved = surface.project(add(*p, step), facing);
            while !clears(moved) && share > 1.0 / 64.0 {
                share /= 2.0;
                moved = surface.project(add(*p, scale(step, share)), facing);
            }
            if !clears(moved) {
                continue;
            }
            if share < 1.0 {
                shortened += 1;
            }
            planned.push((*v, moved));
        }
        let count = planned.len();
        for (v, p) in planned {
            self.model.vertices.insert(v, p);
        }
        (count, shortened)
    }

    fn lid_normals(&self) -> BTreeMap<u64, V3> {
        let mut sums: BTreeMap<u64, V3> = BTreeMap::new();
        for corners in self.model.faces.values() {
            let points: Vec<V3> = corners.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
            if points.len() != corners.len() || points.len() < 3 {
                continue;
            }
            let mut normal = [0.0; 3];
            for k in 1..points.len() - 1 {
                normal = add(normal, cross(sub(points[k], points[0]), sub(points[k + 1], points[0])));
            }
            for v in corners {
                let sum = sums.entry(*v).or_insert([0.0; 3]);
                *sum = add(*sum, normal);
            }
        }
        sums.into_iter().filter_map(|(v, n)| unit(n).map(|n| (v, n))).collect()
    }
}
