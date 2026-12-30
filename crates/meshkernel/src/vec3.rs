//! Three-number vector arithmetic for the kernel.

pub(crate) type V3 = [f64; 3];

pub(crate) fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(crate) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub(crate) fn length(a: V3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// `a` with length 1, or `None` when it has none.
pub(crate) fn unit(a: V3) -> Option<V3> {
    let len = length(a);
    (len > 1e-12).then(|| scale(a, 1.0 / len))
}

pub(crate) fn lerp(a: V3, b: V3, t: f64) -> V3 {
    add(scale(a, 1.0 - t), scale(b, t))
}

/// The polygon's area as a vector (Newell's method); its direction is the
/// side the corners wind counter-clockwise toward.
pub(crate) fn newell(points: &[V3]) -> V3 {
    let mut n = [0.0; 3];
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    n
}

pub(crate) fn centroid(points: &[V3]) -> V3 {
    let sum = points.iter().fold([0.0; 3], |acc, p| add(acc, *p));
    scale(sum, 1.0 / f64::from(u32::try_from(points.len().max(1)).unwrap_or(u32::MAX)))
}

pub(crate) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub(crate) fn hermite_offset(chord: V3, start_velocity: V3, end_velocity: V3, t: f64) -> V3 {
    let u = 1.0 - t;
    add(
        scale(chord, t * t * (3.0 - 2.0 * t)),
        scale(sub(scale(start_velocity, u), scale(end_velocity, t)), t * u),
    )
}
