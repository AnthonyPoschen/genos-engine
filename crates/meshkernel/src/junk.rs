//! Rim junk: slivers, degenerate faces and folds that a ripple measure
//! averages away. A sliver a millimetre across, or one folded triangle at a
//! corner, barely moves the 4 mm ripple because its neighbourhood is mostly
//! good surface; this looks at each face and each edge.
//!
//! - **Degenerate:** a face whose area is under `1e-12` (world units²) or
//!   with a corner repeated or two corners at one point.
//! - **Sliver:** a triangle (each fan triangle of a polygon) whose smallest
//!   corner angle is under `sliver_deg`.
//! - **Fold:** an edge whose two faces' normals differ by more than
//!   `fold_deg`: a spike, a flipped face or a crumpled rim. With
//!   `skip_intended` (opt-in) a fold edge marked as an intended crease
//!   (`feature_mark`) is counted in `intended` instead.

use std::collections::{BTreeMap, BTreeSet};

use crate::Mesh;

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}

/// One flagged face or edge: what it is, where, and how bad.
#[derive(Clone, Debug)]
pub struct Junk {
    pub kind: &'static str,
    pub face: u64,
    /// The other face, for a fold.
    pub other: Option<u64>,
    pub at: V3,
    /// Degrees: the smallest angle for a sliver, the normal turn for a fold;
    /// 0 for a degenerate face.
    pub deg: f64,
}

/// What [`Mesh::junk_report`] found.
#[derive(Clone, Debug, Default)]
pub struct JunkReport {
    pub faces: usize,
    pub degenerate: usize,
    pub slivers: usize,
    pub folds: usize,
    /// Fold edges passed over because they are marked intended creases
    /// (only with `skip_intended`).
    pub intended: usize,
    /// The worst first: degenerate, then folds by turn, then slivers by angle.
    pub worst: Vec<Junk>,
}

impl JunkReport {
    /// Whether nothing was flagged.
    #[must_use]
    pub fn clean(&self) -> bool {
        self.degenerate + self.slivers + self.folds == 0
    }
}

fn smallest_angle(tri: [V3; 3]) -> f64 {
    let mut least = 180.0f64;
    for k in 0..3 {
        let (a, b) = (sub(tri[(k + 1) % 3], tri[k]), sub(tri[(k + 2) % 3], tri[k]));
        let (la, lb) = (length(a), length(b));
        if la <= 0.0 || lb <= 0.0 {
            return 0.0;
        }
        least = least.min((dot(a, b) / (la * lb)).clamp(-1.0, 1.0).acos().to_degrees());
    }
    least
}

impl Mesh {
    /// Flag degenerate faces, slivers and folds among the faces with a
    /// corner in `scope` (every face when `scope` is empty); see the module
    /// notes.
    ///
    /// # Errors
    /// A `sliver_deg` outside 0 to 60 or a `fold_deg` outside 0 to 180.
    pub fn junk_report(
        &self,
        scope: &BTreeSet<u64>,
        sliver_deg: f64,
        fold_deg: f64,
        top: usize,
        skip_intended: bool,
    ) -> Result<JunkReport, String> {
        if !(0.0..=60.0).contains(&sliver_deg) {
            return Err("sliver_deg is 0 to 60".into());
        }
        if !(0.0..=180.0).contains(&fold_deg) {
            return Err("fold_deg is 0 to 180".into());
        }
        let mut report = JunkReport::default();
        let mut normals: BTreeMap<u64, V3> = BTreeMap::new();
        let mut edges: BTreeMap<[u64; 2], Vec<u64>> = BTreeMap::new();
        for (f, corners) in &self.model.faces {
            if !scope.is_empty() && !corners.iter().any(|v| scope.contains(v)) {
                continue;
            }
            report.faces += 1;
            let points: Vec<V3> = corners
                .iter()
                .filter_map(|v| self.model.vertices.get(v).copied())
                .collect();
            let centre = points
                .iter()
                .fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]]);
            let share = 1.0 / f64::from(u32::try_from(points.len().max(1)).unwrap_or(1));
            let at = [centre[0] * share, centre[1] * share, centre[2] * share];
            let distinct: BTreeSet<[u64; 3]> = points.iter().map(|p| p.map(f64::to_bits)).collect();
            let mut normal = [0.0; 3];
            for k in 1..points.len().saturating_sub(1) {
                let c = cross(sub(points[k], points[0]), sub(points[k + 1], points[0]));
                normal = [normal[0] + c[0], normal[1] + c[1], normal[2] + c[2]];
            }
            if points.len() < 3 || distinct.len() < points.len() || length(normal) < 2e-12 {
                report.degenerate += 1;
                report.worst.push(Junk {
                    kind: "degenerate",
                    face: *f,
                    other: None,
                    at,
                    deg: 0.0,
                });
                continue;
            }
            let least = (1..points.len() - 1)
                .map(|k| smallest_angle([points[0], points[k], points[k + 1]]))
                .fold(180.0, f64::min);
            if least < sliver_deg {
                report.slivers += 1;
                report.worst.push(Junk {
                    kind: "sliver",
                    face: *f,
                    other: None,
                    at,
                    deg: least,
                });
            }
            // A polygon folded on itself (a bow-tie quad): its fan
            // triangles face apart.
            let fan: Vec<V3> = (1..points.len() - 1)
                .map(|k| cross(sub(points[k], points[0]), sub(points[k + 1], points[0])))
                .filter(|c| length(*c) > 1e-18)
                .collect();
            let inner = fan
                .iter()
                .flat_map(|a| {
                    fan.iter().map(move |b| {
                        (dot(*a, *b) / (length(*a) * length(*b)))
                            .clamp(-1.0, 1.0)
                            .acos()
                            .to_degrees()
                    })
                })
                .fold(0.0, f64::max);
            if inner > fold_deg {
                report.folds += 1;
                report.worst.push(Junk {
                    kind: "fold",
                    face: *f,
                    other: None,
                    at,
                    deg: inner,
                });
            }
            let len = length(normal);
            normals.insert(*f, [normal[0] / len, normal[1] / len, normal[2] / len]);
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                edges
                    .entry(if a < b { [a, b] } else { [b, a] })
                    .or_default()
                    .push(*f);
            }
        }
        for (edge, faces) in &edges {
            let [first, second] = faces.as_slice() else {
                continue;
            };
            let (Some(n1), Some(n2)) = (normals.get(first), normals.get(second)) else {
                continue;
            };
            let turn = dot(*n1, *n2).clamp(-1.0, 1.0).acos().to_degrees();
            if turn > fold_deg && skip_intended && self.feature_lines.contains(edge) {
                report.intended += 1;
            } else if turn > fold_deg {
                let (Some(a), Some(b)) = (
                    self.model.vertices.get(&edge[0]),
                    self.model.vertices.get(&edge[1]),
                ) else {
                    continue;
                };
                report.folds += 1;
                report.worst.push(Junk {
                    kind: "fold",
                    face: *first,
                    other: Some(*second),
                    at: [
                        f64::midpoint(a[0], b[0]),
                        f64::midpoint(a[1], b[1]),
                        f64::midpoint(a[2], b[2]),
                    ],
                    deg: turn,
                });
            }
        }
        let rank = |j: &Junk| match j.kind {
            "degenerate" => 0.0,
            "fold" => 180.0 - j.deg,
            _ => 180.0 + j.deg,
        };
        report.worst.sort_by(|a, b| rank(a).total_cmp(&rank(b)));
        report.worst.truncate(top);
        Ok(report)
    }
}
