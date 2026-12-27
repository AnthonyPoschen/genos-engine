use super::{
    degrees, ear::inside, mix, number, smooth, table, Point, Reference, ToPrimitive, Vec3,
};
const STEP: f64 = 0.2;
pub struct Field {
    origin: Point,
    width: usize,
    height: usize,
    values: Vec<f64>,
}
fn index(v: f64) -> usize {
    v.to_usize().unwrap_or_default()
}
fn blur(data: &mut [f64], width: usize, height: usize, sigma: f64) {
    let radius = index((4. * sigma).round());
    let kernel: Vec<_> = (0..=2 * radius)
        .map(|k| (-0.5 * (number(k.abs_diff(radius)) / sigma).powi(2)).exp())
        .collect();
    for (step, n) in [(1, width), (width, height)] {
        let src = data.to_vec();
        for (i, v) in data.iter_mut().enumerate() {
            let pos = (i / step) % n;
            *v = kernel
                .iter()
                .enumerate()
                .map(|(j, w)| {
                    let offset = (pos + j).abs_diff(radius);
                    let k = if pos + j < radius {
                        offset - 1
                    } else if offset >= n {
                        2 * n - offset - 1
                    } else {
                        offset
                    };
                    w * src[i - pos * step + k * step]
                })
                .sum();
        }
    }
}
impl Field {
    pub fn new(reference: &Reference) -> Self {
        let shape = reference.shape;
        let origin = reference
            .outline
            .iter()
            .copied()
            .fold(Point::splat(f64::INFINITY), Point::min)
            - 8.;
        let span = (reference
            .outline
            .iter()
            .copied()
            .fold(Point::splat(f64::NEG_INFINITY), Point::max)
            + 8.
            - origin)
            / STEP;
        let (width, height) = (index(span.x.ceil()), index(span.y.ceil()));
        let point = |i: usize| origin + Point::new(number(i % width), number(i / width)) * STEP;
        let mask: Vec<_> = (0..width * height)
            .map(|i| inside(&reference.outline, point(i)))
            .collect();
        let mut boundary = [vec![], vec![]];
        for i in width..mask.len() - width {
            if [i - 1, i + 1, i - width, i + width]
                .iter()
                .any(|&j| mask[j] != mask[i])
            {
                boundary[usize::from(mask[i])].push(i);
            }
        }
        let mut angles: Vec<_> = reference
            .spokes
            .iter()
            .zip(&reference.holes)
            .map(|(&p, q)| {
                [
                    degrees(p - reference.origin),
                    (shape.edge_lift - q.z) / p.distance(q.truncate()),
                ]
            })
            .collect();
        angles.sort_by(|a, b| a[0].total_cmp(&b[0]));
        angles.push([angles[0][0] + 360., angles[0][1]]);
        let mut base = vec![0.; mask.len()];
        let mut weights = vec![0.; mask.len()];
        let mut fade = vec![0.; mask.len()];
        for (i, &on) in mask.iter().enumerate() {
            let p = point(i);
            if on && p.x < 0. {
                continue;
            }
            let dist = boundary[usize::from(!on)]
                .iter()
                .map(|&j| {
                    let dx = (j % width).abs_diff(i % width);
                    let dy = (j / width).abs_diff(i / width);
                    dx * dx + dy * dy
                })
                .min()
                .unwrap_or_default();
            let depth = number(dist).sqrt() * STEP;
            if on && depth > 8. {
                continue;
            }
            let angle = degrees(p - reference.origin);
            let slope = table(
                &angles,
                if angle < angles[0][0] {
                    angle + 360.
                } else {
                    angle
                },
                1,
            );
            base[i] = if on {
                let target = reference.lift(p);
                let cap = shape.edge_lift + slope * depth + reference.cap(p);
                fade[i] = 1. - smooth((depth - 2.) / 3.);
                mix(target.min(cap), target, table(&shape.free, degrees(p), 1))
            } else {
                fade[i] = 1.;
                shape.edge_lift - slope * depth
            };
            weights[i] = 1.;
        }
        let mut values = base.clone();
        let sigma = shape.seam_blur / STEP;
        blur(&mut values, width, height, sigma);
        blur(&mut weights, width, height, sigma);
        for i in 0..values.len() {
            values[i] = mix(base[i], values[i] / weights[i].max(1e-9), fade[i]);
        }
        Self {
            origin,
            width,
            height,
            values,
        }
    }
    pub fn at(&self, p: Point) -> Vec3 {
        let q = (p - self.origin) / STEP;
        let col = index(q.x);
        let row = index(q.y);
        if col + 1 >= self.width || row + 1 >= self.height {
            return p.extend(0.);
        }
        let i = row * self.width + col;
        let value = |k| mix(self.values[k], self.values[k + 1], q.x.fract());
        p.extend(mix(value(i), value(i + self.width), q.y.fract()))
    }
}
