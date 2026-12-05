//! Where the form is off: the signed distance from a reference outline to
//! the mesh silhouette, point by point along the whole contour, grouped
//! into spans so the report says which part of the mesh to change and which
//! way. Overlap (intersection over union) hides a missing nose, a short chin
//! or a cropped contour behind a high number; this does not.
//!
//! The reference outline is walked at a fixed spacing. At each sample the
//! mesh silhouette edge is found along the outline's outward normal:
//! positive means the mesh reaches beyond the reference there, negative
//! means it falls short. Nothing is cropped: a part of the contour that must
//! not count is named in `ignore` boxes, and the report states how much of
//! the outline they covered. Spans come from named boxes (landmarks, or
//! other regions) and otherwise from the position round the outline.

use std::collections::{BTreeMap, BTreeSet};

use crate::shade::Camera;
use crate::vec3::{dot, sub};
use crate::Mesh;

/// Compass names for the sixteen position sectors, counter-clockwise from
/// the view's right.
const SECTORS: [&str; 16] = [
    "right",
    "right-upper",
    "upper-right",
    "top-right",
    "top",
    "top-left",
    "upper-left",
    "left-upper",
    "left",
    "left-lower",
    "lower-left",
    "bottom-left",
    "bottom",
    "bottom-right",
    "lower-right",
    "right-lower",
];

/// What to measure and how to group it.
#[derive(Clone, Debug)]
pub struct Options {
    pub grid: usize,
    /// Spacing of the samples along the reference outline.
    pub step: f64,
    /// How far either way from the outline to look for the mesh edge.
    pub reach: f64,
    /// Boxes `[min right, min up, max right, max up]` whose part of the
    /// outline is left out, and said to be.
    pub ignore: Vec<[f64; 4]>,
    /// Named boxes in the same view; the first that holds a sample names it.
    pub spans: Vec<(String, [f64; 4])>,
    /// Landmarks as `[right, up]` points in the same view (from pixels named
    /// on the reference): a sample not in a box is named for the nearest
    /// landmark within `landmark_reach`, so each span sits on its feature.
    pub landmarks: Vec<(String, [f64; 2])>,
    pub landmark_reach: f64,
    /// Mesh vertices within this of the silhouette edge go with a span.
    pub vertex_reach: f64,
    /// World units per reported unit (1000 for millimetres from metres).
    pub scale: f64,
    pub unit: String,
}

/// One point of the reference outline and what the mesh does there.
#[derive(Clone, Debug)]
pub struct Sample {
    pub point: [f64; 2],
    /// Outward normal of the reference outline.
    pub normal: [f64; 2],
    /// Signed distance to the mesh edge in world units, `None` if ignored.
    pub deviation: Option<f64>,
    /// No mesh edge within `reach`: the deviation is the reach.
    pub capped: bool,
    /// The line along the normal ran beside the mesh edge (a notch or a
    /// corner of the outline): the deviation is the straight distance to
    /// the nearest mesh edge instead, which was under a third of it.
    pub grazing: bool,
    pub span: String,
}

/// A named run of samples.
#[derive(Clone, Debug)]
pub struct SpanReport {
    pub name: String,
    pub samples: usize,
    pub arc: f64,
    pub centre: [f64; 2],
    pub mean: f64,
    /// The deviation of largest size, signed, and where the mesh edge is.
    pub worst: f64,
    pub worst_at: [f64; 2],
    /// The reference outline point of the worst sample and its outward
    /// normal: where this span's label belongs, on the span's own arc.
    pub anchor: [f64; 2],
    pub anchor_normal: [f64; 2],
    /// `[min right, min up, max right, max up]` of the span's reference
    /// points: how much of the contour the span covers.
    pub extent: [f64; 4],
    pub capped: usize,
    pub says: String,
    pub vertices: Vec<u64>,
}

/// The whole comparison.
#[derive(Clone, Debug)]
pub struct Deviation {
    pub samples: Vec<Sample>,
    /// Largest first by the size of the worst deviation.
    pub spans: Vec<SpanReport>,
    pub p95: f64,
    pub max: f64,
    pub mean_abs: f64,
    pub scored: usize,
    pub ignored: usize,
    pub arc_total: f64,
    pub arc_ignored: f64,
    /// Mesh silhouette edge point for each scored sample, same order.
    pub mesh_edge: Vec<[f64; 2]>,
    /// Scored samples measured by straight distance (see `Sample::grazing`).
    pub grazing: usize,
}

fn f(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

fn in_box(p: [f64; 2], b: [f64; 4]) -> bool {
    p[0] >= b[0] && p[0] <= b[2] && p[1] >= b[1] && p[1] <= b[3]
}

/// The outline walked at `step`, each point with its outward normal.
fn walk(outline: &[[f64; 2]], step: f64) -> Vec<([f64; 2], [f64; 2])> {
    let n = outline.len();
    let area: f64 = (0..n)
        .map(|i| outline[i][0] * outline[(i + 1) % n][1] - outline[(i + 1) % n][0] * outline[i][1])
        .sum();
    let flip = if area < 0.0 { -1.0 } else { 1.0 };
    let mut out = Vec::new();
    let mut carry = 0.0;
    for i in 0..n {
        let (a, b) = (outline[i], outline[(i + 1) % n]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        if len < 1e-12 {
            continue;
        }
        let normal = [dy / len * flip, -dx / len * flip];
        let mut at = carry;
        while at < len {
            out.push(([a[0] + dx * at / len, a[1] + dy * at / len], normal));
            at += step;
        }
        carry = at - len;
    }
    out
}

impl Mesh {
    /// Signed deviation of the silhouette of `faces` from `outline`, point
    /// by point, in `camera`'s `[right, up]` over the square of half-size
    /// `radius`.
    ///
    /// # Errors
    /// Fewer than three outline points, or no faces facing the view.
    #[expect(
        clippy::too_many_lines,
        reason = "one pass: sample the contour, group it into spans, map the spans to vertices"
    )]
    pub fn contour_deviation(
        &self,
        camera: &Camera,
        radius: f64,
        outline: &[[f64; 2]],
        faces: &BTreeSet<u64>,
        options: &Options,
    ) -> Result<Deviation, String> {
        if outline.len() < 3 {
            return Err("the outline needs at least three points".into());
        }
        let grid = options.grid.clamp(64, 2048);
        let cells = self.mesh_cells(camera, radius, faces, grid)?;
        let cell = 2.0 * radius / f(grid);
        let step = (cell * 0.5).max(1e-9);
        let mesh_at = |p: [f64; 2]| {
            let (cx, cy) = (
                ((p[0] + radius) / cell).floor(),
                ((p[1] + radius) / cell).floor(),
            );
            if cx < 0.0 || cy < 0.0 || cx >= f(grid) || cy >= f(grid) {
                return false;
            }
            let col = (0..grid).rev().find(|i| f(*i) <= cx).unwrap_or(0);
            let row = (0..grid).rev().find(|i| f(*i) <= cy).unwrap_or(0);
            cells[row * grid + col]
        };
        let centroid = {
            let n = f(outline.len());
            [
                outline.iter().map(|p| p[0]).sum::<f64>() / n,
                outline.iter().map(|p| p[1]).sum::<f64>() / n,
            ]
        };
        let reach = options.reach.max(step);
        let mut samples = Vec::new();
        let mut mesh_edge = Vec::new();
        for (point, normal) in walk(outline, options.step.max(cell)) {
            let nearest = options
                .landmarks
                .iter()
                .map(|(n, p)| (n, (p[0] - point[0]).hypot(p[1] - point[1])))
                .filter(|(_, gap)| *gap <= options.landmark_reach)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(n, _)| n.clone());
            let name = options
                .spans
                .iter()
                .find(|(_, b)| in_box(point, *b))
                .map(|(n, _)| n.clone())
                .or(nearest)
                .unwrap_or_else(|| {
                    let angle = (point[1] - centroid[1]).atan2(point[0] - centroid[0]);
                    let turn =
                        angle.rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU * 16.0;
                    let k = (0..16)
                        .rev()
                        .find(|k| f(*k) <= (turn + 0.5).floor())
                        .unwrap_or(0)
                        % 16;
                    SECTORS[k].to_owned()
                });
            if options.ignore.iter().any(|b| in_box(point, *b)) {
                samples.push(Sample {
                    point,
                    normal,
                    deviation: None,
                    capped: false,
                    grazing: false,
                    span: name,
                });
                continue;
            }
            let along = |t: f64| [point[0] + normal[0] * t, point[1] + normal[1] * t];
            let (mut t, mut capped) = (0.0, false);
            if mesh_at(point) {
                while mesh_at(along(t + step)) {
                    t += step;
                    if t >= reach {
                        capped = true;
                        break;
                    }
                }
            } else {
                t = -step;
                while !mesh_at(along(t)) {
                    t -= step;
                    if t <= -reach {
                        capped = true;
                        break;
                    }
                }
            }
            // Where the normal runs beside the mesh edge (a notch in the
            // outline, an ear meeting the head), the line finds the edge
            // far off or not at all. Take the straight distance to the
            // nearest cell on the other side instead when it is under a
            // third of the line's, or at all when the line ran out of reach
            // (its length is then only a floor), keeping the line's sign.
            let inside = mesh_at(point);
            let limit = t.abs().min(reach);
            let span_cells = (limit / cell).ceil();
            let mut best: Option<(f64, [f64; 2])> = None;
            let rings = (0..=grid).find(|k| f(*k) >= span_cells).unwrap_or(grid);
            for dy in 0..=2 * rings {
                for dx in 0..=2 * rings {
                    let q = [
                        point[0] + (f(dx) - f(rings)) * cell,
                        point[1] + (f(dy) - f(rings)) * cell,
                    ];
                    let d = (q[0] - point[0]).hypot(q[1] - point[1]);
                    if d <= limit && mesh_at(q) != inside && best.is_none_or(|(b, _)| d < b) {
                        best = Some((d, q));
                    }
                }
            }
            let mut grazing = false;
            let mut edge = along(t);
            if let Some((d, q)) = best {
                if d * 3.0 < t.abs() || (capped && d < t.abs()) {
                    t = d.copysign(t);
                    capped = false;
                    grazing = true;
                    edge = q;
                }
            }
            mesh_edge.push(edge);
            samples.push(Sample {
                point,
                normal,
                deviation: Some(t),
                capped,
                grazing,
                span: name,
            });
        }
        let mut by_span: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, s) in samples.iter().enumerate() {
            by_span.entry(s.span.clone()).or_default().push(i);
        }
        let flat = |v: u64| {
            let (right, up, _) = camera.axes();
            self.model.vertices.get(&v).map(|p| {
                let d = sub(*p, camera.center);
                [dot(d, right), dot(d, up)]
            })
        };
        let face_vertices: BTreeSet<u64> = faces
            .iter()
            .filter_map(|fc| self.model.faces.get(fc))
            .flatten()
            .copied()
            .collect();
        let projected: Vec<(u64, [f64; 2])> = face_vertices
            .iter()
            .filter_map(|v| flat(*v).map(|p| (*v, p)))
            .collect();
        let edge_of: BTreeMap<usize, [f64; 2]> = samples
            .iter()
            .enumerate()
            .filter(|(_, s)| s.deviation.is_some())
            .map(|(i, _)| i)
            .zip(mesh_edge.iter().copied())
            .collect();
        let mut spans = Vec::new();
        for (name, idx) in &by_span {
            let scored: Vec<usize> = idx
                .iter()
                .copied()
                .filter(|i| samples[*i].deviation.is_some())
                .collect();
            if scored.is_empty() {
                continue;
            }
            let dev = |i: usize| samples[i].deviation.unwrap_or(0.0);
            let n = f(scored.len());
            let mean = scored.iter().map(|i| dev(*i)).sum::<f64>() / n;
            let worst_i = scored
                .iter()
                .copied()
                .max_by(|a, b| dev(*a).abs().total_cmp(&dev(*b).abs()))
                .unwrap_or(scored[0]);
            let worst = dev(worst_i);
            let centre = [
                scored.iter().map(|i| samples[*i].point[0]).sum::<f64>() / n,
                scored.iter().map(|i| samples[*i].point[1]).sum::<f64>() / n,
            ];
            let shift = [
                worst * samples[worst_i].normal[0],
                worst * samples[worst_i].normal[1],
            ];
            let word = if shift[1].abs() >= shift[0].abs() {
                if shift[1] > 0.0 {
                    "high"
                } else {
                    "low"
                }
            } else if shift[0] > 0.0 {
                "right"
            } else {
                "left"
            };
            let side = if worst > 0.0 { "outside" } else { "inside" };
            let lost = scored.iter().filter(|i| samples[**i].capped).count();
            let says = if samples[worst_i].capped {
                format!(
                    "{name}: mesh over {:.0} {} {word}, {side}: no mesh edge within reach for {lost} of {} samples (mean {:+.1})",
                    worst.abs() * options.scale,
                    options.unit,
                    scored.len(),
                    mean * options.scale
                )
            } else {
                format!(
                    "{name}: mesh {:.1} {} {word}, {side} (mean {:+.1})",
                    worst.abs() * options.scale,
                    options.unit,
                    mean * options.scale
                )
            };
            let mut near: BTreeSet<u64> = BTreeSet::new();
            for i in &scored {
                let Some(q) = edge_of.get(i) else { continue };
                for (v, p) in &projected {
                    if (p[0] - q[0]).hypot(p[1] - q[1]) <= options.vertex_reach {
                        near.insert(*v);
                    }
                }
            }
            spans.push(SpanReport {
                name: name.clone(),
                samples: scored.len(),
                arc: n * options.step,
                centre,
                mean,
                worst,
                worst_at: edge_of
                    .get(&worst_i)
                    .copied()
                    .unwrap_or(samples[worst_i].point),
                extent: scored
                    .iter()
                    .fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, i| {
                        let p = samples[*i].point;
                        [
                            b[0].min(p[0]),
                            b[1].min(p[1]),
                            b[2].max(p[0]),
                            b[3].max(p[1]),
                        ]
                    }),
                anchor: samples[worst_i].point,
                anchor_normal: samples[worst_i].normal,
                capped: scored.iter().filter(|i| samples[**i].capped).count(),
                says,
                vertices: near.into_iter().collect(),
            });
        }
        spans.sort_by(|a, b| b.worst.abs().total_cmp(&a.worst.abs()));
        let mut abs: Vec<f64> = samples
            .iter()
            .filter_map(|s| s.deviation)
            .map(f64::abs)
            .collect();
        abs.sort_by(f64::total_cmp);
        let scored = abs.len();
        let p95 = (0..scored)
            .rev()
            .find(|k| f(*k) <= f(scored) * 0.95)
            .and_then(|k| abs.get(k))
            .copied()
            .unwrap_or(0.0);
        let ignored = samples.len() - scored;
        let grazing = samples.iter().filter(|s| s.grazing).count();
        Ok(Deviation {
            p95,
            max: abs.last().copied().unwrap_or(0.0),
            mean_abs: abs.iter().sum::<f64>() / f(scored.max(1)),
            scored,
            ignored,
            arc_total: f(samples.len()) * options.step,
            arc_ignored: f(ignored) * options.step,
            samples,
            spans,
            grazing,
            mesh_edge,
        })
    }
}

/// Seven-segment strokes for a digit, as line marks starting at `at`, `h`
/// tall: the rank labels on the overlay.
#[must_use]
pub fn digit_marks(
    digit: usize,
    at: [f64; 2],
    h: f64,
    colour: [u8; 3],
) -> Vec<crate::regions::Mark> {
    let w = h * 0.5;
    let (x0, x1, y0, y1, y2) = (at[0], at[0] + w, at[1], at[1] + h * 0.5, at[1] + h);
    let seg = |a: [f64; 2], b: [f64; 2]| (vec![a, b], false, colour);
    // a top, b upper right, c lower right, d bottom, e lower left, f upper left, g middle
    let on: [bool; 7] = match digit % 10 {
        0 => [true, true, true, true, true, true, false],
        1 => [false, true, true, false, false, false, false],
        2 => [true, true, false, true, true, false, true],
        3 => [true, true, true, true, false, false, true],
        4 => [false, true, true, false, false, true, true],
        5 => [true, false, true, true, false, true, true],
        6 => [true, false, true, true, true, true, true],
        7 => [true, true, true, false, false, false, false],
        8 => [true; 7],
        _ => [true, true, true, true, false, true, true],
    };
    let lines = [
        ([x0, y2], [x1, y2]),
        ([x1, y1], [x1, y2]),
        ([x1, y0], [x1, y1]),
        ([x0, y0], [x1, y0]),
        ([x0, y0], [x0, y1]),
        ([x0, y1], [x0, y2]),
        ([x0, y1], [x1, y1]),
    ];
    lines
        .iter()
        .zip(on)
        .filter(|(_, o)| *o)
        .map(|((a, b), _)| seg(*a, *b))
        .collect()
}
