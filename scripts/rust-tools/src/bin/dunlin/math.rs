use num_traits::ToPrimitive;
pub type Point = [f64; 3];
pub type Face = [usize; 3];
pub type Plane = [[f64; 2]; 3];
pub fn add(a: Point, b: Point) -> Point {
    [0, 1, 2].map(|i| a[i] + b[i])
}
pub fn sub(a: Point, b: Point) -> Point {
    [0, 1, 2].map(|i| a[i] - b[i])
}
pub fn mul(a: Point, s: f64) -> Point {
    a.map(|x| x * s)
}
pub fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: Point, b: Point) -> Point {
    [0, 1, 2].map(|i| a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3])
}
pub fn len(a: Point) -> f64 {
    dot(a, a).sqrt()
}
pub fn unit(a: Point) -> Point {
    mul(a, 1. / len(a).max(1e-12))
}
pub fn mix(a: Point, b: Point, t: f64) -> Point {
    add(a, mul(sub(b, a), t))
}
pub fn number(i: usize) -> f64 {
    i.to_f64().unwrap_or_default()
}
pub fn index(v: f64) -> usize {
    v.to_usize().unwrap_or_default()
}
pub fn smooth(x: f64) -> f64 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
pub fn gauss(x: f64) -> f64 {
    (-x * x).exp()
}
pub fn round(x: f64, scale: f64) -> f64 {
    (x * scale).round_ties_even() / scale
}
pub fn bary(plane: Plane, pos: [f64; 2]) -> Option<Point> {
    let [origin, second, third] = plane;
    let [dx, dy] = [0, 1].map(|i| second[i] - origin[i]);
    let [ux, uy] = [0, 1].map(|i| third[i] - origin[i]);
    let det = dx * uy - dy * ux;
    if det.abs() < 1e-14 {
        return None;
    }
    let [px, py] = [0, 1].map(|i| pos[i] - origin[i]);
    let beta = (px * uy - py * ux) / det;
    let gamma = (py * dx - px * dy) / det;
    Some([1. - beta - gamma, beta, gamma])
}
pub fn average(points: &[Point]) -> Point {
    mul(
        points.iter().copied().fold([0.; 3], add),
        1. / number(points.len()),
    )
}
