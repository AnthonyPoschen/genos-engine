//! An opt-in surface-quality evaluator: curvature noise, and stroke ridges
//! and crescents, scored against a profile the caller picks.
//!
//! It is a measuring tool, not a rule: nothing runs it by default, and what
//! counts as a fault depends on the asset. Organic skin should read smooth
//! between its features; a hard-surface part has deliberate creases and
//! panel lines; a stylised one sits between. The caller picks a profile or
//! gives its own thresholds, and scopes the measurement to a part, away from
//! excluded parts, or away from masked vertices, so intended creases,
//! wrinkles and hard edges are left out.
//!
//! Roughness at a vertex is the angle between its normal and the mean of its
//! neighbours' normals. That is a second difference: zero on a plane and on
//! an evenly curved surface (a sphere's neighbours tilt evenly around the
//! vertex), and large at a bump, a dent or a crease. Rough vertices that
//! join into a long thin run are a ridge (a stroke's edge); a ridge that
//! bows is a crescent (the rim of a broad dab); a short blob is a bump.

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{add, dot, length, scale, sub, unit, V3};
use crate::Mesh;

/// The organic profile's limit on band relief, degrees.
const BAND_ORGANIC: f64 = 0.6;

/// Thresholds for one kind of asset.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    /// A vertex rougher than this (degrees) is rough.
    pub rough_degrees: f64,
    /// The 95th percentile of roughness must stay under this (degrees).
    pub p95_degrees: f64,
    /// At most this many ridges, crescents and bumps.
    pub max_ridges: usize,
    pub max_crescents: usize,
    pub max_bumps: usize,
    /// Long runs (ridges) are allowed: creases and panel lines are meant.
    pub lines_allowed: bool,
    /// Band relief (degrees) over this makes a stripe; reported with the
    /// relief's 95th percentile, which a single broad form also raises.
    pub band_p95_degrees: f64,
    /// At most this many banded regions: three or more long stripes side
    /// by side, parallel, proud and sunk in turn, as rows of strokes leave
    /// them. One fold (a jaw line, a brow) is two stripes and never counts.
    pub max_bands: usize,
}

impl Profile {
    /// # Errors
    /// An unknown profile name.
    pub fn named(name: &str) -> Result<Self, String> {
        let make = |rough, p95, ridges, crescents, bumps, lines, bands, banded| Self {
            name: name.to_owned(),
            rough_degrees: rough,
            p95_degrees: p95,
            max_ridges: ridges,
            max_crescents: crescents,
            max_bumps: bumps,
            lines_allowed: lines,
            band_p95_degrees: bands,
            max_bands: banded,
        };
        match name {
            "organic" => Ok(make(3.0, 1.5, 0, 0, 2, false, BAND_ORGANIC, 0)),
            "stylised" => Ok(make(6.0, 3.0, 4, 1, 6, false, 2.0 * BAND_ORGANIC, 1)),
            "hard_surface" => Ok(make(
                10.0,
                45.0,
                usize::MAX,
                usize::MAX,
                4,
                true,
                90.0,
                usize::MAX,
            )),
            other => Err(format!(
                "profile is organic, stylised or hard_surface, not {other}"
            )),
        }
    }
}

/// Which vertices to measure.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scope {
    /// Only these (a part's vertices); every vertex when `None`.
    pub only: Option<BTreeSet<u64>>,
    /// Never these (excluded parts).
    pub without: BTreeSet<u64>,
    /// Leave out vertices masked over one half.
    pub skip_masked: bool,
    /// The size of lump to look for, in world units (0: 4% of the mesh's
    /// size): the skin is compared with a copy low-passed at that scale.
    pub scale: f64,
    /// Low-pass with plain Laplacian smoothing instead of Taubin's. Taubin
    /// keeps every form broader than its pass band, so slow ripples (bands
    /// many edges apart) survive in the copy and score as smooth; Laplacian
    /// removes them, but it also shrinks strongly curved forms, which then
    /// score as relief. Use it on broad skin (a cranium, cheeks), scoped
    /// away from the features.
    pub laplacian: bool,
    /// The wavelength of slow bands to look for (world units; 0: 14% of the
    /// mesh's size). Bands are relief against a copy smoothed at this
    /// scale, which keeps the form ([`Mesh::smooth_selection_to_scale`]).
    pub band_scale: f64,
}

/// One fault: what, where, and how bad.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    pub kind: &'static str,
    pub at: V3,
    pub part: Option<String>,
    pub vertices: usize,
    pub length: f64,
    /// The component's peak roughness, in degrees.
    pub peak_degrees: f64,
    pub severity: &'static str,
}

/// What the evaluator measured.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub profile: Profile,
    pub measured: usize,
    pub mean_degrees: f64,
    pub p95_degrees: f64,
    pub max_degrees: f64,
    pub rough: usize,
    pub ridges: usize,
    pub crescents: usize,
    pub bumps: usize,
    pub band_scale: f64,
    pub band_p95_degrees: f64,
    pub band_max_degrees: f64,
    /// Banded regions found (each three or more parallel stripes).
    pub bands: usize,
    pub pass: bool,
    /// Worst first, at most 12.
    pub faults: Vec<Fault>,
}

struct Bands {
    scale: f64,
    p95: f64,
    max: f64,
    of: BTreeMap<u64, f64>,
}

struct Shape {
    axis: V3,
    /// The normal of the best-fit plane: for a ring, its axis.
    thin: V3,
    /// A closed loop round a hole (a band right round a limb or a head):
    /// no point near its centre.
    ring: bool,
    length: f64,
    width: f64,
    sagitta: f64,
    centre: V3,
}

/// The `q` quantile of ascending `sorted`.
fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let last = sorted.len() - 1;
    let at = (q * crate::reference::count(last)).round();
    let mut k = 0;
    while k < last && crate::reference::count(k) < at {
        k += 1;
    }
    sorted[k]
}

/// Principal direction, length along it, width across it, and how far the
/// middle third bows off the line through the end thirds.
fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn shape(points: &[V3]) -> Shape {
    let n = crate::reference::count(points.len().max(1));
    let centre = scale(points.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / n);
    let mut cov = [[0.0; 3]; 3];
    for p in points {
        let d = sub(*p, centre);
        for (i, row) in cov.iter_mut().enumerate() {
            for (j, c) in row.iter_mut().enumerate() {
                *c += d[i] * d[j];
            }
        }
    }
    let mut axis = [1.0, 0.7, 0.3];
    for _ in 0..40 {
        let next = [dot(cov[0], axis), dot(cov[1], axis), dot(cov[2], axis)];
        axis = unit(next).unwrap_or([1.0, 0.0, 0.0]);
    }
    let big = dot(
        axis,
        [dot(cov[0], axis), dot(cov[1], axis), dot(cov[2], axis)],
    );
    let rest: Vec<V3> = (0..3)
        .map(|i| {
            let row = cov[i];
            sub(row, scale(axis, big * axis[i]))
        })
        .collect();
    let mut second = unit(cross(axis, [0.3, 1.0, 0.5])).unwrap_or([0.0, 1.0, 0.0]);
    for _ in 0..40 {
        let next = [
            dot(rest[0], second),
            dot(rest[1], second),
            dot(rest[2], second),
        ];
        let next = sub(next, scale(axis, dot(next, axis)));
        second = unit(next).unwrap_or(second);
    }
    let thin = unit(cross(axis, second)).unwrap_or([0.0, 0.0, 1.0]);
    let spread: Vec<f64> = points.iter().map(|p| length(sub(*p, centre))).collect();
    let mean_spread = spread.iter().sum::<f64>() / n;
    let ring = points.len() >= 12
        && spread.iter().copied().fold(f64::INFINITY, f64::min) > 0.5 * mean_spread;
    let along: Vec<f64> = points.iter().map(|p| dot(sub(*p, centre), axis)).collect();
    let (lo, hi) = along
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), t| {
            (a.min(*t), b.max(*t))
        });
    let across = |p: &V3, t: f64| length(sub(sub(*p, centre), scale(axis, t)));
    let width = 2.0
        * (points
            .iter()
            .zip(&along)
            .map(|(p, t)| across(p, *t).powi(2))
            .sum::<f64>()
            / n)
            .sqrt();
    let third = (hi - lo) / 3.0;
    let mean_of = |keep: &dyn Fn(f64) -> bool| {
        let chosen: Vec<V3> = points
            .iter()
            .zip(&along)
            .filter(|(_, t)| keep(**t))
            .map(|(p, _)| *p)
            .collect();
        let k = crate::reference::count(chosen.len().max(1));
        (
            scale(chosen.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / k),
            chosen.is_empty(),
        )
    };
    let (start, e1) = mean_of(&|t| t < lo + third);
    let (end, e2) = mean_of(&|t| t > hi - third);
    let (middle, e3) = mean_of(&|t| t >= lo + third && t <= hi - third);
    let sagitta = if e1 || e2 || e3 {
        0.0
    } else {
        let line = sub(end, start);
        let l = length(line).max(1e-12);
        let dir = scale(line, 1.0 / l);
        let off = sub(middle, start);
        length(sub(off, scale(dir, dot(off, dir))))
    };
    Shape {
        axis,
        thin,
        ring,
        length: hi - lo,
        width,
        sagitta,
        centre,
    }
}

impl Mesh {
    /// The default scale: 4% of the mesh's bounding-box diagonal.
    #[must_use]
    pub fn default_quality_scale(&self) -> f64 {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in self.model.vertices.values() {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if lo[0] > hi[0] {
            return 0.0;
        }
        0.04 * length(sub(hi, lo))
    }

    /// Relief per vertex at `scale`, as a slope in degrees: the surface is
    /// compared with a copy low-passed at that scale (Taubin-smoothed for
    /// about `(scale / edge)²` passes, which removes lumps up to the scale and
    /// keeps broader forms and their size). The residual height `r` along
    /// the copy's normal becomes the slope `atan(|r| / (scale / 2))` of a
    /// bump that high and that wide. 0 means the default scale.
    #[must_use]
    pub fn roughness_at(&self, scale_of: f64, laplacian: bool) -> BTreeMap<u64, f64> {
        let scale_of = if scale_of > 0.0 {
            scale_of
        } else {
            self.default_quality_scale()
        };
        let ring = self.roughness();
        let edge = self.mean_edge().max(1e-12);
        let mut passes = 1u32;
        while passes < 3000 && f64::from(passes) < (scale_of / edge).powi(2) {
            passes += 1;
        }
        let mut low = self.clone();
        low.mask.clear();
        low.selection.vertices = ring.keys().copied().collect();
        let mut left = passes;
        while left > 0 {
            let now = left.min(100);
            let mode = if laplacian {
                crate::SmoothMode::Laplacian
            } else {
                crate::SmoothMode::Taubin
            };
            let _ = low.smooth_selection_as(0.5, now, mode);
            left -= now;
        }
        let all: BTreeSet<u64> = ring.keys().copied().collect();
        let there = low.normals_at(&all);
        let half = (scale_of * 0.5).max(1e-12);
        let signed: BTreeMap<u64, f64> = all
            .iter()
            .filter_map(|v| {
                let n = there.get(v)?;
                Some((
                    *v,
                    dot(sub(self.model.vertices[v], low.model.vertices[v]), *n),
                ))
            })
            .collect();
        // The residual's own slow trend (a Laplacian copy's even shrink over
        // a curved form) is smoothed out of it the same number of passes, so
        // only relief at the scale is left.
        let trend = self.diffused(&signed, passes);
        signed
            .iter()
            .map(|(v, r)| {
                let relief = r - trend.get(v).copied().unwrap_or(0.0);
                (*v, (relief.abs() / half).atan().to_degrees())
            })
            .collect()
    }

    /// The default band scale: 14% of the bounding-box diagonal.
    #[must_use]
    pub fn default_band_scale(&self) -> f64 {
        self.default_quality_scale() / 0.04 * 0.14
    }

    /// Band relief per vertex, as a slope in degrees: the surface against a
    /// copy smoothed below the wavelength `scale` (0: the default) in a way
    /// that keeps broad forms ([`Mesh::smooth_selection_to_scale`] with
    /// Taubin), so what is left is the slow waves a stroke row or a sweep
    /// leaves; `atan(|r| / (scale / 2))`.
    #[must_use]
    pub fn band_relief(&self, scale_of: f64) -> BTreeMap<u64, f64> {
        self.band_relief_signed(scale_of)
            .into_iter()
            .map(|(v, d)| (v, d.abs()))
            .collect()
    }

    /// [`Mesh::band_relief`] with its sign: above 0 stands proud of the
    /// smoothed copy, below 0 sinks into it.
    #[must_use]
    pub fn band_relief_signed(&self, scale_of: f64) -> BTreeMap<u64, f64> {
        let scale_of = if scale_of > 0.0 {
            scale_of
        } else {
            self.default_band_scale()
        };
        let mut low = self.clone();
        low.mask.clear();
        low.selection.vertices = low.model.vertices.keys().copied().collect();
        let Ok(steps) = low.smooth_selection_to_scale(scale_of, crate::SmoothMode::Taubin) else {
            return BTreeMap::new();
        };
        let all: BTreeSet<u64> = self.model.vertices.keys().copied().collect();
        let there = low.normals_at(&all);
        let half = (scale_of * 0.5).max(1e-12);
        let signed: BTreeMap<u64, f64> = all
            .iter()
            .filter_map(|v| {
                let n = there.get(v)?;
                Some((
                    *v,
                    dot(sub(self.model.vertices[v], low.model.vertices[v]), *n),
                ))
            })
            .collect();
        // What the copy lost evenly over a broad curve (a sphere's slight
        // shrink) is slow; it is smoothed out of the residual the same way,
        // leaving the waves.
        let trend = low.smoothed_values(&signed, steps);
        signed
            .iter()
            .map(|(v, r)| {
                let relief = r - trend.get(v).copied().unwrap_or(0.0);
                (*v, (relief / half).atan().to_degrees())
            })
            .collect()
    }

    /// Ring roughness in degrees per vertex: the angle between a vertex
    /// normal and the mean of its neighbours' (open-edge vertices left out).
    /// It finds spikes and pinches, and it grows on a coarse mesh.
    #[must_use]
    pub fn roughness(&self) -> BTreeMap<u64, f64> {
        let mut around: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        let mut uses: BTreeMap<[u64; 2], usize> = BTreeMap::new();
        for corners in self.model.faces.values() {
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
            }
        }
        let mut open = BTreeSet::new();
        for (e, n) in &uses {
            around.entry(e[0]).or_default().push(e[1]);
            around.entry(e[1]).or_default().push(e[0]);
            if *n != 2 {
                open.insert(e[0]);
                open.insert(e[1]);
            }
        }
        let all: BTreeSet<u64> = self.model.vertices.keys().copied().collect();
        let normals = self.normals_at(&all);
        around
            .iter()
            .filter(|(v, _)| !open.contains(v))
            .filter_map(|(v, near)| {
                let n = normals.get(v)?;
                let mean = unit(
                    near.iter()
                        .filter_map(|u| normals.get(u))
                        .fold([0.0; 3], |a, m| add(a, *m)),
                )?;
                Some((*v, dot(*n, mean).clamp(-1.0, 1.0).acos().to_degrees()))
            })
            .collect()
    }

    /// Measure surface quality inside `scope` against `profile`.
    #[must_use]
    pub fn surface_quality(&self, profile: &Profile, scope: &Scope) -> Report {
        let inside = |v: &u64| {
            scope.only.as_ref().is_none_or(|o| o.contains(v))
                && !scope.without.contains(v)
                && !(scope.skip_masked && self.mask.get(v).copied().unwrap_or(0.0) > 0.5)
        };
        let rough_of: BTreeMap<u64, f64> = self
            .roughness_at(scope.scale, scope.laplacian)
            .into_iter()
            .filter(|(v, _)| inside(v))
            .collect();
        let mut sorted: Vec<f64> = rough_of.values().copied().collect();
        sorted.sort_by(f64::total_cmp);
        let measured = sorted.len();
        let mean_degrees = sorted.iter().sum::<f64>() / crate::reference::count(measured.max(1));
        let rough: BTreeSet<u64> = rough_of
            .iter()
            .filter(|(_, r)| **r > profile.rough_degrees)
            .map(|(v, _)| *v)
            .collect();
        let edge = self.mean_edge();
        let mut faults = Vec::new();
        let (mut ridges, mut crescents, mut bumps) = (0, 0, 0);
        for group in self.groups(&rough) {
            if group.len() < 3 {
                continue;
            }
            let points: Vec<V3> = group.iter().map(|v| self.model.vertices[v]).collect();
            let s = shape(&points);
            let peak = group
                .iter()
                .filter_map(|v| rough_of.get(v))
                .copied()
                .fold(0.0, f64::max);
            let long = s.length > 4.0 * s.width.max(edge) && s.length > 4.0 * edge;
            let kind = if long && s.sagitta > 0.12 * s.length {
                crescents += 1;
                "crescent"
            } else if long {
                ridges += 1;
                "ridge"
            } else {
                bumps += 1;
                "bump"
            };
            if long && profile.lines_allowed {
                continue;
            }
            let ratio = peak / profile.rough_degrees;
            faults.push(Fault {
                kind,
                at: s.centre,
                part: self.smallest_part_with(group[0]),
                vertices: group.len(),
                length: s.length,
                peak_degrees: peak,
                severity: if ratio > 3.0 || group.len() > 60 {
                    "high"
                } else if ratio > 1.8 || group.len() > 20 {
                    "med"
                } else {
                    "low"
                },
            });
        }
        faults.sort_by(|a, b| {
            let w = |f: &Fault| crate::reference::count(f.vertices) * f.peak_degrees;
            w(b).total_cmp(&w(a))
        });
        faults.truncate(12);
        let bands = self.bands_in(scope, &inside);
        let banding = self.band_faults(&bands.of, profile.band_p95_degrees, bands.scale);
        let band_count = banding.len();
        if !profile.lines_allowed {
            faults.extend(banding);
            faults.truncate(12);
        }
        let (band_scale, band_p95_degrees, band_max) = (bands.scale, bands.p95, bands.max);
        let p95_degrees = quantile(&sorted, 0.95);
        let pass = p95_degrees <= profile.p95_degrees
            && (profile.lines_allowed
                || (ridges <= profile.max_ridges && crescents <= profile.max_crescents))
            && bumps <= profile.max_bumps
            && (profile.lines_allowed || band_count <= profile.max_bands);
        Report {
            profile: profile.clone(),
            measured,
            mean_degrees,
            p95_degrees,
            max_degrees: sorted.last().copied().unwrap_or(0.0),
            rough: rough.len(),
            ridges,
            crescents,
            bumps,
            band_scale,
            band_p95_degrees,
            band_max_degrees: band_max,
            bands: band_count,
            pass,
            faults,
        }
    }

    /// Band relief at the scope's band scale, inside the scope.
    fn bands_in(&self, scope: &Scope, inside: &dyn Fn(&u64) -> bool) -> Bands {
        let scale = if scope.band_scale > 0.0 {
            scope.band_scale
        } else {
            self.default_band_scale()
        };
        let of: BTreeMap<u64, f64> = self
            .band_relief_signed(scale)
            .into_iter()
            .filter(|(v, _)| inside(v))
            .collect();
        let mut sorted: Vec<f64> = of.values().map(|d| d.abs()).collect();
        sorted.sort_by(f64::total_cmp);
        Bands {
            scale,
            p95: quantile(&sorted, 0.95),
            max: sorted.last().copied().unwrap_or(0.0),
            of,
        }
    }

    /// Banded regions: stripes are runs of 20 or more vertices whose
    /// relief is over `over` degrees proud, or under −`over` sunk, and at
    /// least 2.5 times as long as wide, or closed rings (a band right round
    /// a limb or a head). Stripes of opposite sign, parallel
    /// (axes within about 35°) and within 1.5 × `scale` of each other are
    /// neighbours; a chain of three or more is one banded region, the way
    /// rows of strokes leave them. Biggest first, at most 6.
    fn band_faults(&self, signed: &BTreeMap<u64, f64>, over: f64, scale_of: f64) -> Vec<Fault> {
        let mut stripes: Vec<(bool, Shape, usize, f64)> = Vec::new();
        for (proud, sign) in [(true, 1.0), (false, -1.0)] {
            let hot: BTreeSet<u64> = signed
                .iter()
                .filter(|(_, d)| **d * sign > over)
                .map(|(v, _)| *v)
                .collect();
            for g in self.groups(&hot) {
                if g.len() < 20 {
                    continue;
                }
                let points: Vec<V3> = g.iter().map(|v| self.model.vertices[v]).collect();
                let s = shape(&points);
                if s.length < 2.5 * s.width && !s.ring {
                    continue;
                }
                let peak = g
                    .iter()
                    .filter_map(|v| signed.get(v))
                    .map(|d| d.abs())
                    .fold(0.0, f64::max);
                stripes.push((proud, s, g.len(), peak));
            }
        }
        let near = |a: usize, b: usize| {
            let (sa, x, _, _) = &stripes[a];
            let (sb, y, _, _) = &stripes[b];
            let parallel = if x.ring && y.ring {
                dot(x.thin, y.thin).abs() > 0.8
            } else {
                dot(x.axis, y.axis).abs() > 0.8
            };
            sa != sb && parallel && length(sub(x.centre, y.centre)) < 1.5 * scale_of
        };
        let mut seen = vec![false; stripes.len()];
        let mut out = Vec::new();
        for start in 0..stripes.len() {
            if seen[start] {
                continue;
            }
            seen[start] = true;
            let mut chain = vec![start];
            let mut k = 0;
            while k < chain.len() {
                let from = chain[k];
                for (other, done) in seen.iter_mut().enumerate() {
                    if !*done && near(from, other) {
                        *done = true;
                        chain.push(other);
                    }
                }
                k += 1;
            }
            if chain.len() < 3 {
                continue;
            }
            let vertices: usize = chain.iter().map(|i| stripes[*i].2).sum();
            let n = crate::reference::count(chain.len());
            let at = scale(
                chain
                    .iter()
                    .fold([0.0; 3], |a, i| add(a, stripes[*i].1.centre)),
                1.0 / n,
            );
            out.push(Fault {
                kind: "band",
                at,
                part: None,
                vertices,
                length: chain
                    .iter()
                    .map(|i| stripes[*i].1.length)
                    .fold(0.0, f64::max),
                peak_degrees: chain.iter().map(|i| stripes[*i].3).fold(0.0, f64::max),
                severity: if chain.len() > 5 {
                    "high"
                } else if chain.len() > 3 {
                    "med"
                } else {
                    "low"
                },
            });
        }
        out.sort_by_key(|f| std::cmp::Reverse(f.vertices));
        out.truncate(6);
        out
    }

    /// The connected runs of `rough` vertices, each in id order of discovery.
    fn groups(&self, rough: &BTreeSet<u64>) -> Vec<Vec<u64>> {
        let mut around: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for e in self.all_edges() {
            if rough.contains(&e[0]) && rough.contains(&e[1]) {
                around.entry(e[0]).or_default().push(e[1]);
                around.entry(e[1]).or_default().push(e[0]);
            }
        }
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for &start in rough {
            if !seen.insert(start) {
                continue;
            }
            let mut group = vec![start];
            let mut k = 0;
            while k < group.len() {
                for &u in around.get(&group[k]).map_or(&[][..], Vec::as_slice) {
                    if seen.insert(u) {
                        group.push(u);
                    }
                }
                k += 1;
            }
            out.push(group);
        }
        out
    }

    /// `values` averaged with their edge neighbours' (half way) `passes`
    /// times.
    fn diffused(&self, values: &BTreeMap<u64, f64>, passes: u32) -> BTreeMap<u64, f64> {
        let mut around: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for e in self.all_edges() {
            if values.contains_key(&e[0]) && values.contains_key(&e[1]) {
                around.entry(e[0]).or_default().push(e[1]);
                around.entry(e[1]).or_default().push(e[0]);
            }
        }
        let mut now = values.clone();
        for _ in 0..passes {
            now = now
                .iter()
                .map(|(v, x)| {
                    let near = around.get(v).map_or(&[][..], Vec::as_slice);
                    if near.is_empty() {
                        return (*v, *x);
                    }
                    let mean = near.iter().map(|u| now[u]).sum::<f64>()
                        / crate::reference::count(near.len());
                    (*v, x + 0.5 * (mean - x))
                })
                .collect();
        }
        now
    }

    pub(crate) fn mean_edge(&self) -> f64 {
        let edges = self.all_edges();
        let total: f64 = edges
            .iter()
            .filter_map(|e| {
                Some(length(sub(
                    *self.model.vertices.get(&e[0])?,
                    *self.model.vertices.get(&e[1])?,
                )))
            })
            .sum();
        total / crate::reference::count(edges.len().max(1))
    }

    fn smallest_part_with(&self, vertex: u64) -> Option<String> {
        self.parts
            .values()
            .filter(|p| p.vertices.contains(&vertex))
            .min_by_key(|p| p.vertices.len())
            .map(|p| p.name.clone())
    }
}

impl Mesh {
    /// A heat map of `values` (0 to `top` and over) on the grey-clay render:
    /// clay where the value is 0, through yellow to red at `top`.
    #[must_use]
    pub fn heat_png(
        &self,
        camera: &crate::shade::Camera,
        size: usize,
        values: &BTreeMap<u64, f64>,
        top: f64,
    ) -> Vec<u8> {
        let clay = self.shade(camera, size, false);
        let (right, up, toward) = camera.axes();
        let half = crate::reference::count(size) / 2.0;
        let mut heat = crate::shade::Shaded {
            width: size,
            height: size,
            covered: vec![false; size * size],
            shade: vec![0.0; size * size],
            normal: vec![[0.0; 3]; size * size],
            depth: vec![f64::NEG_INFINITY; size * size],
            backfacing: 0,
        };
        let mut facing = vec![true; size * size];
        let top = top.max(1e-12);
        // Each corner carries (h, 1 − h, 0): interpolation keeps x + y = 1,
        // and normalising keeps x / y, so h comes back per pixel.
        let carry = |v: &u64| {
            let h = (values.get(v).copied().unwrap_or(0.0) / top).clamp(0.0, 1.0);
            [h, 1.0 - h, 0.0]
        };
        for corners in self.model.faces.values() {
            let s: Vec<([f64; 3], V3)> = corners
                .iter()
                .filter_map(|v| {
                    let d = sub(*self.model.vertices.get(v)?, camera.center);
                    Some((
                        [
                            half + dot(d, right) / camera.extent * half,
                            half - dot(d, up) / camera.extent * half,
                            dot(d, toward),
                        ],
                        carry(v),
                    ))
                })
                .collect();
            for k in 1..s.len().saturating_sub(1) {
                crate::shade::raster(&mut heat, &mut facing, [s[0], s[k], s[k + 1]]);
            }
        }
        let mut rgb = Vec::with_capacity(size * size * 3);
        for i in 0..size * size {
            if !clay.covered[i] {
                rgb.extend_from_slice(&[30, 32, 38]);
                continue;
            }
            let [hot, cold, _] = heat.normal[i];
            let h = if hot + cold > 1e-12 {
                hot / (hot + cold)
            } else {
                0.0
            };
            let g = clay.shade[i] * 255.0;
            let warm = if h < 0.5 {
                [255.0, 230.0, 60.0]
            } else {
                [235.0, 40.0, 30.0]
            };
            let t = if h < 0.5 { h * 2.0 } else { (h - 0.5) * 2.0 };
            let from = if h < 0.5 {
                [g, g * 0.98, g * 0.95]
            } else {
                [255.0, 230.0, 60.0]
            };
            let mix = |k: usize| from[k] + (warm[k] - from[k]) * t;
            let shade = if h < 0.5 { 1.0 } else { clay.shade[i].max(0.5) };
            rgb.extend_from_slice(&[
                crate::shade::byte(mix(0) * shade),
                crate::shade::byte(mix(1) * shade),
                crate::shade::byte(mix(2) * shade),
            ]);
        }
        crate::raster::png(&rgb, size, size)
    }
}
