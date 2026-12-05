//! Edits in the selection's own frame, for limbs and kit that do not lie on
//! the world axes: scale along any axes, taper along an axis, mirror across
//! any plane; and copying skin weights from one part onto another.

use std::collections::BTreeSet;

use crate::deform_ops::closest_on_triangle;
use crate::select::{Pivot, Proportional};
use genos_meshcheck::model::Influence;
use crate::vec3::{add, cross, dot, length, scale, sub, unit, V3};
use crate::{Change, Mesh};

/// Up to three axes made orthonormal in the order given (Gram-Schmidt),
/// completed with perpendiculars when fewer than three are given.
///
/// # Errors
/// No axis, more than three, or one that lies along the axes before it.
pub fn frame_of(axes: &[V3]) -> Result<[V3; 3], String> {
    if axes.is_empty() || axes.len() > 3 {
        return Err("axes is one to three directions".into());
    }
    let mut frame: Vec<V3> = Vec::with_capacity(3);
    for (i, axis) in axes.iter().enumerate() {
        let mut v = *axis;
        for e in &frame {
            v = sub(v, scale(*e, dot(v, *e)));
        }
        frame.push(unit(v).ok_or_else(|| format!("axis {i} has no length, or lies along the axes before it"))?);
    }
    if frame.len() == 1 {
        let a = frame[0];
        let helper = if a[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let b = unit(cross(a, helper)).ok_or("no perpendicular found")?;
        frame.push(b);
    }
    if frame.len() == 2 {
        let c = unit(cross(frame[0], frame[1])).ok_or("no perpendicular found")?;
        frame.push(c);
    }
    Ok([frame[0], frame[1], frame[2]])
}

impl Mesh {
    /// Scale the selection by `factor[i]` along `frame[i]` about `pivot`:
    /// a hand flattened across its palm or a limb thinned across its
    /// length, with no rotate there and back.
    ///
    /// # Errors
    /// As [`Mesh::transform_selection`], or a factor that is not finite.
    pub fn scale_selection_in(
        &mut self,
        frame: [V3; 3],
        factor: V3,
        pivot: Pivot,
        proportional: Option<Proportional>,
    ) -> Result<(), String> {
        if factor.iter().any(|f| !f.is_finite()) {
            return Err("the scale factor is finite".into());
        }
        let c = self.pivot_point(pivot);
        self.transform_selection(proportional, |p| {
            let v = sub(p, c);
            let mut out = c;
            for (axis, f) in frame.iter().zip(factor) {
                out = add(out, scale(*axis, dot(v, *axis) * f));
            }
            out
        })
    }

    /// Scale the selection across `axis` about the line through `pivot`
    /// along it, by a factor that runs from `from` at the selection's low
    /// end along the axis to `to` at its high end: a limb, a barrel or a
    /// strap narrowed toward one end in one call.
    ///
    /// # Errors
    /// Nothing selected, an axis of no length, a factor that is not finite,
    /// or a selection with no length along the axis.
    pub fn taper_selection(&mut self, axis: V3, from: f64, to: f64, pivot: Pivot) -> Result<(), String> {
        if !from.is_finite() || !to.is_finite() {
            return Err("from and to are finite factors".into());
        }
        let dir = unit(axis).ok_or("the taper axis has no length")?;
        let centre = self.pivot_point(pivot);
        let along: Vec<f64> = self
            .selection
            .vertices
            .iter()
            .filter_map(|v| self.model.vertices.get(v))
            .map(|p| dot(sub(*p, centre), dir))
            .collect();
        let low = along.iter().copied().fold(f64::INFINITY, f64::min);
        let high = along.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if high.is_nan() || low.is_nan() || high - low <= 1e-12 {
            return Err("the selection has no length along the axis".into());
        }
        self.transform_selection(None, |point| {
            let offset = sub(point, centre);
            let along = dot(offset, dir);
            let factor = from + (to - from) * (along - low) / (high - low);
            let on_axis = add(centre, scale(dir, along));
            add(on_axis, scale(sub(offset, scale(dir, along)), factor))
        })
    }

    /// Mirror the selected faces across the plane through `point` with
    /// normal `normal`, turning the mirrored faces so they still face out.
    /// With `copy` the originals stay and the mirrored copies are added
    /// (a left hand made from the right) and selected; without it the
    /// faces themselves move.
    ///
    /// # Errors
    /// No faces selected, or a normal of no length.
    pub fn mirror_selection(&mut self, point: V3, normal: V3, copy: bool) -> Result<Change, String> {
        let n = unit(normal).ok_or("the mirror plane's normal has no length")?;
        if self.selection.faces.is_empty() {
            return Err("no faces are selected".into());
        }
        let change = if copy { self.duplicate_selection()? } else { Change::default() };
        let faces: Vec<u64> = self.selection.faces.iter().copied().collect();
        let vertices: BTreeSet<u64> = faces
            .iter()
            .filter_map(|f| self.model.faces.get(f))
            .flatten()
            .copied()
            .collect();
        for v in vertices {
            if let Some(p) = self.model.vertices.get_mut(&v) {
                let d = dot(sub(*p, point), n);
                *p = sub(*p, scale(n, 2.0 * d));
            }
        }
        self.flip_faces(&faces)?;
        Ok(change)
    }

    /// Give each vertex of part `to` the skin of the nearest point on part
    /// `from`'s surface: the corner weights of that triangle blended by
    /// where the point falls, the strongest four kept. Cloth then bends with
    /// the body under it instead of with its own nearest bone. Returns how
    /// many vertices got weights.
    ///
    /// # Errors
    /// Either part is unknown, `from` has no skinned face, or the parts are
    /// one inside the other.
    pub fn transfer_weights(&mut self, from: &str, to: &str) -> Result<usize, String> {
        if self.part_is_within(from, to) || self.part_is_within(to, from) {
            return Err(format!("{from} and {to} nest one in the other; name two separate parts"));
        }
        let targets = self.part_vertices(to, true)?;
        let mut triangles: Vec<[u64; 3]> = Vec::new();
        for face in self.part_faces(from)? {
            let corners = self.face(face)?;
            if corners.iter().all(|v| self.model.weights.contains_key(v)) {
                for k in 1..corners.len().saturating_sub(1) {
                    triangles.push([corners[0], corners[k], corners[k + 1]]);
                }
            }
        }
        if triangles.is_empty() {
            return Err(format!("{from} has no face whose corners are all weighted"));
        }
        let at = |v: u64| self.model.vertices.get(&v).copied().unwrap_or([0.0; 3]);
        let mut found: Vec<(u64, Vec<Influence>)> = Vec::new();
        for v in &targets {
            let p = at(*v);
            let mut best: Option<(f64, [u64; 3], V3)> = None;
            for tri in &triangles {
                let corners = [at(tri[0]), at(tri[1]), at(tri[2])];
                let q = closest_on_triangle(p, corners);
                let d = length(sub(p, q));
                if best.as_ref().is_none_or(|(bd, ..)| d < *bd) {
                    best = Some((d, *tri, q));
                }
            }
            let Some((_, tri, q)) = best else { continue };
            let shares = barycentric(q, [at(tri[0]), at(tri[1]), at(tri[2])]);
            let mixed = self.mix_weights(&[(tri[0], shares[0]), (tri[1], shares[1]), (tri[2], shares[2])]);
            if let Some(weights) = mixed {
                found.push((*v, weights));
            }
        }
        let count = found.len();
        for (v, weights) in found {
            self.model.weights.insert(v, weights);
        }
        Ok(count)
    }
}

/// The shares of `p` (a point on the triangle) at each corner, summing to 1.
/// A triangle of no area gives all to its first corner.
fn barycentric(point: V3, [first, second, third]: [V3; 3]) -> V3 {
    let (v0, v1, v2) = (sub(second, first), sub(third, first), sub(point, first));
    let (d00, d01, d11, d20, d21) = (dot(v0, v0), dot(v0, v1), dot(v1, v1), dot(v2, v0), dot(v2, v1));
    let denom = d00 * d11 - d01 * d01;
    if denom.abs() < 1e-18 {
        return [1.0, 0.0, 0.0];
    }
    let at_second = ((d11 * d20 - d01 * d21) / denom).clamp(0.0, 1.0);
    let at_third = ((d00 * d21 - d01 * d20) / denom).clamp(0.0, 1.0 - at_second);
    [1.0 - at_second - at_third, at_second, at_third]
}
