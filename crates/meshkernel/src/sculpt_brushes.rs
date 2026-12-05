//! The clay brushes, the mask brush and refine-under-the-brush.
//!
//! Clay lays material up to a plane: the plane fitted under the brush (the
//! centroid and mean normal of the vertices in its circle) raised by the
//! strength. A vertex below that plane moves up toward it by its falloff
//! weight; one already above stays. So clay fills hollows and builds flat
//! layers instead of ballooning the way draw and inflate do; a negative
//! strength cuts down to a sunken plane instead.
//!
//! Clay strips is clay with a square tip laid along the stroke: the
//! falloff runs on the larger of the distances along and across the stroke,
//! so a stroke builds a band with straight sides, the usual tool for
//! blocking in planes (brow, cheekbone, jaw).
//!
//! The mask brush paints the paint mask instead of moving anything:
//! a positive strength protects, a negative one frees.

use std::collections::{BTreeMap, BTreeSet};

use crate::tip::Tip;
use crate::vec3::{add, centroid, cross, dot, length, scale, sub, unit, V3};
use crate::Mesh;

/// A vertex a dab may move: its id, position, unit normal and freedom
/// (`1 − mask`).
pub(crate) struct Candidate {
    pub id: u64,
    pub at: V3,
    pub normal: V3,
    pub free: f64,
}

/// How much wider than the radius a dab's search reaches: a square tip's
/// corners lie √2 radii out.
#[must_use]
pub(crate) fn reach(strips: bool) -> f64 {
    if strips {
        std::f64::consts::SQRT_2
    } else {
        1.0
    }
}

/// A unit vector across `n`, deterministic.
fn any_across(n: V3) -> V3 {
    let pick = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    unit(cross(n, pick)).unwrap_or([0.0, 0.0, 1.0])
}

/// The moves of one clay dab at `centre`. `along` is the stroke direction
/// (used by strips only; any vector, zero for none).
#[must_use]
pub(crate) fn clay_steps(
    cands: &[Candidate],
    centre: V3,
    radius: f64,
    strength: f64,
    along: V3,
    strips: bool,
    tip: &Tip,
) -> Vec<(u64, V3)> {
    let area: Vec<&Candidate> = cands
        .iter()
        .filter(|c| length(sub(c.at, centre)) < radius)
        .collect();
    if area.is_empty() || strength == 0.0 {
        return Vec::new();
    }
    let mid = centroid(&area.iter().map(|c| c.at).collect::<Vec<_>>());
    let Some(n) = unit(area.iter().fold([0.0; 3], |s, c| add(s, c.normal))) else {
        return Vec::new();
    };
    let forward = unit(sub(along, scale(n, dot(along, n)))).unwrap_or_else(|| any_across(n));
    let side = cross(n, forward);
    let limit = 2.0 * strength.abs();
    let mut out = Vec::new();
    for c in cands {
        let local = sub(c.at, centre);
        // A strip's weight is the tip's falloff across the stroke times the
        // square root of it along: a band whose sides fade with the tip
        // instead of a square with a step at its edge, whose ends stay
        // fuller so dabs along a path join up.
        let weight = if strips {
            if dot(local, n).abs() > radius {
                continue;
            }
            match (tip.weight(dot(local, side).abs(), radius), tip.weight(dot(local, forward).abs(), radius)) {
                (Some(across), Some(along)) => Some(across * along.sqrt()),
                _ => None,
            }
        } else {
            tip.weight(length(local), radius)
        };
        let Some(w) = weight else {
            continue;
        };
        let w = w * c.free;
        let gap = strength - dot(sub(c.at, mid), n);
        if w <= 0.0 || gap * strength.signum() <= 0.0 {
            continue;
        }
        out.push((c.id, scale(n, gap.clamp(-limit, limit) * w)));
    }
    out
}

/// One mask dab over `ids` (positions read from `mesh`): each mask value
/// moves `|strength| × weight` of the way to 1 (strength above 0) or to 0
/// (below). The mask itself is not obeyed. Returns how many changed.
pub(crate) fn mask_dab(mesh: &mut Mesh, ids: &[u64], centre: V3, radius: f64, strength: f64, tip: &Tip, value: Option<f64>) -> usize {
    let target = value.unwrap_or(if strength > 0.0 { 1.0 } else { 0.0 });
    let rate = strength.abs().min(1.0);
    let mut changed = 0;
    for v in ids {
        let Some(p) = mesh.model.vertices.get(v) else { continue };
        let Some(w) = tip.weight(length(sub(*p, centre)), radius) else { continue };
        let old = mesh.mask.get(v).copied().unwrap_or(0.0);
        mesh.set_mask(*v, old + (target - old) * rate * w);
        changed += 1;
    }
    changed
}

/// Distance from `p` to the segment `a`–`b`.
fn to_segment(p: V3, a: V3, b: V3) -> f64 {
    let ab = sub(b, a);
    let len2 = dot(ab, ab);
    let t = if len2 > 0.0 { (dot(sub(p, a), ab) / len2).clamp(0.0, 1.0) } else { 0.0 };
    length(sub(p, add(a, scale(ab, t))))
}

impl Mesh {
    /// A clay, clay strips or mask dab by the plain scan, over the selected
    /// vertices (every vertex when none are). `None` for other brushes.
    pub(crate) fn clay_or_mask(
        &mut self,
        kind: crate::deform_ops::Brush,
        centre: V3,
        radius: f64,
        strength: f64,
        along: V3,
        tip: &Tip,
        value: Option<f64>,
    ) -> Option<usize> {
        use crate::deform_ops::Brush;
        let scope = self.selection.vertices.clone();
        match kind {
            Brush::Mask => {
                let ids: Vec<u64> = if scope.is_empty() { self.model.vertices.keys().copied().collect() } else { scope.into_iter().collect() };
                Some(mask_dab(self, &ids, centre, radius, strength, tip, value))
            }
            Brush::Clay | Brush::ClayStrips => {
                let strips = kind == Brush::ClayStrips;
                let cands = self.clay_candidates(&scope, centre, radius * reach(strips));
                let steps = clay_steps(&cands, centre, radius, strength, along, strips, tip);
                for (v, step) in &steps {
                    let p = self.model.vertices[v];
                    self.model.vertices.insert(*v, add(p, *step));
                }
                Some(steps.len())
            }
            Brush::Inflate | Brush::Flatten | Brush::Pinch | Brush::Draw | Brush::Grab | Brush::Crease | Brush::Smooth | Brush::Relax | Brush::Taubin => None,
        }
    }

    /// The clay candidates within `reach × radius` of `centre` among `scope`
    /// (every vertex when empty), by the plain scan.
    pub(crate) fn clay_candidates(&self, scope: &BTreeSet<u64>, centre: V3, radius: f64) -> Vec<Candidate> {
        let ids: BTreeSet<u64> = self
            .model
            .vertices
            .iter()
            .filter(|(v, p)| (scope.is_empty() || scope.contains(*v)) && length(sub(**p, centre)) < radius)
            .map(|(v, _)| *v)
            .collect();
        let normals = self.normals_at(&ids);
        ids.iter()
            .map(|v| Candidate {
                id: *v,
                at: self.model.vertices[v],
                normal: normals.get(v).copied().unwrap_or([0.0; 3]),
                free: self.freedom(*v),
            })
            .collect()
    }

    /// Split every face near the stroke path (within `radius` of it) that
    /// has an edge longer than `longest`, over and over (at most eight
    /// rounds) until none has. New points take the mean mask of their
    /// neighbours. Returns how many vertices were added.
    ///
    /// # Errors
    /// A selection (the brush would not reach the new points), a length
    /// that is not positive, or a sculpt level (fixed topology).
    pub fn refine_along(&mut self, path: &[V3], radius: f64, longest: f64) -> Result<usize, String> {
        if !(longest.is_finite() && longest > 0.0) {
            return Err("refine is the longest edge allowed, above zero".into());
        }
        if !self.selection.vertices.is_empty() || !self.selection.faces.is_empty() {
            return Err("refine splits faces outside any selection; clear the selection and protect with lock or the mask".into());
        }
        let near = |p: V3| match path {
            [] => false,
            [one] => length(sub(p, *one)) <= radius,
            _ => path.windows(2).any(|w| to_segment(p, w[0], w[1]) <= radius),
        };
        let mode = self.selection.mode;
        let mut added = Vec::new();
        for _ in 0..8 {
            let chosen: BTreeSet<u64> = self
                .model
                .faces
                .iter()
                .filter(|(_, corners)| {
                    let pts: Vec<V3> = corners.iter().filter_map(|c| self.model.vertices.get(c).copied()).collect();
                    pts.iter().any(|p| near(*p))
                        && (0..pts.len()).any(|i| length(sub(pts[i], pts[(i + 1) % pts.len()])) > longest)
                })
                .map(|(f, _)| *f)
                .collect();
            if chosen.is_empty() {
                break;
            }
            self.selection.faces = chosen;
            let change = self.subdivide_selection();
            self.selection.vertices.clear();
            self.selection.edges.clear();
            self.selection.faces.clear();
            self.selection.mode = mode;
            added.extend(change?.added_vertices);
        }
        if !self.mask.is_empty() && !added.is_empty() {
            let fresh: BTreeSet<u64> = added.iter().copied().collect();
            let mut around: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
            for corners in self.model.faces.values() {
                for (i, a) in corners.iter().enumerate() {
                    let b = corners[(i + 1) % corners.len()];
                    if fresh.contains(a) && !fresh.contains(&b) {
                        around.entry(*a).or_default().push(b);
                    }
                }
            }
            for (v, near) in around {
                let mean = near.iter().map(|n| self.mask.get(n).copied().unwrap_or(0.0)).sum::<f64>()
                    / crate::reference::count(near.len());
                self.set_mask(v, mean);
            }
        }
        Ok(added.len())
    }

    /// [`Mesh::brush_stroke`] after splitting long edges under its path
    /// ([`Mesh::refine_along`] with the brush radius and jitter), so a
    /// stroke on coarse faces has points to move. Returns the dabs, the
    /// vertices touched and the vertices added.
    ///
    /// # Errors
    /// As [`Mesh::refine_along`] and [`Mesh::brush_stroke`].
    pub fn brush_stroke_refined(&mut self, stroke: &crate::multires::Stroke, longest: f64) -> Result<(usize, usize, usize), String> {
        let reach = stroke.radius * (reach(stroke.kind == crate::deform_ops::Brush::ClayStrips) + stroke.jitter * 1.8);
        let mut path = stroke.path.clone();
        let mut added = self.refine_along(&path, reach, longest)?;
        if let Some(axis) = stroke.mirror {
            for p in &mut path {
                p[axis] = -p[axis];
            }
            added += self.refine_along(&path, reach, longest)?;
        }
        let (dabs, touched) = self.brush_stroke(stroke)?;
        Ok((dabs, touched, added))
    }
}
