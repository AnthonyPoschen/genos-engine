use super::{Point, Result, Vec3};
use num_traits::ToPrimitive;
use std::collections::{BTreeMap, BTreeSet};

pub type Lines = Vec<[Point; 2]>;
pub struct Skin {
    pub vertices: Vec<Vec3>,
    pub triangles: Vec<[Vec3; 3]>,
}

impl Skin {
    pub fn slice(&self, origin: Vec3, normal: Vec3, project: impl Fn(Vec3) -> Point) -> Lines {
        let mut lines = vec![];
        for tri in &self.triangles {
            let dist = tri.map(|v| (v - origin).dot(normal));
            if !dist.iter().any(|&v| v < 0.) || !dist.iter().any(|&v| v > 0.) {
                continue;
            }
            let mut first = None;
            for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                if (dist[i] < 0.) != (dist[j] < 0.) {
                    let p = project(tri[i].lerp(tri[j], dist[i] / (dist[i] - dist[j])));
                    if let Some(start) = first {
                        lines.push([start, p]);
                        break;
                    }
                    first = Some(p);
                }
            }
        }
        lines
    }
}

pub fn chains(lines: &Lines) -> Vec<Vec<Point>> {
    let key = |p: Point| (p * 1e6).round().as_i64vec2().to_array();
    let mut adjacent = BTreeMap::new();
    let mut points = BTreeMap::new();
    let mut order = vec![];
    for &[a, b] in lines {
        if key(a) == key(b) {
            continue;
        }
        for (from, to) in [(a, b), (b, a)] {
            if points.insert(key(from), from).is_none() {
                order.push(key(from));
            }
            adjacent
                .entry(key(from))
                .or_insert_with(Vec::new)
                .push(key(to));
        }
    }
    let mut seen = BTreeSet::new();
    let mut result = vec![];
    for start in order
        .iter()
        .filter(|k| adjacent[*k].len() == 1)
        .chain(&order)
    {
        if !seen.insert(*start) {
            continue;
        }
        let mut line = vec![points[start]];
        let mut current = start;
        while let Some(to) = adjacent[current].iter().find(|k| !seen.contains(*k)) {
            seen.insert(*to);
            line.push(points[to]);
            current = to;
        }
        result.push(line);
    }
    result
}

pub fn arc(points: &[Point]) -> Vec<f64> {
    let mut distances = vec![0.];
    let mut dist = 0.;
    for pair in points.windows(2) {
        dist += pair[0].distance(pair[1]);
        distances.push(dist);
    }
    distances
}
pub fn walk(lines: &Lines, band: impl Fn(Point) -> bool, length: f64) -> Result<Vec<Point>> {
    let start = lines
        .iter()
        .flatten()
        .copied()
        .filter(|p| band(*p))
        .max_by(|a, b| a.x.total_cmp(&b.x))
        .ok_or("section misses starting band")?;
    let paths = chains(lines);
    let (path, i) = paths
        .iter()
        .flat_map(|p| (0..p.len()).map(move |i| (p, i)))
        .min_by(|(a, i), (b, j)| a[*i].distance(start).total_cmp(&b[*j].distance(start)))
        .ok_or("no contour")?;
    let fall = |line: &[Point]| {
        if line.len() < 2 {
            -1.
        } else {
            line[0].y - line[8.min(line.len() - 1)].y
        }
    };
    let back: Vec<_> = path[..=i].iter().rev().copied().collect();
    let forward = &path[i..];
    let line = if fall(forward) >= fall(&back) {
        forward
    } else {
        &back
    };
    Ok(line[..arc(line).partition_point(|&x| x <= length)].to_vec())
}
pub fn corner(line: &[Point], lo: f64, hi: f64, window: f64, sign: f64) -> Result<(usize, f64)> {
    let lengths = arc(line);
    let mut best = None;
    for (i, &distance) in lengths.iter().enumerate() {
        if !(lo..=hi).contains(&distance) {
            continue;
        }
        let left = lengths.partition_point(|&v| v < distance - window / 2.);
        let right = lengths.partition_point(|&v| v < distance + window / 2.);
        if left == 0 || right >= line.len() {
            continue;
        }
        let before = line[left] - line[left - 1];
        let after = line[right] - line[right - 1];
        if sign * before.perp_dot(after) <= 0. {
            continue;
        }
        let turn = before.angle_to(after).abs().to_degrees();
        if best.is_none_or(|(_, old)| turn > old) {
            best = Some((i, turn));
        }
    }
    best.ok_or_else(|| "no turn of requested sign".into())
}
pub fn direction(points: &[Point], toward: Point) -> Point {
    let center = points.iter().sum::<Point>() / points.len().to_f64().unwrap_or_default();
    let mut moment = Point::ZERO;
    for &p in points {
        let delta = p - center;
        moment += Point::new(
            delta.x * delta.x - delta.y * delta.y,
            2. * delta.x * delta.y,
        );
    }
    let axis = Point::from_angle(moment.y.atan2(moment.x) / 2.);
    if axis.dot(toward) < 0. {
        -axis
    } else {
        axis
    }
}

pub fn ray(lines: &Lines, degrees: f64) -> Option<Point> {
    let dir = Point::from_angle(degrees.to_radians());
    lines
        .iter()
        .filter_map(|&[a, b]| {
            let edge = b - a;
            let det = dir.perp_dot(edge);
            let distance = a.perp_dot(edge) / det;
            let t = a.perp_dot(dir) / det;
            (det.abs() > 1e-12 && distance > 0. && (0.0..=1.).contains(&t)).then_some(distance)
        })
        .min_by(f64::total_cmp)
        .map(|d| dir * d)
}
