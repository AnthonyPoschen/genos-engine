use genos_character_outfit::doc::{grid, orient, Doc};
use genos_character_outfit::{
    centre, closest, hit, linspace, resample, rim_height, tangent, Faces, Set, Triangle, Vec3,
};
use num_traits::ToPrimitive;
const INNER: Vec3 = Vec3::new(0., 1.615, 0.045);
const CUP: Vec3 = Vec3::new(0., 1.600, 0.060);
struct Surface<'a> {
    tri: &'a [Triangle],
    samples: Vec<(Vec3, Vec3)>,
    arms: &'a [Triangle],
    ears: &'a [Vec3],
    gap: f64,
    shell: &'a dyn Fn(Vec3) -> Vec3,
}
fn add(doc: &mut Doc, pts: &[Vec3], mut faces: Faces, origin: Vec3) {
    orient(pts, &mut faces, |f| {
        centre(f.iter().map(|&i| pts[i])) - origin
    });
    doc.add("", pts, &faces, None, None, None);
}
fn distances(path: &[Vec3]) -> Vec<f64> {
    let mut sums = vec![0.];
    for (i, p) in path.windows(2).enumerate() {
        sums.push(sums[i] + p[0].distance(p[1]));
    }
    sums
}
impl Surface<'_> {
    fn project(&self, p: Vec3, origin: Vec3) -> Vec3 {
        let d = p - origin;
        let r = d.length();
        let dir = d / r;
        let start = origin + dir * (r + 0.03);
        let h = hit(self.tri, start, -dir, 0.3);
        if h < r + 0.025 {
            start - dir * h
        } else {
            p
        }
    }
    fn normal(&self, p: Vec3, origin: Vec3) -> Vec3 {
        let mut best = f64::INFINITY;
        let mut nearest = Vec3::ZERO;
        let mut sum = Vec3::ZERO;
        for &(q, n) in &self.samples {
            let d = q.distance_squared(p);
            if d > best && d > 0.006 * 0.006 {
                continue;
            }
            let normal = if n.dot(q - origin) < 0. { -n } else { n };
            if d < best {
                nearest = normal;
                best = d;
            }
            if d <= 0.006 * 0.006 {
                sum += normal;
            }
        }
        if best > 0.006 * 0.006 {
            nearest
        } else {
            sum.normalize_or_zero()
        }
    }
    fn path(&self, guides: &[Vec3], origin: Vec3) -> Vec<Vec3> {
        let length = distances(guides)[guides.len() - 1];
        let count = (length / 0.0025)
            .round_ties_even()
            .to_usize()
            .unwrap_or(2)
            .max(2)
            + 1;
        let mut pts: Vec<_> = resample(guides, count)
            .into_iter()
            .map(|p| self.project(p, origin))
            .collect();
        for _ in 0..12 {
            let mut next = pts.clone();
            for i in 1..count - 1 {
                next[i] = pts[i - 1] * 0.25 + pts[i] * 0.5 + pts[i + 1] * 0.25;
            }
            pts = next.into_iter().map(|p| self.project(p, origin)).collect();
        }
        pts
    }
    fn patch(
        &self,
        doc: &mut Doc,
        [origin, target]: [Vec3; 2],
        up: Vec3,
        [width, height]: [f64; 2],
        [nu, nv]: [usize; 2],
        gap: f64,
    ) {
        let d = self.project(target, origin) - origin;
        let radius = d.length();
        let axis = d / radius;
        let up = (up - up.dot(axis) * axis).normalize();
        let side = up.cross(axis);
        let mut pts = vec![];
        for y in linspace(-1., 1., nv + 1) {
            for x in linspace(-1., 1., nu + 1) {
                let u = x * width / radius;
                let v = y * height / radius;
                let dir = axis * u.cos() * v.cos() + side * u.sin() * v.cos() + up * v.sin();
                let mut p = self.project(origin + dir * radius, origin);
                let normal = self.normal(p, origin);
                p += normal * gap;
                for _ in 0..3 {
                    let distance = closest(p, self.tri, 0.05).0.abs();
                    if distance >= gap - 0.0008 {
                        break;
                    }
                    p += normal * (gap - 0.0008 - distance);
                }
                pts.push(p);
            }
        }
        add(doc, &pts, grid(nu, nv), origin);
    }
    fn arm_height(&self, p: Vec3, origin: Vec3) -> f64 {
        if self.arms.is_empty() {
            return 0.;
        }
        let normal = self.normal(p, origin);
        [Vec3::ZERO, Vec3::X, -Vec3::X, Vec3::Y, Vec3::Z - Vec3::Y]
            .iter()
            .map(|&j| 0.03 - hit(self.arms, p + j * 0.0007 + normal * 0.03, -normal, 0.03))
            .fold(0., f64::max)
    }
    fn strap(
        &self,
        doc: &mut Doc,
        guides: &[Vec3],
        origin: Vec3,
        step: usize,
        middle: bool,
        extra: f64,
    ) -> f64 {
        let fine = self.path(guides, origin);
        let distances = distances(&fine);
        let mut keep: Set = (0..fine.len()).step_by(step).collect();
        keep.insert(fine.len() - 1);
        let mut needs = [vec![], vec![]];
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for (i, &p) in fine.iter().enumerate() {
            let across = self.normal(p, origin).cross(tangent(&fine, i)).normalize();
            for (k, side) in [-1., 1.].iter().enumerate() {
                let height = [0., 0.005, 0.01]
                    .into_iter()
                    .map(|v| self.arm_height(self.project(p + across * v * *side, origin), origin))
                    .fold(0., f64::max);
                if height > 0. && height + 0.0028 > self.gap {
                    needs[k].push((distances[i], height + 0.0028));
                    lo = lo.min(distances[i]);
                    hi = hi.max(distances[i]);
                }
            }
        }
        keep.extend(
            (0..fine.len()).filter(|&i| distances[i] >= lo - 0.006 && distances[i] <= hi + 0.006),
        );
        let path: Vec<_> = keep.iter().map(|&i| fine[i]).collect();
        let mut peak = 0_f64;
        let mut rows = [vec![], vec![], vec![]];
        for (j, &i) in keep.iter().enumerate() {
            let p = path[j];
            let ear = self
                .ears
                .iter()
                .map(|&q| p.distance(q))
                .fold(0.015, f64::min);
            let gap = |k: usize| {
                needs[k]
                    .iter()
                    .map(|&(s, h)| h - ((distances[i] - s).abs() - 0.002).max(0.))
                    .fold(self.gap + extra, f64::max)
                    + 0.0015 * (1. - ear / 0.015)
            };
            let left = gap(0);
            let right = gap(1);
            peak = peak.max(left).max(right);
            let across = self.normal(p, origin).cross(tangent(&path, j)).normalize();
            for (k, (offset, height)) in [(-0.01, left), (0., left.max(right)), (0.01, right)]
                .into_iter()
                .enumerate()
            {
                if k == 1 && !middle {
                    continue;
                }
                let q = self.project(p + across * offset, origin);
                let v = q + self.normal(q, origin) * height;
                let rim = rim_height(v - Vec3::Z * 0.060);
                let t = ((v.y - rim + 0.010) / 0.012).clamp(0., 1.);
                rows[k].push(if t > 0. {
                    v.lerp((self.shell)(v), t)
                } else {
                    v
                });
            }
        }
        add(
            doc,
            &rows.concat(),
            grid(path.len() - 1, if middle { 2 } else { 1 }),
            origin,
        );
        peak
    }
}
pub fn build(
    doc: &mut Doc,
    tri: &[Triangle],
    arms: &[Triangle],
    ears: &[Vec3],
    seat: f64,
    shell: &dyn Fn(Vec3) -> Vec3,
) -> usize {
    let samples = tri
        .iter()
        .map(|&[a, b, c]| ((a + b + c) / 3., (b - a).cross(c - a).normalize_or_zero()))
        .collect();
    let surface = Surface {
        tri,
        samples,
        arms,
        ears,
        gap: seat + 0.002,
        shell,
    };
    let mut strap = Doc::default();
    let mut buckle = Doc::default();
    let mut cup = Doc::default();
    for sign in [1., -1.] {
        let mirror = |[x, y, z]: [f64; 3]| Vec3::new(x * sign, y, z);
        let joint = [0.057, 1.588, 0.036];
        let front = [
            [0.074, 1.724, 0.071],
            [0.074, 1.700, 0.069],
            [0.072, 1.672, 0.067],
            [0.068, 1.645, 0.062],
            [0.063, 1.615, 0.052],
            joint,
        ]
        .map(mirror);
        let rear = [
            [0.052, 1.668, -0.016],
            [0.056, 1.645, -0.012],
            [0.058, 1.620, -0.006],
            [0.058, 1.601, 0.012],
            joint,
        ]
        .map(mirror);
        let chin = [
            joint,
            [0.055, 1.582, 0.064],
            [0.045, 1.566, 0.088],
            [0.030, 1.550, 0.108],
        ]
        .map(mirror);
        let f = surface.strap(&mut strap, &front, INNER, 4, false, 0.);
        let r = surface.strap(&mut strap, &rear, INNER, 4, true, 0.0002);
        surface.strap(&mut strap, &chin, CUP, 6, false, 0.0004);
        if sign < 0. {
            println!(
                "chin strap: front_gap_max {:.1}, rear_gap_max {:.1} mm",
                f * 1000.,
                r * 1000.
            );
        }
        surface.patch(
            &mut buckle,
            [INNER, mirror(joint)],
            Vec3::Y,
            [0.015, 0.012],
            [2, 1],
            seat + 0.004,
        );
    }
    surface.patch(
        &mut cup,
        [CUP, Vec3::new(0., 1.538, 0.112)],
        Vec3::new(0., 0.35, 1.),
        [0.025, 0.017],
        [5, 4],
        seat + 0.003,
    );
    let count = doc.faces.len();
    for (name, part, material) in [
        ("chin_strap", strap, "nylon_webbing"),
        ("chin_buckle", buckle, "polymer_black"),
        ("chin_cup", cup, "polymer_black"),
    ] {
        doc.add(name, &part.points, &part.faces, None, Some(material), None);
    }
    doc.faces.len() - count
}
