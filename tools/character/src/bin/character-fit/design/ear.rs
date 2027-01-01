use super::{degrees, number, smooth, table, BTreeMap, Point, Result, Shape, Vec3};
use std::f64::consts::{PI, TAU};
pub struct Reference<'a> {
    pub shape: &'a Shape,
    pub outline: Vec<Point>,
    pub concha: Vec<Point>,
    pub marks: BTreeMap<String, Point>,
    pub lines: BTreeMap<String, Vec<Point>>,
    pub origin: Point,
    pub rotation: Point,
    pub offset: Point,
    pub holes: Vec<Vec3>,
    pub spokes: Vec<Point>,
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
pub fn ray(start: Point, dir: Point, poly: &[Point]) -> Option<f64> {
    poly.iter()
        .zip(poly.iter().cycle().skip(1))
        .filter_map(|(&a, &b)| {
            let edge = b - a;
            let det = dir.perp_dot(edge);
            let t = (a - start).perp_dot(edge) / det;
            let along = (a - start).perp_dot(dir) / det;
            (det.abs() > 1e-12 && t > 1e-9 && (-1e-9..=1. + 1e-9).contains(&along)).then_some(t)
        })
        .min_by(f64::total_cmp)
}
fn dense_samples(outline: &[Point]) -> Vec<Point> {
    let mut dense = vec![];
    for (&a, &b) in outline.iter().zip(outline.iter().cycle().skip(1)) {
        for i in 0..40 {
            dense.push(a.lerp(b, f64::from(i) / 40.));
        }
    }
    let mut lengths: Vec<_> = dense
        .iter()
        .zip(dense.iter().cycle().skip(1))
        .map(|(a, b)| a.distance(*b))
        .collect();
    dense.reverse();
    lengths.reverse();
    lengths.rotate_left(1);
    let score = |p: Point| ((degrees(p) - 120.).rem_euclid(360.) - 180.).abs();
    let start = (0..dense.len())
        .min_by(|&i, &j| score(dense[i]).total_cmp(&score(dense[j])))
        .unwrap_or_default();
    dense.rotate_left(start);
    lengths.rotate_left(start);
    let mut total = 0.;
    let mut cumulative = vec![];
    for (&point, len) in dense.iter().zip(lengths) {
        cumulative.push(total);
        let a = degrees(point);
        total += len
            * if (55.0..=215.).contains(&a) {
                1.35
            } else if !(35.0..=300.).contains(&a) {
                0.8
            } else {
                1.
            };
    }
    (0..24)
        .map(|i| {
            let target = cumulative[cumulative.len() - 1] * f64::from(i) / 24.;
            let index = (0..dense.len())
                .min_by(|&j, &k| {
                    (cumulative[j] - target)
                        .abs()
                        .total_cmp(&(cumulative[k] - target).abs())
                })
                .unwrap_or_default();
            dense[index]
        })
        .collect()
}
fn trace_frame(points: &[Point]) -> Result<(Point, Point, f64)> {
    let min = points.iter().copied().reduce(Point::min).ok_or("outline")?;
    let max = points.iter().copied().reduce(Point::max).ok_or("outline")?;
    let mut filled = vec![];
    for i in 0..200 {
        for j in 0..120 {
            let p = min + (max - min) * Point::new(f64::from(j) / 119., f64::from(i) / 199.);
            if inside(points, p) {
                filled.push(p);
            }
        }
    }
    let center = filled.iter().sum::<Point>() / number(filled.len());
    let mut moment = Point::ZERO;
    for p in filled {
        let d = p - center;
        moment += Point::new(d.x * d.x - d.y * d.y, 2. * d.x * d.y);
    }
    let mut up = Point::from_angle(moment.y.atan2(moment.x) / 2.);
    if up.y < 0. {
        up = -up;
    }
    let heights = points.iter().map(|p| p.dot(up));
    let length =
        heights.clone().fold(f64::NEG_INFINITY, f64::max) - heights.fold(f64::INFINITY, f64::min);
    Ok((center, up, length))
}
fn distance(p: Point, line: &[Point]) -> f64 {
    line.windows(2)
        .map(|pair| {
            let axis = pair[1] - pair[0];
            p.distance(
                pair[0] + axis * ((p - pair[0]).dot(axis) / axis.length_squared()).clamp(0., 1.),
            )
        })
        .fold(f64::INFINITY, f64::min)
}
fn bell(d: f64, sigma: f64) -> f64 {
    (-0.5 * (d / sigma).powi(2)).exp()
}
impl<'a> Reference<'a> {
    pub fn load(shape: &'a Shape) -> Result<Self> {
        let mut rows = vec![];
        for line in include_str!("../../../../../../assets/source/head/ear_lateral.csv").lines() {
            let cells: Vec<_> = line.split(',').collect();
            if !matches!(
                cells.first(),
                Some(&("outline" | "line" | "concha" | "mark"))
            ) {
                continue;
            }
            rows.push((
                cells[0],
                cells[1],
                Point::new(cells[2].parse()?, -cells[3].parse::<f64>()?),
            ));
        }
        let raw: Vec<_> = rows
            .iter()
            .filter(|v| v.0 == "outline")
            .map(|v| v.2)
            .collect();
        let (center, up, length) = trace_frame(&raw)?;
        let mut outline = vec![];
        let mut concha = vec![];
        let mut marks = BTreeMap::new();
        let mut lines = BTreeMap::new();
        for (kind, name, p) in rows {
            let delta = p - center;
            let q = Point::new(delta.perp_dot(up) * shape.ear_widen, delta.dot(up))
                * shape.ear_length
                / length;
            match kind {
                "outline" => outline.push(q),
                "concha" => concha.push(q),
                "mark" => {
                    marks.insert(name.to_owned(), q);
                }
                _ => lines
                    .entry(name.to_owned())
                    .or_insert_with(Vec::new)
                    .push(q),
            }
        }
        let origin = (concha.iter().sum::<Point>() / number(concha.len())
            + marks["cavum"]
            + Point::new(1.5, -1.))
            * 0.5;
        concha.push(concha[0]);
        let rotation = Point::from_angle(shape.ear_lean.to_radians());
        let offset = Point::new(shape.tragus_at[1], shape.tragus_at[0])
            - rotation.rotate(marks["tragus"]) * 0.001;
        let holes: Vec<_> = shape
            .root()
            .iter()
            .map(|p| {
                let q = Point::new(rotation.x, -rotation.y)
                    .rotate((Point::new(p.z, p.y) - offset) * 1000.);
                q.extend((p.x - shape.head_x(p.z)) * 1000.)
            })
            .collect();
        let samples = dense_samples(&outline);
        let angle = |p: Point| {
            let d = p - origin;
            d.y.atan2(d.x)
        };
        let circular = |a: f64, b: f64, t: f64| a + t * ((b - a + PI).rem_euclid(TAU) - PI);
        let even: Vec<_> = (0..24)
            .step_by(2)
            .map(|i| {
                circular(
                    angle(samples[i]),
                    angle(holes[i].truncate()),
                    shape.hole_pull,
                )
            })
            .collect();
        let mut spokes = vec![];
        for i in 0..24 {
            let axis = Point::from_angle(circular(
                even[i / 2],
                even[(i / 2 + 1) % 12],
                number(i % 2) * 0.5,
            ));
            spokes.push(origin + axis * ray(origin, axis, &outline).ok_or("spoke misses tracing")?);
        }
        Ok(Self {
            shape,
            outline,
            concha,
            marks,
            lines,
            origin,
            rotation,
            offset,
            holes,
            spokes,
        })
    }
    pub fn cap(&self, p: Point) -> f64 {
        6.5 * bell(p.distance(self.marks["tragus"]), 2.3)
            + 6. * bell(distance(p, &self.lines["helix_crus"]), 1.7)
    }
    pub fn outer(&self, p: Point) -> f64 {
        let a = degrees(p);
        let rim = &self.lines["antihelix"];
        let mut height = table(&self.shape.rim, a, 1) - 3.5 * table(&self.shape.rim, a, 2);
        height += 3. * bell(distance(p, rim), 1.8)
            + bell(distance(p, &rim[rim.len() - 3..]), 1.6)
            + 3. * bell(distance(p, &self.lines["inferior_crus"]), 1.6);
        for (name, amp, width) in [
            ("antitragus", 3., 2.6),
            ("tragus", 5., 2.3),
            ("incisura_anterior", -2.5, 2.5),
            ("intertragic_notch", -2., 2.),
            ("fossa", -2.5, 3.),
            ("lobe", 2.5, 6.),
        ] {
            height += amp * bell(p.distance(self.marks[name]), width);
        }
        height
    }
    pub fn lift(&self, p: Point) -> f64 {
        let mut height = self.outer(p);
        let crus = &self.lines["helix_crus"];
        let end = crus[crus.len() - 1];
        if inside(&self.concha, p) {
            let mut level = end.y;
            for pair in crus.windows(2).rev() {
                if p.x > pair[1].x {
                    level = pair[1]
                        .lerp(
                            pair[0],
                            ((p.x - pair[1].x) / (pair[0].x - pair[1].x)).clamp(0., 1.),
                        )
                        .y;
                }
            }
            let blend = 1. / (1. + (-(p.y - level) / 1.5).exp());
            let d = p.distance(self.marks["cavum"] + Point::new(1.5, -2.8));
            let floor = (1.5 - 4. * bell(d, 6.) - 7.5 * bell(d, 2.2)) * (1. - blend) + 3.5 * blend;
            height = floor + (height - floor) * bell(distance(p, &self.concha), 1.8);
        }
        let fade = ((p.x - end.x) / 3. + 0.6).clamp(0., 1.);
        let root = crus[0].x - p.x;
        let [start, width] = self.shape.crus_root;
        let edge = self.shape.edge_lift;
        let crest =
            edge + (3. - edge) * smooth((root + start) / width) + 5.5 * (root / 4.).clamp(0., 1.);
        height + (crest - height).max(0.) * bell(distance(p, crus), 1.7) * fade
    }
    pub fn place(&self, p: Vec3) -> Vec3 {
        let q = self.offset + self.rotation.rotate(p.truncate()) * 0.001;
        super::rounded(Vec3::new(self.shape.head_x(q.x) + p.z * 0.001, q.y, q.x))
    }
}
