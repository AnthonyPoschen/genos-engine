//! Multires: a subdivided sculpt level over the low mesh, and seeded brush
//! strokes along a path.
//!
//! `multires_add` keeps the current mesh as the low level and makes the high
//! level by Catmull-Clark subdivision. Sculpting happens on the high level.
//! The detail is stored as each high vertex's offset from where plain
//! subdivision of the low mesh puts it. Switch to the low level to change
//! proportions or the rig. When you switch back, the low mesh is subdivided
//! again and the offsets are added, so the sculpted detail follows the low
//! edits. The low mesh is the one to rig and animate; the high mesh is for
//! baking and close-ups.
//!
//! Offsets are converted through each rest vertex's orthonormal local surface
//! frame `(T, B, N)`, so sculpted detail turns cleanly with rotated or posed
//! low-level regions.

use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
use crate::deform_ops::closest_on_triangle;
use crate::deform_ops::{splitmix, Brush};
use crate::vec3::{add, cross, dot, length, lerp, newell, scale, sub, unit, V3};
use crate::Mesh;

/// Deterministic orthonormal local surface frame `(tangent, bitangent, normal)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceFrame {
    pub tangent: V3,
    pub bitangent: V3,
    pub normal: V3,
}

/// Build an orthonormal `(T, B, N)` frame at every vertex from smooth
/// area-weighted normals and the first non-degenerate incident edge.
#[must_use]
pub fn surface_frames(
    vertices: &BTreeMap<u64, V3>,
    faces: &BTreeMap<u64, Vec<u64>>,
) -> BTreeMap<u64, SurfaceFrame> {
    let mut normal_sum: BTreeMap<u64, V3> = vertices.keys().map(|&id| (id, [0.0; 3])).collect();
    let mut neighbors: BTreeMap<u64, BTreeSet<u64>> =
        vertices.keys().map(|&id| (id, BTreeSet::new())).collect();
    for corners in faces.values() {
        let pts: Vec<V3> = corners
            .iter()
            .filter_map(|v| vertices.get(v).copied())
            .collect();
        if pts.len() < 3 {
            continue;
        }
        let face_n = newell(&pts);
        for (i, &a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            if let Some(acc) = normal_sum.get_mut(&a) {
                *acc = add(*acc, face_n);
            }
            if let Some(set) = neighbors.get_mut(&a) {
                set.insert(b);
            }
            if let Some(set) = neighbors.get_mut(&b) {
                set.insert(a);
            }
        }
    }
    let mut frames = BTreeMap::new();
    for (&id, &pos) in vertices {
        let normal = normal_sum
            .get(&id)
            .copied()
            .and_then(unit)
            .unwrap_or([0.0, 1.0, 0.0]);
        let mut tangent = None;
        if let Some(nbrs) = neighbors.get(&id) {
            for &nbr in nbrs {
                if let Some(&q) = vertices.get(&nbr) {
                    let edge = sub(q, pos);
                    let proj = sub(edge, scale(normal, dot(edge, normal)));
                    if let Some(t) = unit(proj) {
                        tangent = Some(t);
                        break;
                    }
                }
            }
        }
        let tangent = tangent.unwrap_or_else(|| {
            let axis = if normal[0].abs() < 0.9 {
                [1.0, 0.0, 0.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            let proj = sub(axis, scale(normal, dot(axis, normal)));
            unit(proj).unwrap_or([1.0, 0.0, 0.0])
        });
        let bitangent = unit(cross(normal, tangent)).unwrap_or_else(|| cross(normal, tangent));
        frames.insert(
            id,
            SurfaceFrame {
                tangent,
                bitangent,
                normal,
            },
        );
    }
    frames
}

/// Express a world/object-space displacement in `frame`'s local `(du, dv, dn)`.
#[must_use]
pub fn to_tangent_space(delta: V3, frame: SurfaceFrame) -> [f64; 3] {
    [
        dot(delta, frame.tangent),
        dot(delta, frame.bitangent),
        dot(delta, frame.normal),
    ]
}

/// Reconstruct an object-space displacement from local `(du, dv, dn)` in `frame`.
#[must_use]
pub fn from_tangent_space(local: [f64; 3], frame: SurfaceFrame) -> V3 {
    add(
        add(
            scale(frame.tangent, local[0]),
            scale(frame.bitangent, local[1]),
        ),
        scale(frame.normal, local[2]),
    )
}

/// Which level the document is editing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Low,
    High,
}

impl Level {
    /// # Errors
    /// A name other than `low` or `high`.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "low" => Ok(Self::Low),
            "high" => Ok(Self::High),
            other => Err(format!("level is low or high, not {other}")),
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::High => "high",
        }
    }
}

/// The level that is not being edited, and what subdivision alone gives.
#[derive(Clone, Debug, PartialEq)]
pub struct Multires {
    pub levels: usize,
    pub active: Level,
    /// The level not being edited.
    pub other: Box<Mesh>,
    /// High-level positions from subdividing the low mesh alone.
    pub rest: BTreeMap<u64, V3>,
}

/// What `multires_info` reports.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub levels: usize,
    pub active: Level,
    pub low_vertices: usize,
    pub low_faces: usize,
    pub high_vertices: usize,
    pub high_faces: usize,
    /// The largest and mean sculpted offset on the high level.
    pub max_offset: f64,
    pub mean_offset: f64,
}

/// One stroke: dabs spaced along a path.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub kind: Brush,
    pub path: Vec<V3>,
    pub radius: f64,
    /// Strength at the start and the end of the path, eased between.
    pub strength: [f64; 2],
    /// Distance between dabs as a fraction of the radius.
    pub spacing: f64,
    /// Each dab's centre moves up to this fraction of the radius, seeded.
    pub jitter: f64,
    pub seed: u64,
    /// Move each dab's centre to the nearest point on the surface first.
    pub on_surface: bool,
    /// The grab offset for the whole stroke, shared over its dabs.
    pub delta: V3,
    /// Symmetry: after each dab, the same dab mirrored across this axis
    /// (0 is x, 1 is y, 2 is z) through the origin. A dab on the plane itself
    /// isn't repeated; a path that already crosses the plane is stroked twice
    /// near it.
    pub mirror: Option<usize>,
    /// Project each dab along a view instead of snapping it to the nearest
    /// surface: the direction toward the camera (as `render_view`'s yaw and
    /// pitch give it). The dab lands on the first surface seen from there; a
    /// dab that hits nothing is skipped. Overrides `on_surface`.
    pub project: Option<V3>,
    /// Each dab's falloff and feathering.
    pub tip: crate::tip::Tip,
    /// For a mask stroke, the target mask (0 to 1). `None` paints toward 1
    /// when strength is positive and toward 0 when it is negative.
    pub value: Option<f64>,
}

/// How much a stroke's centre line builds up per unit of dab strength:
/// every dab within the radius adds its weight at that distance, so dabs
/// `spacing × radius` apart stack to the sum of the tip's weights at
/// 0, ±step, ±2·step and so on. A draw or inflate stroke raises its centre
/// line by about strength × this; dividing a wanted height by it gives a
/// stroke whose height does not depend on the spacing.
#[must_use]
pub fn build_up(spacing: f64, tip: &crate::tip::Tip) -> f64 {
    if !(spacing.is_finite() && spacing > 0.0) {
        return 1.0;
    }
    let mut sum = tip.weight(0.0, 1.0).unwrap_or(0.0);
    let mut k = 1.0;
    while k * spacing < 1.0 {
        sum += 2.0 * tip.weight(k * spacing, 1.0).unwrap_or(0.0);
        k += 1.0;
    }
    sum.max(1e-12)
}

impl Mesh {
    fn without_multires(&self) -> Mesh {
        let mut copy = self.clone();
        copy.multires = None;
        copy
    }

    fn subdivided(low: &Mesh, levels: usize) -> Result<Mesh, String> {
        let mut high = low.without_multires();
        high.subdivide(levels, &[])?;
        Ok(high)
    }

    /// Add a sculpt level `levels` (1 to 4) of subdivision above this mesh and
    /// start editing it. On a mesh that already has one, raise it instead:
    /// the low mesh and the sculpted detail stay.
    ///
    /// # Errors
    /// Over 4 levels in all, editing the low level, or the subdivision is
    /// refused.
    pub fn multires_add(&mut self, levels: usize) -> Result<Info, String> {
        if self.multires.is_some() {
            return self.multires_raise(levels);
        }
        let low = self.without_multires();
        let high = Self::subdivided(&low, levels)?;
        let rest = high.model.vertices.clone();
        *self = high;
        self.multires = Some(Multires {
            levels,
            active: Level::High,
            other: Box::new(low),
            rest,
        });
        Ok(self
            .multires_info()
            .unwrap_or_else(|| unreachable_info(levels)))
    }

    /// Add `levels` more subdivision on top of an existing sculpt level,
    /// keeping the low mesh and the sculpted detail: the high mesh and its
    /// rest positions are both subdivided again, so the offsets carry over
    /// (smoothed onto the new vertices).
    fn multires_raise(&mut self, levels: usize) -> Result<Info, String> {
        let Some(old) = self.multires.take() else {
            return Err("no multires level to raise".into());
        };
        let (had, total) = (old.levels, old.levels + levels);
        let refuse = |me: &mut Self, old: Multires, why: String| {
            me.multires = Some(old);
            Err(why)
        };
        if old.active != Level::High {
            return refuse(
                self,
                old,
                "switch to multires_level high before raising it".into(),
            );
        }
        if !(1..=4).contains(&levels) || total > 4 {
            return refuse(
                self,
                old,
                format!("a multires level is 4 subdivisions at most; this one has {had}"),
            );
        }
        let high = self.without_multires();
        let mut rest_mesh = high.clone();
        rest_mesh.model.vertices.clone_from(&old.rest);
        let (new_high, new_rest) = match (
            Self::subdivided(&high, levels),
            Self::subdivided(&rest_mesh, levels),
        ) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(e), _) | (_, Err(e)) => return refuse(self, old, e),
        };
        let references = self.references.clone();
        *self = new_high;
        self.references = references;
        self.multires = Some(Multires {
            levels: total,
            active: Level::High,
            other: old.other,
            rest: new_rest.model.vertices,
        });
        Ok(self
            .multires_info()
            .unwrap_or_else(|| unreachable_info(total)))
    }

    /// Switch which level is edited.
    ///
    /// # Errors
    /// No multires, or the low mesh's faces changed since the high level was
    /// made, so the offsets no longer line up.
    pub fn multires_level(&mut self, level: Level) -> Result<Info, String> {
        let Some(multires) = self.multires.take() else {
            return Err("this mesh has no multires level; multires_add first".into());
        };
        if multires.active == level {
            self.multires = Some(multires);
            return self.multires_info().ok_or_else(|| "no multires".into());
        }
        let references = self.references.clone();
        let current = self.without_multires();
        let Multires {
            levels,
            other,
            rest,
            ..
        } = multires;
        let (next, rest) = match level {
            Level::Low => (*other, rest),
            Level::High => {
                let fresh = match Self::subdivided(&current, levels) {
                    Ok(fresh) => fresh,
                    Err(e) => {
                        *self = current;
                        self.multires = Some(Multires {
                            levels,
                            active: Level::Low,
                            other,
                            rest,
                        });
                        return Err(e);
                    }
                };
                if fresh.model.faces != other.model.faces {
                    let (high, fresh_rest) = reproject(&other, &rest, fresh);
                    *self = high;
                    self.references = references;
                    self.multires = Some(Multires {
                        levels,
                        active: level,
                        other: Box::new(current),
                        rest: fresh_rest,
                    });
                    return self.multires_info().ok_or_else(|| "no multires".into());
                }
                let old_frames = surface_frames(&rest, &other.model.faces);
                let new_frames = surface_frames(&fresh.model.vertices, &fresh.model.faces);
                let mut high = (*other).clone();
                for (id, p) in &mut high.model.vertices {
                    let base = fresh.model.vertices.get(id).copied().unwrap_or(*p);
                    let delta = rest.get(id).map_or([0.0; 3], |r| sub(*p, *r));
                    if length(delta) < 1e-15 {
                        *p = base;
                    } else if let (Some(&old_f), Some(&new_f)) =
                        (old_frames.get(id), new_frames.get(id))
                    {
                        let local = to_tangent_space(delta, old_f);
                        *p = add(base, from_tangent_space(local, new_f));
                    } else {
                        *p = add(base, delta);
                    }
                }
                high.model.weights.clone_from(&fresh.model.weights);
                high.model.bones.clone_from(&fresh.model.bones);
                (high, fresh.model.vertices)
            }
        };
        *self = next;
        self.references = references;
        self.multires = Some(Multires {
            levels,
            active: level,
            other: Box::new(current),
            rest,
        });
        self.multires_info().ok_or_else(|| "no multires".into())
    }

    /// Keep the high level as the mesh and drop the low level.
    ///
    /// # Errors
    /// No multires.
    pub fn multires_apply(&mut self) -> Result<(), String> {
        if self.multires.is_none() {
            return Err("this mesh has no multires level".into());
        }
        self.multires_level(Level::High)?;
        self.multires = None;
        Ok(())
    }

    /// Levels, counts and how far the sculpt moved the high level.
    #[must_use]
    pub fn multires_info(&self) -> Option<Info> {
        let m = self.multires.as_ref()?;
        let (low, high) = match m.active {
            Level::Low => (&self.model, &m.other.model),
            Level::High => (&m.other.model, &self.model),
        };
        let offsets: Vec<f64> = high
            .vertices
            .iter()
            .filter_map(|(id, p)| m.rest.get(id).map(|r| length(sub(*p, *r))))
            .collect();
        let max_offset = offsets.iter().copied().fold(0.0, f64::max);
        let mean_offset = if offsets.is_empty() {
            0.0
        } else {
            offsets.iter().sum::<f64>() / crate::reference::count(offsets.len())
        };
        Some(Info {
            levels: m.levels,
            active: m.active,
            low_vertices: low.vertices.len(),
            low_faces: low.faces.len(),
            high_vertices: high.vertices.len(),
            high_faces: high.faces.len(),
            max_offset,
            mean_offset,
        })
    }

    #[cfg(test)]
    pub(crate) fn nearest_surface(&self, point: V3) -> V3 {
        let mut best = point;
        let mut best_d = f64::INFINITY;
        for corners in self.model.faces.values() {
            let pts: Vec<V3> = corners
                .iter()
                .filter_map(|v| self.model.vertices.get(v).copied())
                .collect();
            for k in 1..pts.len().saturating_sub(1) {
                let q = closest_on_triangle(point, [pts[0], pts[k], pts[k + 1]]);
                let d = length(sub(q, point));
                if d < best_d {
                    best_d = d;
                    best = q;
                }
            }
        }
        best
    }

    /// Apply a stroke: dabs every `spacing × radius` along the path, with
    /// strength eased from start to end and a seeded jitter.
    ///
    /// # Errors
    /// An empty path, a radius or spacing that is not positive.
    pub fn brush_stroke(&mut self, stroke: &Stroke) -> Result<(usize, usize), String> {
        if stroke.mirror.is_some_and(|axis| axis > 2) {
            return Err("mirror is x, y or z".into());
        }
        if stroke.path.is_empty() {
            return Err("a stroke needs at least one path point".into());
        }
        if !(stroke.radius.is_finite() && stroke.radius > 0.0) {
            return Err("the brush radius is above zero".into());
        }
        if !(stroke.spacing.is_finite() && stroke.spacing > 0.0) {
            return Err("spacing is above zero".into());
        }
        let step = stroke.spacing * stroke.radius;
        // Each dab: centre, share of the path walked, and the direction of
        // its segment (a clay strip lies along it).
        let first = stroke
            .path
            .windows(2)
            .find_map(|w| crate::vec3::unit(sub(w[1], w[0])))
            .unwrap_or(stroke.delta);
        let mut dabs: Vec<(V3, f64, V3)> = vec![(stroke.path[0], 0.0, first)];
        let total: f64 = stroke
            .path
            .windows(2)
            .map(|w| length(sub(w[1], w[0])))
            .sum();
        let mut walked = 0.0;
        let mut carry = 0.0;
        for w in stroke.path.windows(2) {
            let seg = length(sub(w[1], w[0]));
            let mut at = step - carry;
            while at <= seg + 1e-12 && seg > 0.0 {
                let t = (walked + at) / total.max(1e-12);
                let along = crate::vec3::unit(sub(w[1], w[0])).unwrap_or(first);
                dabs.push((lerp(w[0], w[1], at / seg), t.min(1.0), along));
                at += step;
            }
            carry = seg - (at - step);
            walked += seg;
        }
        let count_dabs = dabs.len();
        let share = scale(stroke.delta, 1.0 / crate::reference::count(count_dabs));
        let mut state = stroke.seed;
        let (mut touched, mut applied) = (0, 0);
        let mut index = self.sculpt_index.take(self, stroke.radius);
        for (centre, t, along) in dabs {
            let share = if stroke.kind == crate::deform_ops::Brush::ClayStrips { along } else { share };
            let jitter = [
                splitmix(&mut state),
                splitmix(&mut state),
                splitmix(&mut state),
            ];
            let free = add(centre, scale(jitter, stroke.jitter * stroke.radius));
            let eased = t * t * (3.0 - 2.0 * t);
            let strength = stroke.strength[0] + (stroke.strength[1] - stroke.strength[0]) * eased;
            let mut each = vec![(free, share, stroke.project)];
            if let Some(axis) = stroke.mirror {
                if free[axis].abs() > 1e-9 {
                    let (mut across, mut moved, mut view) = (free, share, stroke.project);
                    across[axis] = -across[axis];
                    moved[axis] = -moved[axis];
                    if let Some(v) = view.as_mut() {
                        v[axis] = -v[axis];
                    }
                    each.push((across, moved, view));
                }
            }
            for (at, delta, view) in each {
                let c = match view {
                    Some(toward) => {
                        match self.cast_toward_indexed(&mut index, at, toward, stroke.radius) {
                            // A grazing hit sits on the silhouette, where the
                            // view says nothing about which face to brush.
                            Some(hit) if crate::vec3::dot(hit.normal, crate::vec3::unit(toward).unwrap_or(toward)).abs() >= GRAZE => hit.point,
                            _ => continue,
                        }
                    }
                    None if stroke.on_surface => {
                        self.nearest_surface_indexed(&mut index, at, stroke.radius)
                    }
                    None => at,
                };
                touched += self.brush_indexed(
                    &mut index,
                    (stroke.kind, c, stroke.radius, strength, delta),
                    &stroke.tip,
                    stroke.value,
                )?;
                applied += 1;
            }
        }
        let mut cache = std::mem::take(&mut self.sculpt_index);
        cache.keep(self, index, self.record.is_on());
        self.sculpt_index = cache;
        Ok((applied, touched))
    }
}

/// The least |cos| between a projected dab's view and the surface it hits
/// (about 75° off the view): dabs past it graze the silhouette and are skipped.
pub const GRAZE: f64 = 0.26;

/// The sculpted detail carried onto a sculpt level rebuilt after the low
/// mesh's topology changed. Plain subdivision puts an unchanged region's
/// vertices exactly where it did before, so each new vertex whose rest
/// position matches an old one, bit for bit, takes that vertex's offset;
/// the rest (a new part, or the ring around an edit) start unsculpted.
fn reproject(old: &Mesh, old_rest: &BTreeMap<u64, V3>, fresh: Mesh) -> (Mesh, BTreeMap<u64, V3>) {
    let bits = |p: &V3| [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()];
    let offsets: BTreeMap<[u64; 3], V3> = old_rest
        .iter()
        .filter_map(|(id, r)| old.model.vertices.get(id).map(|p| (bits(r), sub(*p, *r))))
        .collect();
    let rest = fresh.model.vertices.clone();
    let mut high = fresh;
    for p in high.model.vertices.values_mut() {
        if let Some(offset) = offsets.get(&bits(p)) {
            *p = add(*p, *offset);
        }
    }
    (high, rest)
}

fn unreachable_info(levels: usize) -> Info {
    Info {
        levels,
        active: Level::High,
        low_vertices: 0,
        low_faces: 0,
        high_vertices: 0,
        high_faces: 0,
        max_offset: 0.0,
        mean_offset: 0.0,
    }
}
