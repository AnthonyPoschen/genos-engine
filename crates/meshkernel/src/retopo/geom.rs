//! Vector, 4-RoSy and lattice helpers for field-aligned retopology.
//!
//! The orientation is one unit tangent per vertex. A quarter turn in the
//! tangent plane is the same direction (a 4-RoSy). Coordinates live in that
//! frame: u along the representative, v along its quarter turn.

use crate::vec3::{add, cross, dot, length, scale, sub, unit, V3};

/// Nearest integer, saturated, without a float-to-int cast.
pub(super) fn iround(x: f64) -> i32 {
    if !x.is_finite() {
        return 0;
    }
    trunc_to_i32(x.round())
}

fn trunc_to_i32(x: f64) -> i32 {
    let bits = x.to_bits();
    let sign = bits >> 63 != 0;
    let exp_bits = (bits >> 52) & 0x7ff;
    let Ok(exp_u) = u32::try_from(exp_bits) else {
        return 0;
    };
    let exp = i32::try_from(exp_u).unwrap_or(0) - 1023;
    if exp < 0 {
        return 0;
    }
    if exp > 30 {
        return if sign { i32::MIN } else { i32::MAX };
    }
    let mant = (bits & ((1_u64 << 52) - 1)) | (1_u64 << 52);
    let shift = 52 - exp;
    let Ok(shift_u) = u32::try_from(shift) else {
        return 0;
    };
    let mag = mant >> shift_u;
    let Ok(mag_i) = i32::try_from(mag) else {
        return if sign { i32::MIN } else { i32::MAX };
    };
    if sign { mag_i.checked_neg().unwrap_or(i32::MIN) } else { mag_i }
}

/// Floor, for grid bins that extend below the origin.
pub(super) fn ifloor(x: f64) -> i32 {
    if !x.is_finite() {
        return 0;
    }
    let t = trunc_to_i32(x);
    if x < 0.0 && (f64::from(t) - x).abs() > 1e-12 {
        t.saturating_sub(1)
    } else {
        t
    }
}

/// Fractional part in (-0.5, 0.5].
pub(super) fn wrap(x: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    let mut f = x - x.round();
    if f <= -0.5 {
        f += 1.0;
    }
    if f > 0.5 {
        f -= 1.0;
    }
    f
}

pub(super) fn project_tangent(v: V3, n: V3) -> V3 {
    sub(v, scale(n, dot(v, n)))
}

pub(super) fn normalize_tangent(v: V3, n: V3) -> Option<V3> {
    unit(project_tangent(v, n))
}

/// A deterministic tangent when nothing else is known.
pub(super) fn seed_tangent(n: V3) -> V3 {
    let axis = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    normalize_tangent(axis, n).unwrap_or([1.0, 0.0, 0.0])
}

fn rot_about(v: V3, axis: V3, ang: f64) -> V3 {
    let (s, c) = ang.sin_cos();
    add(add(scale(v, c), scale(cross(axis, v), s)), scale(axis, (1.0 - c) * dot(axis, v)))
}

/// Rotate `v` by the smallest turn that takes `from_n` onto `to_n`.
pub(super) fn transport(v: V3, from_n: V3, to_n: V3) -> V3 {
    let axis = cross(from_n, to_n);
    let s = length(axis);
    let c = dot(from_n, to_n).clamp(-1.0, 1.0);
    if s < 1e-10 {
        if c > 0.0 {
            return v;
        }
        let helper = if from_n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let ax = unit(cross(from_n, helper)).unwrap_or([1.0, 0.0, 0.0]);
        return rot_about(v, ax, std::f64::consts::PI);
    }
    rot_about(v, scale(axis, 1.0 / s), s.atan2(c))
}

/// Quarter-turns of `j`'s coordinates into `i`'s frame.
///
/// `k` is the power of the +90° turn (around the normal) that takes `j`'s
/// representative onto `i`'s. `k = 0` leaves `(u, v)` alone.
pub(super) fn map_k(u: i32, v: i32, k: i32) -> (i32, i32) {
    match k.rem_euclid(4) {
        1 => (v, -u),
        2 => (-u, -v),
        3 => (-v, u),
        _ => (u, v),
    }
}

pub(super) fn map_kf(u: f64, v: f64, k: i32) -> (f64, f64) {
    match k.rem_euclid(4) {
        1 => (v, -u),
        2 => (-u, -v),
        3 => (-v, u),
        _ => (u, v),
    }
}

/// `k` such that a +90° turn, `k` times, takes `oj` onto `oi` after transport.
pub(super) fn rosy_k(oi: V3, ni: V3, oj: V3, nj: V3) -> i32 {
    let transported = transport(oi, ni, nj);
    let target = normalize_tangent(transported, nj).unwrap_or(oj);
    let mut best_k = 0;
    let mut best = f64::MIN;
    let mut v = oj;
    for k in 0i32..4 {
        let d = dot(v, target);
        if d > best {
            best = d;
            best_k = k;
        }
        v = cross(nj, v);
    }
    best_k
}

pub(super) fn add_outer(m: &mut [[f64; 3]; 3], q: V3, w: f64) {
    for r in 0..3 {
        for c in 0..3 {
            m[r][c] += w * q[r] * q[c];
        }
    }
}

/// Dominant tangent eigenvector of a 3×3 outer-product sum.
pub(super) fn dominant_tangent(m: &[[f64; 3]; 3], seed: V3, n: V3) -> Option<V3> {
    let mut v = normalize_tangent(seed, n)?;
    for _ in 0..8 {
        let nxt = [
            m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
            m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
            m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
        ];
        if let Some(u) = normalize_tangent(nxt, n) {
            v = u;
        } else {
            break;
        }
    }
    normalize_tangent(v, n)
}

pub(super) fn lerp(a: V3, b: V3, t: f64) -> V3 {
    add(scale(a, 1.0 - t), scale(b, t))
}

/// Uniform samples along a polyline, `closed` joins the ends.
pub(super) fn resample(points: &[V3], count: usize, closed: bool) -> Vec<V3> {
    if points.is_empty() || count == 0 {
        return Vec::new();
    }
    if points.len() == 1 || count == 1 {
        return vec![points[0]];
    }
    let mut knots = points.to_vec();
    if closed {
        knots.push(points[0]);
    }
    let mut acc = vec![0.0];
    for w in knots.windows(2) {
        let last = acc.last().copied().unwrap_or(0.0);
        acc.push(last + length(sub(w[1], w[0])));
    }
    let total = acc.last().copied().unwrap_or(0.0);
    if total < 1e-12 {
        return vec![points[0]; count];
    }
    let steps = if closed { count } else { count.saturating_sub(1).max(1) };
    let mut out = Vec::with_capacity(count);
    let denom = f64::from(u32::try_from(steps).unwrap_or(1));
    for i in 0..count {
        let i_d = f64::from(u32::try_from(i).unwrap_or(0));
        let want = total * i_d / denom;
        let seg = acc.iter().position(|s| *s >= want - 1e-12).unwrap_or(acc.len() - 1).max(1);
        let a = acc[seg - 1];
        let b = acc[seg];
        let t = if (b - a).abs() < 1e-12 { 0.0 } else { (want - a) / (b - a) };
        out.push(lerp(knots[seg - 1], knots[seg], t.clamp(0.0, 1.0)));
    }
    out
}

pub(super) fn polyline_len(points: &[V3], closed: bool) -> f64 {
    if points.len() < 2 {
        return 0.0;
    }
    let mut n = 0.0;
    for w in points.windows(2) {
        n += length(sub(w[1], w[0]));
    }
    if closed {
        n += length(sub(points[0], points[points.len() - 1]));
    }
    n
}

/// Closest point on a polyline and the unit tangent there.
#[allow(clippy::many_single_char_names, reason = "segment endpoints and the parameter stay short")]
pub(super) fn closest_on_polyline(points: &[V3], closed: bool, p: V3) -> Option<(V3, V3)> {
    if points.is_empty() {
        return None;
    }
    if points.len() == 1 {
        return Some((points[0], [1.0, 0.0, 0.0]));
    }
    let mut best = points[0];
    let mut best_t = sub(points[1], points[0]);
    let mut best_d = f64::MAX;
    let segs = points.len() - 1 + usize::from(closed);
    for s in 0..segs {
        let a = points[s % points.len()];
        let b = points[(s + 1) % points.len()];
        let ab = sub(b, a);
        let len2 = dot(ab, ab);
        let t = if len2 < 1e-18 { 0.0 } else { (dot(sub(p, a), ab) / len2).clamp(0.0, 1.0) };
        let q = lerp(a, b, t);
        let d = length(sub(p, q));
        if d < best_d {
            best_d = d;
            best = q;
            best_t = ab;
        }
    }
    Some((best, unit(best_t).unwrap_or([1.0, 0.0, 0.0])))
}
