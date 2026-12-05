//! Pole and ring inspection. A feature (lips, an eye socket, a vent) needs
//! its edge rings to circle it and its poles (vertices that do not have four
//! edges) away from its border; a pole on the border pinches the rings and
//! shows up as a crease or a pucker once the border is moved. This reports
//! where the poles are, how far each is from the border, and whether the
//! rings stepped out from (and in from) the border keep the border's
//! topology, with the marks to draw over a region focus.

use std::collections::{BTreeMap, BTreeSet};

use crate::regions::Mark;
use crate::shade::Camera;
use crate::vec3::{dot, length, sub, V3};
use crate::Mesh;

/// A vertex without four edges, away from an open boundary.
#[derive(Clone, Debug, PartialEq)]
pub struct Pole {
    pub vertex: u64,
    pub position: V3,
    pub valence: usize,
    /// Distance to the nearest border edge, world units.
    pub border_distance: f64,
    pub on_border: bool,
    /// The pole lies on a face of the feature.
    pub inside: bool,
}

/// One ring stepped from the border: positive steps go out, negative in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ring {
    pub step: i64,
    /// Connected pieces of the ring.
    pub loops: usize,
    pub edges: Vec<[u64; 2]>,
    /// Ring vertices that touch more than two ring edges.
    pub pinched: usize,
    /// Poles lying on the ring.
    pub poles_on: Vec<u64>,
}

/// What distances and `on_border` are measured from.
#[derive(Clone, Debug, PartialEq)]
pub enum Border {
    /// The border of the feature faces themselves (a lasso's edge is not
    /// the feature's edge, so prefer one of the others when it is known).
    Selection,
    /// Marked edges, such as the feature lines of a lip border.
    Edges(Vec<[u64; 2]>),
    /// A traced outline in a view, `[right, up]` offsets, measured in that
    /// view (the border of a feature as drawn on a reference).
    Outline {
        camera: Camera,
        points: Vec<[f64; 2]>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct PoleReport {
    /// The border of the feature faces, drawn orange when another border
    /// is the reference.
    pub border: Vec<[u64; 2]>,
    /// The reference border distances were measured from, when not the
    /// selection's own.
    pub reference: Option<Border>,
    pub border_loops: usize,
    pub mean_edge: f64,
    pub poles: Vec<Pole>,
    pub rings: Vec<Ring>,
    /// Feature faces that are not quads.
    pub non_quads: usize,
    /// Every ring keeps the border's number of loops and none pinches.
    pub circles: bool,
}

type Edge = [u64; 2];

fn edge(a: u64, b: u64) -> Edge {
    if a < b {
        [a, b]
    } else {
        [b, a]
    }
}

fn components(edges: &[Edge]) -> (usize, usize) {
    let mut around: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for [a, b] in edges {
        around.entry(*a).or_default().push(*b);
        around.entry(*b).or_default().push(*a);
    }
    let pinched = around.values().filter(|n| n.len() > 2).count();
    let mut seen: BTreeSet<u64> = BTreeSet::new();
    let mut loops = 0;
    for start in around.keys() {
        if !seen.insert(*start) {
            continue;
        }
        loops += 1;
        let mut stack = vec![*start];
        while let Some(v) = stack.pop() {
            for n in around.get(&v).into_iter().flatten() {
                if seen.insert(*n) {
                    stack.push(*n);
                }
            }
        }
    }
    (loops, pinched)
}

fn segment_distance(p: V3, a: V3, b: V3) -> f64 {
    let ab = sub(b, a);
    let len2 = dot(ab, ab);
    let t = if len2 > 0.0 {
        (dot(sub(p, a), ab) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    length(sub(
        p,
        [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t],
    ))
}

impl Mesh {
    /// Edges used by exactly one face of `faces`.
    fn border_of(&self, faces: &BTreeSet<u64>) -> Vec<Edge> {
        let mut uses: BTreeMap<Edge, usize> = BTreeMap::new();
        for face in faces {
            if let Some(c) = self.model.faces.get(face) {
                for i in 0..c.len() {
                    *uses.entry(edge(c[i], c[(i + 1) % c.len()])).or_insert(0) += 1;
                }
            }
        }
        uses.into_iter()
            .filter(|(_, n)| *n == 1)
            .map(|(e, _)| e)
            .collect()
    }

    /// Inspect the poles and rings round `feature` (face ids). `rings` steps
    /// go out and in from the border; poles within `reach` edge lengths of
    /// the border are listed.
    ///
    /// # Errors
    /// An empty feature, or one with no border (the whole closed mesh).
    pub fn pole_report(
        &self,
        feature: &BTreeSet<u64>,
        rings: usize,
        reach: f64,
        reference: &Border,
    ) -> Result<PoleReport, String> {
        let border = self.border_of(feature);
        if feature.is_empty() || border.is_empty() {
            return Err("the feature needs faces with a border: select part of the surface".into());
        }
        let point = |v: u64| self.model.vertices.get(&v).copied().unwrap_or([0.0; 3]);
        let mut neighbours: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        let mut uses: BTreeMap<Edge, usize> = BTreeMap::new();
        for c in self.model.faces.values() {
            for i in 0..c.len() {
                let (a, b) = (c[i], c[(i + 1) % c.len()]);
                neighbours.entry(a).or_default().insert(b);
                neighbours.entry(b).or_default().insert(a);
                *uses.entry(edge(a, b)).or_insert(0) += 1;
            }
        }
        let open: BTreeSet<u64> = uses
            .iter()
            .filter(|(_, n)| **n == 1)
            .flat_map(|(e, _)| e.iter().copied())
            .collect();
        let poles: BTreeSet<u64> = neighbours
            .iter()
            .filter(|(v, n)| n.len() != 4 && !open.contains(v))
            .map(|(v, _)| *v)
            .collect();
        let lengths: Vec<f64> = border
            .iter()
            .map(|[a, b]| length(sub(point(*a), point(*b))))
            .collect();
        let mean_edge = lengths.iter().sum::<f64>()
            / f64::from(u32::try_from(lengths.len()).unwrap_or(1)).max(1.0);
        let on_border: BTreeSet<u64> = border.iter().flat_map(|e| e.iter().copied()).collect();
        let inside: BTreeSet<u64> = feature
            .iter()
            .filter_map(|f| self.model.faces.get(f))
            .flatten()
            .copied()
            .collect();
        if let Border::Edges(marked) = reference {
            if marked.is_empty() {
                return Err("no border edges are marked: use feature_mark first".into());
            }
        }
        if let Border::Outline { points, .. } = reference {
            if points.len() < 2 {
                return Err("the outline border needs at least two points".into());
            }
        }
        let distance_to = |v: u64| -> f64 {
            let p = point(v);
            match reference {
                Border::Selection => border
                    .iter()
                    .map(|[a, b]| segment_distance(p, point(*a), point(*b)))
                    .fold(f64::INFINITY, f64::min),
                Border::Edges(marked) => marked
                    .iter()
                    .map(|[a, b]| segment_distance(p, point(*a), point(*b)))
                    .fold(f64::INFINITY, f64::min),
                Border::Outline { camera, points } => {
                    let (right, up, _) = camera.axes();
                    let d = sub(p, camera.center);
                    let at = [dot(d, right), dot(d, up), 0.0];
                    points
                        .windows(2)
                        .map(|w| {
                            segment_distance(at, [w[0][0], w[0][1], 0.0], [w[1][0], w[1][1], 0.0])
                        })
                        .fold(f64::INFINITY, f64::min)
                }
            }
        };
        let mut listed: Vec<Pole> = poles
            .iter()
            .filter_map(|v| {
                let p = point(*v);
                let distance = distance_to(*v);
                (distance <= reach * mean_edge).then(|| Pole {
                    vertex: *v,
                    position: p,
                    valence: neighbours.get(v).map_or(0, BTreeSet::len),
                    border_distance: distance,
                    on_border: if matches!(reference, Border::Selection) {
                        on_border.contains(v)
                    } else {
                        distance < 0.5 * mean_edge
                    },
                    inside: inside.contains(v),
                })
            })
            .collect();
        listed.sort_by(|a, b| a.border_distance.total_cmp(&b.border_distance));
        let (border_loops, _) = components(&border);
        let touching = |set: &BTreeSet<u64>, verts: &BTreeSet<u64>| -> BTreeSet<u64> {
            self.model
                .faces
                .iter()
                .filter(|(f, c)| set.contains(f) || c.iter().any(|v| verts.contains(v)))
                .map(|(f, _)| *f)
                .collect()
        };
        let mut found: Vec<Ring> = Vec::new();
        let mut grown = feature.clone();
        for step in 1..=rings {
            let verts: BTreeSet<u64> = self.border_of(&grown).iter().flatten().copied().collect();
            grown = touching(&grown, &verts);
            found.push(self.ring_of(&grown, i64::try_from(step).unwrap_or(0), &poles));
        }
        let mut shrunk = feature.clone();
        for step in 1..=rings {
            let verts: BTreeSet<u64> = self.border_of(&shrunk).iter().flatten().copied().collect();
            shrunk = shrunk
                .iter()
                .filter(|f| {
                    self.model
                        .faces
                        .get(f)
                        .is_some_and(|c| !c.iter().any(|v| verts.contains(v)))
                })
                .copied()
                .collect();
            if shrunk.is_empty() {
                break;
            }
            found.push(self.ring_of(&shrunk, -i64::try_from(step).unwrap_or(0), &poles));
        }
        found.sort_by_key(|r| r.step);
        let circles = found
            .iter()
            .all(|r| r.loops == border_loops && r.pinched == 0)
            && components(&border).1 == 0;
        let non_quads = feature
            .iter()
            .filter(|f| self.model.faces.get(f).is_some_and(|c| c.len() != 4))
            .count();
        Ok(PoleReport {
            border,
            reference: (!matches!(reference, Border::Selection)).then(|| reference.clone()),
            border_loops,
            mean_edge,
            poles: listed,
            rings: found,
            non_quads,
            circles,
        })
    }

    fn ring_of(&self, faces: &BTreeSet<u64>, step: i64, poles: &BTreeSet<u64>) -> Ring {
        let edges = self.border_of(faces);
        let (loops, pinched) = components(&edges);
        let on: BTreeSet<u64> = edges.iter().flatten().copied().collect();
        Ring {
            step,
            loops,
            edges,
            pinched,
            poles_on: on.intersection(poles).copied().collect(),
        }
    }

    /// Marks to draw over a region focus: the border in red, rings in blue
    /// (out) and teal (in), poles as diamonds (valence 3 green, 5 yellow,
    /// 6 and up magenta; the ones on the border drawn twice as big).
    #[must_use]
    pub fn pole_marks(&self, camera: &Camera, report: &PoleReport) -> Vec<Mark> {
        let (right, up, _) = camera.axes();
        let flat = |p: V3| {
            let d = sub(p, camera.center);
            [dot(d, right), dot(d, up)]
        };
        let at = |v: u64| flat(self.model.vertices.get(&v).copied().unwrap_or([0.0; 3]));
        let mut marks: Vec<Mark> = Vec::new();
        for ring in &report.rings {
            let colour = if ring.step > 0 {
                [70, 120, 255]
            } else {
                [40, 190, 170]
            };
            marks.extend(
                ring.edges
                    .iter()
                    .map(|[a, b]| (vec![at(*a), at(*b)], false, colour)),
            );
        }
        let own = if report.reference.is_some() {
            [255, 150, 30]
        } else {
            [255, 40, 40]
        };
        marks.extend(
            report
                .border
                .iter()
                .map(|[a, b]| (vec![at(*a), at(*b)], false, own)),
        );
        match &report.reference {
            Some(Border::Edges(marked)) => marks.extend(
                marked
                    .iter()
                    .map(|[a, b]| (vec![at(*a), at(*b)], false, [255, 40, 40])),
            ),
            Some(Border::Outline { points, .. }) => {
                marks.push((points.clone(), false, [255, 40, 40]))
            }
            _ => {}
        }
        for pole in &report.poles {
            let c = flat(pole.position);
            let r = report.mean_edge * if pole.on_border { 0.5 } else { 0.25 };
            let colour = match pole.valence {
                3 => [60, 230, 90],
                5 => [255, 220, 40],
                _ => [255, 60, 255],
            };
            marks.push((
                vec![
                    [c[0] - r, c[1]],
                    [c[0], c[1] + r],
                    [c[0] + r, c[1]],
                    [c[0], c[1] - r],
                ],
                true,
                colour,
            ));
        }
        marks
    }
}
