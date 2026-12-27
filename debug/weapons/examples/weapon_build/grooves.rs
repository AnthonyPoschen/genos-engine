use super::{
    geometry::{add, check, cross, dot, max, mean, min, mul, quantile, sub, unit, Mesh, Tri, P},
    pictures::rgb,
    Result,
};
use num_traits::ToPrimitive;
use std::path::Path;

struct Map {
    size: usize,
    pixels: Vec<u8>,
}
impl Map {
    fn load(path: &Path) -> Result<Self> {
        let (size, h, pixels) = rgb(path, None)?;
        if size != h {
            return Err("expected a square map".into());
        }
        Ok(Self { size, pixels })
    }
    fn sample(&self, [horizontal, vertical]: [f64; 2], grey: bool) -> P {
        let [x, y] =
            [horizontal, vertical].map(|a| a * self.size.to_f64().unwrap_or_default() - 0.5);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let pixel = |dx: f64, dy: f64| {
            let [col, line] = [x.floor() + dx, y.floor() + dy]
                .map(|a| (a.to_usize().unwrap_or_default()).min(self.size - 1));
            let base = 3 * (line * self.size + col);
            let rgb = [0, 1, 2].map(|k| f64::from(self.pixels[base + k]));
            if grey {
                [dot(rgb, [0.299, 0.587, 0.114]).round(); 3]
            } else {
                rgb.map(|vertical| vertical / 255. * 2. - 1.)
            }
        };
        let row = |dy| add(mul(pixel(0., dy), 1. - fx), mul(pixel(1., dy), fx));
        add(mul(row(0.), 1. - fy), mul(row(1.), fy))
    }
}

struct Patch {
    p: Tri,
    uv: Option<[[f64; 2]; 3]>,
}
impl Patch {
    fn hit(&self, y: f64, z: f64) -> Option<(f64, P)> {
        let [origin, second, third] = self.p;
        let e1 = sub(second, origin);
        let e2 = sub(third, origin);
        let dir = [-1., 0., 0.];
        let side = cross(dir, e2);
        let det = dot(e1, side);
        if det.abs() <= 1e-12 {
            return None;
        }
        let offset = sub([0.1, y, z], origin);
        let u = dot(offset, side) / det;
        let plane = cross(offset, e1);
        let v = dot(plane, dir) / det;
        let distance = dot(e2, plane) / det;
        (u >= 0. && v >= 0. && u + v <= 1. && distance > 0.)
            .then_some((distance, [1. - u - v, u, v]))
    }
    fn sample(&self, weights: P, normal: &Map, albedo: &Map) -> Option<(P, f64)> {
        let uv = self.uv?;
        let pos = [0, 1].map(|i| dot(weights, uv.map(|q| q[i])));
        let [a, b, c] = self.p;
        let e1 = sub(b, a);
        let e2 = sub(c, a);
        let [du1, dv1] = [0, 1].map(|i| uv[1][i] - uv[0][i]);
        let [du2, dv2] = [0, 1].map(|i| uv[2][i] - uv[0][i]);
        let inv = (du1 * dv2 - du2 * dv1).recip();
        let horizontal = mul(sub(mul(e1, dv2), mul(e2, dv1)), inv);
        let vertical = mul(sub(mul(e2, du1), mul(e1, du2)), inv);
        let mut outward = unit(cross(e1, e2));
        if outward[0] < 0. {
            outward = mul(outward, -1.);
        }
        let tangent = unit(sub(horizontal, mul(outward, dot(outward, horizontal))));
        let mut bt = cross(outward, tangent);
        if dot(bt, vertical) < 0. {
            bt = mul(bt, -1.);
        }
        let [red, green, blue] = normal.sample(pos, false);
        Some((
            unit(add(
                add(mul(tangent, red), mul(bt, green)),
                mul(outward, blue),
            )),
            albedo.sample(pos, true)[0],
        ))
    }
}

fn depth(row: &[(f64, f64, f64)]) -> f64 {
    if row.len() < 20 {
        return 0.;
    }
    let count = row.len().to_f64().unwrap_or_default();
    let z0 = row.iter().map(|p| p.0).sum::<f64>() / count;
    let slope = row.iter().map(|p| (p.0 - z0) * p.1).sum::<f64>()
        / row.iter().map(|p| (p.0 - z0).powi(2)).sum::<f64>();
    let h: Vec<_> = row.iter().map(|p| p.1 - slope * (p.0 - z0)).collect();
    let median = quantile(row.iter().map(|p| p.2).collect(), 0.5);
    let dev: Vec<_> = row.iter().map(|p| (p.2 - median).abs()).collect();
    let low = quantile(dev.clone(), 0.4);
    let high = quantile(dev.clone(), 0.8).max(8.);
    if dev.iter().filter(|&&x| x > high).count() < 3 {
        return 0.;
    }
    let mut local = Vec::new();
    for (i, p) in row.iter().enumerate() {
        if dev[i] <= high {
            continue;
        }
        let near: Vec<_> = row
            .iter()
            .enumerate()
            .filter(|(k, q)| dev[*k] < low && (q.0 - p.0).abs() < 0.0008)
            .map(|(k, _)| h[k])
            .collect();
        if !near.is_empty() {
            local.push(quantile(near, 0.5) - h[i]);
        }
    }
    quantile(local, 0.9)
}
pub fn run(mesh: &Mesh, path: &Path, fails: &mut usize) -> Result<()> {
    let stem = path.with_extension("");
    let map = |suffix: &str| Map::load(Path::new(&format!("{}_{suffix}.png", stem.display())));
    let normal = map("normal")?;
    let albedo = map("albedo")?;
    let selector = mesh.family("selector");
    let (z, y) = (mean(&selector, 2), mean(&selector, 1));
    for (word, wz, wy) in [
        ("SAFE", z + 0.0215, y),
        ("SEMI", z, y + 0.0105),
        ("AUTO", z - 0.0215, y),
    ] {
        let tris: Vec<_> = mesh
            .tris
            .iter()
            .zip(&mesh.uv)
            .filter_map(|(tri, &uv)| {
                let p = tri.map(|i| mesh.points[i]);
                (min(&p, 2) <= wz + 0.0065
                    && max(&p, 2) >= wz - 0.0065
                    && min(&p, 1) <= wy + 0.0011
                    && max(&p, 1) >= wy - 0.0011)
                    .then_some(Patch { p, uv })
            })
            .collect();
        let mut best = 0_f64;
        for k in 0..7 {
            let mut h = 0.;
            let y = wy - 0.0011 + f64::from(k) * 0.0022 / 6.;
            let mut row = Vec::new();
            let start = wz - 0.0065;
            let spacing = (start + 0.00004) - start;
            let count = ((wz + 0.0065 - start) / 0.00004)
                .ceil()
                .to_usize()
                .unwrap_or_default();
            for i in 0..count {
                let z = start + i.to_f64().unwrap_or_default() * spacing;
                let hit = tris
                    .iter()
                    .filter_map(|tri| tri.hit(y, z).map(|(t, w)| (t, w, tri)))
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((wn, fill)) = hit.and_then(|(_, w, t)| t.sample(w, &normal, &albedo)) {
                    h -= wn[2] / wn[0].max(0.2) * 0.00004;
                    row.push((z, h, fill));
                }
            }
            best = best.max(depth(&row));
        }
        check(
            fails,
            word,
            best >= 0.00015,
            format!("groove depth {:.3} mm", best * 1000.),
        );
    }
    Ok(())
}
