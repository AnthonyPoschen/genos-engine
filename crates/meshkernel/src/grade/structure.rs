//! Structural evaluators: measurements of how a region is built rather than
//! how it looks. Each is parameterised and scoped; none knows what the
//! region is. A face rubric uses them for lids, lips, loops and proportions;
//! a vehicle rubric would use the same ones for a wheel in its arch, a
//! mirror on its door, loops round a headlamp and wheelbase ratios.

use std::collections::{BTreeMap, BTreeSet};

use genos_json::Value;

use super::core::num;
use super::{vec3_of, Cannot, Evaluator, Region, Verdict};
use crate::reference::{count, Window};
use crate::vec3::{add, cross, dot, length, scale, sub, unit, V3};
use crate::Mesh;

pub const KINDS: &[&str] = &[
    "attachment",
    "coverage",
    "edge_loops",
    "proportion",
    "landmarks",
];

fn v3(params: &Value, key: &str, default: V3) -> Result<V3, String> {
    params.get(key).map_or(Ok(default), |v| {
        vec3_of(v).ok_or(format!("{key} is three numbers"))
    })
}

/// # Errors
/// Bad params.
pub(crate) fn build(kind: &str, params: &Value) -> Result<Option<Box<dyn Evaluator>>, String> {
    Ok(Some(match kind {
        "attachment" => Box::new(Attachment {
            to: params.get("to").and_then(Value::as_str).map(str::to_owned),
            max_gap: num(params, "max_gap", 0.0)?,
        }),
        "coverage" => Box::new(Coverage {
            forward: v3(params, "forward", [0.0, 0.0, 1.0])?,
            up: v3(params, "up", [0.0, 1.0, 0.0])?,
            reach: num(params, "reach", 0.8)?,
            min_top: num(params, "min_top", 0.5)?,
            min_bottom: num(params, "min_bottom", 0.3)?,
            max_centre: num(params, "max_centre", 0.5)?,
        }),
        "edge_loops" => Box::new(EdgeLoops {
            axis: v3(params, "axis", [0.0, 0.0, 1.0])?,
            min_loops: num(params, "min_loops", 2.0)?,
        }),
        "proportion" => Box::new(Proportion {
            of: Span::parse(params.get("of").ok_or("a proportion needs of")?)?,
            over: Span::parse(params.get("over").ok_or("a proportion needs over")?)?,
            min: num(params, "min", f64::NEG_INFINITY)?,
            max: num(params, "max", f64::INFINITY)?,
        }),
        "landmarks" => Box::new(Landmarks {
            reference: super::core::text(params, "reference", "front")?.to_owned(),
            tolerance: num(params, "tolerance", 0.025)?,
            min_strength: num(params, "min_strength", 0.03)?,
        }),
        _ => return Ok(None),
    }))
}

fn points(mesh: &Mesh, ids: &BTreeSet<u64>) -> Vec<V3> {
    ids.iter()
        .filter_map(|v| mesh.model.vertices.get(v).copied())
        .collect()
}

fn centroid(points: &[V3]) -> V3 {
    let n = count(points.len().max(1));
    scale(points.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / n)
}

/// Faces with any corner in `ids`, and faces with none.
fn split_faces(mesh: &Mesh, ids: &BTreeSet<u64>) -> (Vec<u64>, Vec<u64>) {
    mesh.model
        .faces
        .iter()
        .map(|(f, c)| (*f, c.iter().any(|v| ids.contains(v))))
        .fold((Vec::new(), Vec::new()), |(mut touching, mut rest), (f, inside)| {
            if inside {
                touching.push(f);
            } else {
                rest.push(f);
            }
            (touching, rest)
        })
}

/// A part must join the rest of the surface: share an edge or vertex with
/// it, or come within `max_gap`. A lip, a mirror arm or a handle that only
/// rests on the surface is detached.
pub struct Attachment {
    pub to: Option<String>,
    pub max_gap: f64,
}

impl Evaluator for Attachment {
    fn evaluate(
        &self,
        mesh: &Mesh,
        region: &Region,
        named: &BTreeMap<String, Region>,
    ) -> Result<Verdict, Cannot> {
        if region.parts.is_empty() {
            return Err(Cannot::Unmet(
                "attachment measures a part; this region names none".into(),
            ));
        }
        let part = region.vertices(mesh)?;
        let host: BTreeSet<u64> = match &self.to {
            Some(n) => named
                .get(n)
                .ok_or_else(|| Cannot::Unmet(format!("no region {n}")))?
                .vertices(mesh)?,
            None => mesh
                .model
                .vertices
                .keys()
                .filter(|v| !part.contains(v))
                .copied()
                .collect(),
        };
        let joined = mesh
            .model
            .faces
            .values()
            .filter(|c| {
                c.iter().any(|v| part.contains(v))
                    && c.iter().any(|v| host.contains(v) && !part.contains(v))
            })
            .count();
        let host_points = points(mesh, &host);
        let gap = points(mesh, &part)
            .iter()
            .map(|p| {
                host_points
                    .iter()
                    .map(|q| length(sub(*p, *q)))
                    .fold(f64::INFINITY, f64::min)
            })
            .fold(f64::INFINITY, f64::min);
        let flagged = joined == 0 && gap > self.max_gap;
        Ok(Verdict {
            flagged,
            readings: vec![("joining_faces".into(), count(joined)), ("gap".into(), gap)],
            note: format!("{joined} faces join it to the rest; nearest gap {gap:.4}"),
        })
    }
}

/// Möller–Trumbore: distance along `dir` to the triangle, if hit in front.
fn ray_hits(origin: V3, dir: V3, tri: [V3; 3]) -> Option<f64> {
    let (edge1, edge2) = (sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    let across = cross(dir, edge2);
    let det = dot(edge1, across);
    if det.abs() < 1e-14 {
        return None;
    }
    let from = sub(origin, tri[0]);
    let bary_u = dot(from, across) / det;
    if !(0.0..=1.0).contains(&bary_u) {
        return None;
    }
    let normal_side = cross(from, edge1);
    let bary_v = dot(dir, normal_side) / det;
    if bary_v < 0.0 || bary_u + bary_v > 1.0 {
        return None;
    }
    let distance = dot(edge2, normal_side) / det;
    (distance > 1e-9).then_some(distance)
}

/// How much of a part's front is covered by the rest of the mesh: rays from
/// its surface outward from its centre, by zone (top, bottom, centre of the
/// front). An eyeball wants its top and bottom under lids and its centre
/// open; a wheel wants its top under the arch.
pub struct Coverage {
    pub forward: V3,
    pub up: V3,
    /// How far out a cover may be, as a share of the part's radius.
    pub reach: f64,
    pub min_top: f64,
    pub min_bottom: f64,
    pub max_centre: f64,
}

impl Evaluator for Coverage {
    fn evaluate(
        &self,
        mesh: &Mesh,
        region: &Region,
        _named: &BTreeMap<String, Region>,
    ) -> Result<Verdict, Cannot> {
        if region.parts.is_empty() {
            return Err(Cannot::Unmet(
                "coverage measures a part (an eyeball); this region names none".into(),
            ));
        }
        let ids = region.vertices(mesh)?;
        let pts = points(mesh, &ids);
        let centre = centroid(&pts);
        let radius = pts
            .iter()
            .map(|p| length(sub(*p, centre)))
            .fold(0.0, f64::max);
        let (fw, up) = (
            unit(self.forward).unwrap_or([0.0, 0.0, 1.0]),
            unit(self.up).unwrap_or([0.0, 1.0, 0.0]),
        );
        let (_, others) = split_faces(mesh, &ids);
        let tris: Vec<[V3; 3]> = others
            .iter()
            .filter_map(|f| mesh.model.faces.get(f))
            .flat_map(|c| {
                let p: Vec<V3> = c
                    .iter()
                    .filter_map(|v| mesh.model.vertices.get(v).copied())
                    .collect();
                (1..p.len().saturating_sub(1))
                    .map(move |k| [p[0], p[k], p[k + 1]])
                    .collect::<Vec<_>>()
            })
            .filter(|t| {
                t.iter()
                    .any(|q| length(sub(*q, centre)) < radius * (2.0 + self.reach))
            })
            .collect();
        let mut zone = [[0usize; 2]; 3];
        for p in &pts {
            let Some(dir) = unit(sub(*p, centre)) else {
                continue;
            };
            if dot(dir, fw) <= 0.0 {
                continue;
            }
            let k = if dot(dir, fw) > 0.94 {
                2
            } else if dot(dir, up) > 0.5 {
                0
            } else if dot(dir, up) < -0.5 {
                1
            } else {
                continue;
            };
            let covered = tris
                .iter()
                .any(|t| ray_hits(*p, dir, *t).is_some_and(|d| d <= radius * self.reach));
            zone[k][0] += usize::from(covered);
            zone[k][1] += 1;
        }
        let share = |z: [usize; 2]| {
            if z[1] == 0 {
                0.0
            } else {
                count(z[0]) / count(z[1])
            }
        };
        let (top, bottom, centre_cov) = (share(zone[0]), share(zone[1]), share(zone[2]));
        if zone.iter().any(|z| z[1] == 0) {
            return Err(Cannot::Failed(
                "the part has no vertices in some zone; too coarse to measure".into(),
            ));
        }
        Ok(Verdict {
            flagged: top < self.min_top || bottom < self.min_bottom || centre_cov > self.max_centre,
            readings: vec![
                ("top".into(), top),
                ("bottom".into(), bottom),
                ("centre".into(), centre_cov),
            ],
            note: format!("covered: top {top:.2}, bottom {bottom:.2}, centre {centre_cov:.2}"),
        })
    }
}

/// Closed edge loops inside the region that ring its centre about `axis`:
/// the topology an eye, a mouth or a headlamp needs to deform and hold
/// detail. Only quad loops count; a triangulated surface has none.
pub struct EdgeLoops {
    pub axis: V3,
    pub min_loops: f64,
}

impl Evaluator for EdgeLoops {
    fn evaluate(
        &self,
        mesh: &Mesh,
        region: &Region,
        _named: &BTreeMap<String, Region>,
    ) -> Result<Verdict, Cannot> {
        let ids = region.vertices(mesh)?;
        let centre = region
            .ball
            .map_or_else(|| centroid(&points(mesh, &ids)), |(c, _)| c);
        let axis = unit(self.axis).unwrap_or([0.0, 0.0, 1.0]);
        let mut seen: BTreeSet<[u64; 2]> = BTreeSet::new();
        let mut rings = 0usize;
        for edge in mesh.all_edges() {
            if seen.contains(&edge) || !ids.contains(&edge[0]) || !ids.contains(&edge[1]) {
                continue;
            }
            let Ok(found) = mesh.edge_loop(edge) else {
                continue;
            };
            seen.extend(found.iter().copied());
            let mut degree: BTreeMap<u64, usize> = BTreeMap::new();
            for e in &found {
                for v in e {
                    *degree.entry(*v).or_default() += 1;
                }
            }
            if found.len() < 3
                || degree.values().any(|d| *d != 2)
                || degree.keys().any(|v| !ids.contains(v))
            {
                continue;
            }
            // Winding about the axis through the centre.
            let angle = |v: u64| {
                let d = sub(
                    mesh.model.vertices.get(&v).copied().unwrap_or(centre),
                    centre,
                );
                let flat = sub(d, scale(axis, dot(d, axis)));
                let x = unit(cross(axis, [0.0, 1.0, 0.0])).unwrap_or([1.0, 0.0, 0.0]);
                dot(flat, cross(axis, x)).atan2(dot(flat, x))
            };
            // Edges are unordered: a single ring turns through 2π in total,
            // edge by edge, whatever the order they are visited in.
            let around: f64 = found
                .iter()
                .map(|e| {
                    let mut d = angle(e[1]) - angle(e[0]);
                    while d > std::f64::consts::PI {
                        d -= std::f64::consts::TAU;
                    }
                    while d < -std::f64::consts::PI {
                        d += std::f64::consts::TAU;
                    }
                    d.abs()
                })
                .sum();
            if (around - std::f64::consts::TAU).abs() < 0.5 {
                rings += 1;
            }
        }
        Ok(Verdict {
            flagged: count(rings) < self.min_loops,
            readings: vec![("rings".into(), count(rings))],
            note: format!(
                "{rings} closed edge loops ring the centre (min {})",
                self.min_loops
            ),
        })
    }
}

/// A point named by a region: its centroid, or its extreme vertex along an axis.
#[derive(Clone, Debug, PartialEq)]
struct Point {
    region: String,
    at: String,
    axis: usize,
}

impl Point {
    fn parse(v: &Value) -> Result<Self, String> {
        Ok(Self {
            region: v
                .get("region")
                .and_then(Value::as_str)
                .ok_or("a point names a region")?
                .to_owned(),
            at: v
                .get("at")
                .and_then(Value::as_str)
                .unwrap_or("centroid")
                .to_owned(),
            axis: v
                .get("axis")
                .and_then(Value::as_u64)
                .and_then(|a| usize::try_from(a).ok())
                .unwrap_or(1)
                .min(2),
        })
    }

    fn locate(&self, mesh: &Mesh, named: &BTreeMap<String, Region>) -> Result<V3, Cannot> {
        let region = named
            .get(&self.region)
            .ok_or_else(|| Cannot::Unmet(format!("no region {}", self.region)))?;
        let pts = points(mesh, &region.vertices(mesh)?);
        let pick = |better: fn(f64, f64) -> bool| {
            pts.iter()
                .copied()
                .reduce(|a, b| {
                    if better(b[self.axis], a[self.axis]) {
                        b
                    } else {
                        a
                    }
                })
                .unwrap_or([0.0; 3])
        };
        Ok(match self.at.as_str() {
            "max" => pick(|b, a| b > a),
            "min" => pick(|b, a| b < a),
            _ => centroid(&pts),
        })
    }
}

/// A signed distance between two points along one axis.
#[derive(Clone, Debug, PartialEq)]
struct Span {
    from: Point,
    to: Point,
    axis: usize,
    signed: bool,
}

impl Span {
    fn parse(v: &Value) -> Result<Self, String> {
        Ok(Self {
            from: Point::parse(v.get("from").ok_or("a span needs from")?)?,
            to: Point::parse(v.get("to").ok_or("a span needs to")?)?,
            axis: v
                .get("axis")
                .and_then(Value::as_u64)
                .and_then(|a| usize::try_from(a).ok())
                .unwrap_or(1)
                .min(2),
            signed: v.get("signed").and_then(Value::as_bool) == Some(true),
        })
    }

    fn measure(&self, mesh: &Mesh, named: &BTreeMap<String, Region>) -> Result<f64, Cannot> {
        let d = self.to.locate(mesh, named)?[self.axis] - self.from.locate(mesh, named)?[self.axis];
        Ok(if self.signed { d } else { d.abs() })
    }
}

/// One ratio of two spans, which must fall in `[min, max]`: an eye line at
/// half the head, a wheelbase over the length, a blade over the hub.
pub struct Proportion {
    of: Span,
    over: Span,
    pub min: f64,
    pub max: f64,
}

impl Evaluator for Proportion {
    fn evaluate(
        &self,
        mesh: &Mesh,
        _region: &Region,
        named: &BTreeMap<String, Region>,
    ) -> Result<Verdict, Cannot> {
        let over = self.over.measure(mesh, named)?;
        if over.abs() < 1e-12 {
            return Err(Cannot::Failed("the span to divide by is zero".into()));
        }
        let ratio = self.of.measure(mesh, named)? / over;
        Ok(Verdict {
            flagged: !(self.min..=self.max).contains(&ratio),
            readings: vec![("ratio".into(), ratio)],
            note: format!(
                "ratio {ratio:.3} (range {:.3} to {:.3})",
                self.min, self.max
            ),
        })
    }
}

/// The reference landmark rows (eyes, nose base, mouth, chin) the detail
/// metric finds in the mesh and its front reference: flagged when a
/// confidently found landmark is more than `tolerance` figure heights off.
pub struct Landmarks {
    pub reference: String,
    pub tolerance: f64,
    pub min_strength: f64,
}

impl Evaluator for Landmarks {
    fn evaluate(
        &self,
        mesh: &Mesh,
        region: &Region,
        _named: &BTreeMap<String, Region>,
    ) -> Result<Verdict, Cannot> {
        let part = region.whole_or_part()?;
        if !mesh.references.contains_key(&self.reference) {
            return Err(Cannot::Unmet(format!(
                "no reference called {}",
                self.reference
            )));
        }
        let s = mesh
            .reference_detail(&self.reference, part, &Window::default())
            .map_err(Cannot::Failed)?;
        let found: Vec<(&str, f64)> = s
            .landmarks
            .iter()
            .filter(|l| {
                l.reference_strength >= self.min_strength && l.mesh_strength >= self.min_strength
            })
            .filter_map(|l| l.delta.map(|d| (l.name, d)))
            .collect();
        if found.is_empty() {
            return Err(Cannot::Failed(
                "no landmark found with confidence in both images".into(),
            ));
        }
        let worst = found.iter().map(|(_, d)| d.abs()).fold(0.0, f64::max);
        Ok(Verdict {
            flagged: worst > self.tolerance,
            readings: found.iter().map(|(n, d)| ((*n).to_owned(), *d)).collect(),
            note: format!(
                "{} (figure heights, mesh minus reference)",
                found
                    .iter()
                    .map(|(n, d)| format!("{n} {d:+.3}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        })
    }
}
