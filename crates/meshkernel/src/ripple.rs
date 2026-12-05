//! A multi-scale ripple and banding measure for a surface.
//!
//! At each vertex and for each wavelength `r` it takes the angle between the
//! vertex normal and the mean normal of the scope's vertices within `r`. A
//! smooth surface has a normal close to its neighbourhood mean at every
//! scale; a ripple or a band of wavelength near `r` swings the normal back
//! and forth, so the angle is large at the scale that matches it. The ring
//! roughness (`roughness`) only compares a vertex with its one-ring, so it
//! sees spikes and pinches but not ripples spread over several rings: use
//! this for banding.

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{dot, sub};
use crate::Mesh;

/// One scale's numbers over the scope, in degrees.
#[derive(Clone, Debug)]
pub struct ScaleSummary {
    pub scale: f64,
    pub mean: f64,
    pub p95: f64,
    pub max: f64,
    /// The vertex with the largest angle and where it is.
    pub worst: Option<(u64, [f64; 3])>,
    /// How many vertices were scored at this scale (the rest were left out
    /// as intended form).
    pub scored: usize,
}

/// The measure over a scope.
#[derive(Clone, Debug)]
pub struct Ripple {
    pub scales: Vec<ScaleSummary>,
    /// Per vertex, one angle in degrees per scale.
    pub per_vertex: BTreeMap<u64, Vec<f64>>,
}

impl Ripple {
    /// The worst p95 over the scales: one number for "how rippled".
    #[must_use]
    pub fn index(&self) -> f64 {
        self.scales.iter().map(|s| s.p95).fold(0.0, f64::max)
    }

    /// The smallest scale at which the p95 exceeds `limit`: shorter ripples
    /// show at finer scales, longer ones only at coarser.
    #[must_use]
    pub fn finest_flagged(&self, limit: f64) -> Option<f64> {
        self.scales.iter().find(|s| s.p95 > limit).map(|s| s.scale)
    }
}

fn cell_of(p: [f64; 3], size: f64) -> [i64; 3] {
    let at = |v: f64| {
        format!("{:.0}", (v / size).floor())
            .parse::<i64>()
            .unwrap_or(0)
    };
    [at(p[0]), at(p[1]), at(p[2])]
}

impl Mesh {
    /// Surface area owned by each vertex (a share of each face it is in), so
    /// averages do not favour crowded regions such as poles.
    fn vertex_areas(&self) -> BTreeMap<u64, f64> {
        let mut areas: BTreeMap<u64, f64> = BTreeMap::new();
        for corners in self.model.faces.values() {
            let Some(first) = corners.first().and_then(|v| self.model.vertices.get(v)) else {
                continue;
            };
            let mut total = 0.0;
            for k in 1..corners.len().saturating_sub(1) {
                let (Some(b), Some(c)) = (
                    self.model.vertices.get(&corners[k]),
                    self.model.vertices.get(&corners[k + 1]),
                ) else {
                    continue;
                };
                let (e1, e2) = (sub(*b, *first), sub(*c, *first));
                let cross = [
                    e1[1] * e2[2] - e1[2] * e2[1],
                    e1[2] * e2[0] - e1[0] * e2[2],
                    e1[0] * e2[1] - e1[1] * e2[0],
                ];
                total += 0.5 * dot(cross, cross).sqrt();
            }
            let share = total / f64::from(u32::try_from(corners.len().max(1)).unwrap_or(1));
            for v in corners {
                *areas.entry(*v).or_insert(0.0) += share;
            }
        }
        areas
    }

    /// Ripple of the vertices in `scope` at each of `scales` (distances in
    /// world units). Neighbourhoods use every vertex of the mesh, so the edge
    /// of the scope does not bias the angle.
    #[must_use]
    pub fn ripple(&self, scope: &BTreeSet<u64>, scales: &[f64]) -> Ripple {
        self.ripple_excluding(scope, scales, &BTreeSet::new())
    }

    /// [`Mesh::ripple`] that leaves out intended form: at each scale, a
    /// vertex within that scale of any vertex in `seeds` (an opening's rim,
    /// a marked crease such as a lip parting) is not scored, because its
    /// neighbourhood holds the crease. Left-out angles read 0 in
    /// `per_vertex` and are not in the summaries.
    #[must_use]
    pub fn ripple_excluding(
        &self,
        scope: &BTreeSet<u64>,
        scales: &[f64],
        seeds: &BTreeSet<u64>,
    ) -> Ripple {
        let every: BTreeSet<u64> = self.model.vertices.keys().copied().collect();
        let normals = self.normals_at(&every);
        let areas = self.vertex_areas();
        let reach = scales.iter().copied().fold(1e-6, f64::max);
        let mut grid: BTreeMap<[i64; 3], Vec<u64>> = BTreeMap::new();
        for v in &every {
            if let Some(p) = self.model.vertices.get(v) {
                grid.entry(cell_of(*p, reach)).or_default().push(*v);
            }
        }
        let mut per_vertex: BTreeMap<u64, Vec<f64>> = BTreeMap::new();
        for v in scope {
            let (Some(at), Some(normal)) = (self.model.vertices.get(v), normals.get(v)) else {
                continue;
            };
            let home = cell_of(*at, reach);
            let mut near: Vec<(f64, [f64; 3])> = Vec::new(); // distance, area-weighted normal
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        for u in grid
                            .get(&[home[0] + dx, home[1] + dy, home[2] + dz])
                            .map_or(&[][..], |l| &l[..])
                        {
                            if let (Some(q), Some(m)) = (self.model.vertices.get(u), normals.get(u))
                            {
                                let gap = sub(*q, *at);
                                let w = areas.get(u).copied().unwrap_or(0.0);
                                near.push((dot(gap, gap).sqrt(), [m[0] * w, m[1] * w, m[2] * w]));
                            }
                        }
                    }
                }
            }
            let angles = scales
                .iter()
                .map(|r| {
                    let sum = near
                        .iter()
                        .filter(|(d, _)| d <= r)
                        .fold([0.0; 3], |a, (_, m)| {
                            [a[0] + m[0], a[1] + m[1], a[2] + m[2]]
                        });
                    let len = dot(sum, sum).sqrt();
                    if len < 1e-12 {
                        0.0
                    } else {
                        (dot(*normal, sum) / len)
                            .clamp(-1.0, 1.0)
                            .acos()
                            .to_degrees()
                    }
                })
                .collect();
            per_vertex.insert(*v, angles);
        }
        let mut seed_grid: BTreeMap<[i64; 3], Vec<[f64; 3]>> = BTreeMap::new();
        for v in seeds {
            if let Some(p) = self.model.vertices.get(v) {
                seed_grid.entry(cell_of(*p, reach)).or_default().push(*p);
            }
        }
        let mut masked: BTreeMap<u64, Vec<bool>> = BTreeMap::new();
        if !seed_grid.is_empty() {
            for (v, angles) in &mut per_vertex {
                let Some(at) = self.model.vertices.get(v) else {
                    continue;
                };
                let home = cell_of(*at, reach);
                let mut nearest = f64::MAX;
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        for dz in -1..=1 {
                            for q in seed_grid
                                .get(&[home[0] + dx, home[1] + dy, home[2] + dz])
                                .map_or(&[][..], |l| &l[..])
                            {
                                let gap = sub(*q, *at);
                                nearest = nearest.min(dot(gap, gap).sqrt());
                            }
                        }
                    }
                }
                let out: Vec<bool> = scales.iter().map(|r| nearest <= *r).collect();
                for (a, o) in angles.iter_mut().zip(&out) {
                    if *o {
                        *a = 0.0;
                    }
                }
                masked.insert(*v, out);
            }
        }
        let summary = scales
            .iter()
            .enumerate()
            .map(|(k, scale)| {
                let mut values: Vec<(f64, u64)> = per_vertex
                    .iter()
                    .filter(|(v, _)| !masked.get(*v).is_some_and(|m| m[k]))
                    .map(|(v, a)| (a[k], *v))
                    .collect();
                values.sort_by(|a, b| a.0.total_cmp(&b.0));
                let count = values.len();
                let mean = values.iter().map(|x| x.0).sum::<f64>()
                    / f64::from(u32::try_from(count.max(1)).unwrap_or(u32::MAX));
                let p95 = values
                    .get(count.saturating_sub(1) * 95 / 100)
                    .map_or(0.0, |x| x.0);
                let worst = values
                    .last()
                    .and_then(|(_, v)| self.model.vertices.get(v).map(|p| (*v, *p)));
                ScaleSummary {
                    scale: *scale,
                    mean,
                    p95,
                    max: values.last().map_or(0.0, |x| x.0),
                    worst,
                    scored: count,
                }
            })
            .collect();
        Ripple {
            scales: summary,
            per_vertex,
        }
    }
}
