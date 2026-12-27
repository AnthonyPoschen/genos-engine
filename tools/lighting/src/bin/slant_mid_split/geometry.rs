use genos_lighting_tools::{frame::Frame, number};
type Point = [f64; 3];
const EYE: Point = [11.9, 1.3, 21.5];
fn unit(v: Point) -> Point {
    let mag = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    v.map(|x| x / mag)
}
fn local([x, y, z]: Point) -> Point {
    let (sin, cos) = 0.6f64.sin_cos();
    [cos * x - sin * z, y, sin * x + cos * z]
}
fn centre([x, y, z]: Point) -> Point {
    local([x - 10.5, y - 0.5, z - 19.5])
}
pub fn classify(point: Point) -> usize {
    let p = centre(point).map(f64::abs);
    let ground = point[1].abs() <= 0.25;
    if p.iter().all(|&x| x <= 0.75) && p.iter().any(|&x| x >= 0.25) {
        if ground {
            return 3;
        }
        let d = p.map(|x| (0.5 - x).abs());
        if d[1] < d[0] && d[1] <= d[2] {
            2
        } else {
            1
        }
    } else if ground {
        0
    } else {
        4
    }
}
fn project(dir: Point) -> usize {
    let origin = centre(EYE);
    let ray = local(dir);
    let mut best = f64::INFINITY;
    let mut kind = if dir[1] < 0. { 0 } else { 5 };
    for axis in 0..3 {
        if ray[axis].abs() < 1e-12 {
            continue;
        }
        for plane in [-0.5, 0.5] {
            let t = (plane - origin[axis]) / ray[axis];
            if t >= 1e-4 && t < best && (0..3).all(|i| (origin[i] + ray[i] * t).abs() <= 0.5001) {
                best = t;
                kind = if axis == 1 { 2 } else { 1 };
            }
        }
    }
    kind
}
pub fn classes(w: usize, h: usize, dist: Option<&Frame>) -> Vec<usize> {
    let forward = unit([-1.4, -0.95, -2.]);
    let right = unit([-forward[2], 0., forward[0]]);
    let up = [
        -right[2] * forward[1],
        right[2] * forward[0] - right[0] * forward[2],
        right[0] * forward[1],
    ];
    let scale = std::f64::consts::FRAC_PI_6.tan() / number(h);
    (0..w * h)
        .map(|i| {
            let dx = (number(2 * (i % w) + 1) - number(w)) * scale;
            let dy = (number(h) - number(2 * (i / w) + 1)) * scale;
            let dir = unit(std::array::from_fn(|j| {
                forward[j] + right[j] * dx + up[j] * dy
            }));
            let Some(frame) = dist else {
                return project(dir);
            };
            let d = frame.v[i];
            if d <= 0.001 || d >= 49.9 {
                5
            } else {
                classify(std::array::from_fn(|j| EYE[j] + dir[j] * d))
            }
        })
        .collect()
}
