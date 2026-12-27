use super::{number, Grid, Point, Result};
use std::collections::BTreeMap;
pub struct Frame {
    center: Point,
    up: Point,
    forward: Point,
    pub length: f64,
}
pub struct Outline {
    pub frame: Frame,
    pub marks: BTreeMap<String, Point>,
    pub model: Vec<Point>,
    pub reference: Vec<Point>,
    pub mask: Vec<bool>,
    pub iou: f64,
    pub distance: f64,
}
pub fn inside(poly: &[Point], p: Point) -> bool {
    let mut hit = false;
    for (&a, &b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        if (a.y >= p.y) != (b.y >= p.y)
            && ((b.y - p.y) * (a.x - b.x) >= (b.x - p.x) * (a.y - b.y)) == (b.y >= p.y)
        {
            hit = !hit;
        }
    }
    hit
}
fn distance(from: &[Point], to: &[Point], step: usize) -> f64 {
    let mut sum = 0.;
    for &p in from.iter().step_by(step) {
        let mut nearest = f64::INFINITY;
        for (&a, &b) in to.iter().zip(to.iter().cycle().skip(1)) {
            let delta = b - a;
            let t = (p - a).dot(delta) / (delta.length_squared() + 1e-18);
            nearest = nearest.min(p.distance_squared(a + t.clamp(0., 1.) * delta));
        }
        sum += nearest.sqrt();
    }
    sum / number(from.len().div_ceil(step))
}
pub fn around(points: &mut [Point], center: Point) {
    let angle = |p: Point| {
        let d = p - center;
        d.y.atan2(d.x)
    };
    points.sort_by(|a, b| angle(*a).total_cmp(&angle(*b)));
}
impl Frame {
    fn new(area: &[Point], outline: &[Point]) -> Self {
        let center = area.iter().sum::<Point>() / number(area.len());
        let mut moment = Point::ZERO;
        for &p in area {
            let d = p - center;
            moment += Point::new(d.x * d.x - d.y * d.y, 2. * d.x * d.y);
        }
        let mut up = Point::from_angle(moment.y.atan2(moment.x) / 2.);
        if up.y < 0. {
            up = -up;
        }
        let heights = outline.iter().map(|p| p.dot(up));
        let length = heights.clone().fold(f64::NEG_INFINITY, f64::max)
            - heights.fold(f64::INFINITY, f64::min);
        Self {
            center,
            up,
            forward: Point::new(up.y, -up.x),
            length,
        }
    }
    pub fn local(&self, point: Point) -> Point {
        let d = point - self.center;
        Point::new(d.dot(self.forward), d.dot(self.up)) / self.length
    }
    fn world(&self, point: Point, wide: f64) -> Point {
        self.center + self.length * (point.x * wide * self.forward + point.y * self.up)
    }
}

pub fn tracing() -> Result<(Vec<Point>, BTreeMap<String, Point>)> {
    let mut outline = vec![];
    let mut marks = BTreeMap::new();
    for line in include_str!("../../../../../assets/source/head/ear_lateral.csv").lines() {
        let cells: Vec<_> = line.split(',').collect();
        if !matches!(cells.first(), Some(&("mark" | "outline"))) {
            continue;
        }
        let p = Point::new(cells[2].parse()?, -cells[3].parse::<f64>()?);
        if cells[0] == "mark" {
            marks.insert(cells[1].into(), p);
        } else {
            outline.push(p);
        }
    }
    Ok((outline, marks))
}
impl Outline {
    pub fn fit(grid: &Grid, debug: bool) -> Result<Self> {
        let area: Vec<_> = (0..grid.mask.len())
            .filter(|&i| grid.mask[i])
            .map(|i| grid.pos(i))
            .collect();
        let mut model: Vec<_> = (0..grid.mask.len())
            .filter(|&i| grid.boundary(i))
            .map(|i| grid.pos(i))
            .collect();
        let center = model.iter().sum::<Point>() / number(model.len());
        around(&mut model, center);
        let frame = Frame::new(&area, &model);
        let (trace, marks) = tracing()?;
        let min = trace
            .iter()
            .copied()
            .reduce(Point::min)
            .ok_or("empty trace")?;
        let max = trace
            .iter()
            .copied()
            .reduce(Point::max)
            .ok_or("empty trace")?;
        let mut filled = vec![];
        let mut p = min;
        while p.x < max.x {
            p.y = min.y;
            while p.y < max.y {
                if inside(&trace, p) {
                    filled.push(p);
                }
                p.y += 4.;
            }
            p.x += 4.;
        }
        let source = Frame::new(&filled, &trace);
        let mut iou = -1.;
        let mut width = 1.;
        let mut reference = vec![];
        let mut mask = vec![];
        for k in 0..=25 {
            let wide = 0.85 + f64::from(k) * 0.02;
            let points: Vec<_> = trace
                .iter()
                .map(|&point| frame.world(source.local(point), wide))
                .collect();
            let covered: Vec<_> = (0..grid.mask.len())
                .map(|i| inside(&points, grid.pos(i)))
                .collect();
            let both = covered
                .iter()
                .zip(&grid.mask)
                .filter(|(a, b)| **a && **b)
                .count();
            let union = covered
                .iter()
                .zip(&grid.mask)
                .filter(|(a, b)| **a || **b)
                .count();
            let score = number(both) / number(union);
            if score >= iou {
                width = wide;
                iou = score;
                mask = covered;
                reference = points;
                if debug {
                    println!("breadth {width:.2} intersection {both} union {union}");
                }
            }
        }
        let marks = marks
            .into_iter()
            .map(|(name, point)| (name, frame.world(source.local(point), width)))
            .collect();
        let distance = f64::midpoint(
            distance(&model, &reference, 3),
            distance(&reference, &model, 1),
        ) * 64.
            / frame.length;
        Ok(Self {
            frame,
            marks,
            model,
            reference,
            mask,
            iou,
            distance,
        })
    }
}
