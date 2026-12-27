use super::{
    body::Body,
    math::{add, cross, dot, index, len, mix, mul, sub, unit, Face, Point},
};
use std::{collections::BTreeMap, f64::consts::TAU};

pub struct Random(pub u64);
impl Random {
    pub fn uniform(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        f64::from_bits(0x3ff0_0000_0000_0000 | (self.0 >> 12)) - 1.
    }
    pub fn normal(&mut self) -> f64 {
        (-2. * (1. - self.uniform()).ln()).sqrt() * (TAU * self.uniform()).cos()
    }
}
fn cell(p: Point) -> [i32; 3] {
    use num_traits::ToPrimitive;
    p.map(|x| (x / 32.).floor().to_i32().unwrap_or_default())
}
pub fn occlusion(body: &Body) -> Vec<f64> {
    let mut families = BTreeMap::<&str, Vec<Face>>::new();
    let mut start = 0;
    for s in &body.solids {
        let owner = match s.part.as_str() {
            "shorts" | "breast_pockets" | "shirt_collar" => &s.part,
            name => body.parents.get(name).unwrap_or(&s.part),
        };
        let end = start + s.triangles.len();
        families
            .entry(owner)
            .or_default()
            .extend_from_slice(&body.faces[start..end]);
        start = end;
    }
    let mut values = vec![1.; body.points.len()];
    for faces in families.values() {
        let mut normals = BTreeMap::new();
        let mut total = 0.;
        let mut areas = Vec::new();
        let mut rng = Random(37);
        for &face in faces {
            let [a, b, c] = face.map(|i| body.points[i]);
            let axis = cross(sub(b, a), sub(c, a));
            total += len(axis);
            areas.push(total);
            for k in face {
                let n = normals.entry(k).or_insert([0.; 3]);
                *n = add(*n, axis);
            }
        }
        let mut samples = std::collections::HashMap::<[i32; 3], Vec<Point>>::new();
        for _ in 0..index(total * 0.022).max(1400) {
            let target = rng.uniform() * total;
            let [a, b, c] = faces[areas
                .partition_point(|&area| area <= target)
                .min(faces.len() - 1)]
            .map(|i| body.points[i]);
            let point = mix(a, mix(b, c, rng.uniform()), rng.uniform().sqrt());
            samples.entry(cell(point)).or_default().push(point);
        }
        let mut nearest = Vec::new();
        for (id, normal) in normals {
            let p = body.points[id];
            let normal = unit(normal);
            let probe = add(p, mul(normal, 8.));
            let [cx, cy, cz] = cell(probe);
            nearest.clear();
            for x in cx - 1..=cx + 1 {
                for y in cy - 1..=cy + 1 {
                    for z in cz - 1..=cz + 1 {
                        if let Some(group) = samples.get(&[x, y, z]) {
                            for &q in group {
                                let delta = sub(q, probe);
                                nearest.push((dot(delta, delta), q));
                            }
                        }
                    }
                }
            }
            if nearest.len() > 80 {
                nearest.select_nth_unstable_by(80, |a, b| a.0.total_cmp(&b.0));
                nearest.truncate(80);
            }
            let cover = nearest
                .iter()
                .map(|&(d, q)| {
                    let delta = sub(q, p);
                    ((dot(delta, normal) - 0.8) / len(delta).max(2.)).clamp(0., 1.)
                        * (-d.sqrt() / 29.).exp()
                })
                .sum::<f64>();
            values[id] = (1. - 2.5 * cover / 80.).clamp(0.32, 1.);
        }
    }
    values
}
