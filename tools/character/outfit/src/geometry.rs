use super::{tris, Body, Faces, Result, Set, Vec3};
pub type Triangle = [Vec3; 3];
impl Body {
    /// # Errors
    /// Unknown part.
    pub fn surface(&self, name: &str) -> Result<(Faces, Set)> {
        let vs = self.tree(name)?;
        Ok((
            self.faces
                .iter()
                .filter(|(_, f)| f.iter().all(|i| vs.contains(i)))
                .map(|(_, f)| f.clone())
                .collect(),
            vs,
        ))
    }
    /// # Errors
    /// Unknown part.
    pub fn triangles(&self, name: &str) -> Result<Vec<Triangle>> {
        Ok(points(&self.pos, &tris(&self.surface(name)?.0)))
    }
}
#[must_use]
pub fn points(pos: &[Vec3], indices: &[[usize; 3]]) -> Vec<Triangle> {
    indices.iter().map(|f| f.map(|i| pos[i])).collect()
}
#[must_use]
pub fn rim_height(d: Vec3) -> f64 {
    let a = d.x.atan2(d.z).abs();
    if a < 1. {
        1.712 - 0.006 * a * a
    } else {
        1.706 - 0.066 * ((a - 1.9) / 0.7).clamp(0., 1.)
    }
}
#[must_use]
pub fn interp(value: f64, table: &[(f64, f64)]) -> f64 {
    if value <= table[0].0 {
        return table[0].1;
    }
    for w in table.windows(2) {
        let [(a, b), (c, d)] = [w[0], w[1]];
        if value <= c {
            return b + (d - b) * (value - a) / (c - a);
        }
    }
    table[table.len() - 1].1
}
#[must_use]
pub fn nearest(pos: &[Vec3], ids: &[usize], p: Vec3, n: usize) -> Vec<usize> {
    let mut best: Vec<(f64, usize)> = Vec::with_capacity(n + 1);
    for &i in ids {
        let d = pos[i].distance_squared(p);
        if best.len() == n && best[n - 1].0 <= d {
            continue;
        }
        let j = best.partition_point(|&(v, _)| v <= d);
        best.insert(j, (d, i));
        best.truncate(n);
    }
    best.iter().map(|&(_, i)| i).collect()
}
#[must_use]
pub fn percentile(mut values: Vec<f64>, fraction: f64) -> f64 {
    use num_traits::ToPrimitive;
    if values.is_empty() {
        return f64::NAN;
    }
    values.sort_by(f64::total_cmp);
    let x = super::num(values.len() - 1) * fraction.clamp(0., 1.);
    let i = x.to_usize().unwrap_or(0);
    values[i] + x.fract() * (values[(i + 1).min(values.len() - 1)] - values[i])
}
#[must_use]
pub fn bounds(data: &[Vec3]) -> (Vec3, Vec3) {
    data.iter()
        .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), &p| {
            (lo.min(p), hi.max(p))
        })
}

/// Ericson, Real-Time Collision Detection §5.1.5.
fn projection(point: Vec3, [a, b, c]: Triangle) -> Vec3 {
    let ab = b - a;
    let ac = c - a;
    let d1 = ab.dot(point - a);
    let d2 = ac.dot(point - a);
    let d3 = ab.dot(point - b);
    let d4 = ac.dot(point - b);
    let d5 = ab.dot(point - c);
    let d6 = ac.dot(point - c);
    if d6 >= 0. && d5 <= d6 {
        return c;
    }
    if d3 >= 0. && d4 <= d3 {
        return b;
    }
    if d1 <= 0. && d2 <= 0. {
        return a;
    }
    let va = d3 * d6 - d5 * d4;
    let vb = d5 * d2 - d1 * d6;
    let vc = d1 * d4 - d3 * d2;
    if va <= 0. && d4 >= d3 && d5 >= d6 {
        return b + (c - b) * ((d4 - d3) / (d4 - d3 + d5 - d6));
    }
    if vb <= 0. && d2 >= 0. && d6 <= 0. {
        return a + ac * (d2 / (d2 - d6));
    }
    if vc <= 0. && d1 >= 0. && d3 <= 0. {
        return a + ab * (d1 / (d1 - d3));
    }
    a + (ab * vb + ac * vc) / (va + vb + vc).max(1e-30)
}
#[must_use]
pub fn closest(p: Vec3, triangles: &[Triangle], reach: f64) -> (f64, Vec3) {
    let mut best = f64::INFINITY;
    let mut near = p;
    let mut range = reach * reach;
    for &tri in triangles {
        let [a, b, c] = tri;
        if p.clamp(a.min(b).min(c), a.max(b).max(c))
            .distance_squared(p)
            > range
        {
            continue;
        }
        let projected = projection(p, tri);
        let distance = p.distance_squared(projected);
        if distance <= range && (!best.is_finite() || distance < range) {
            range = distance;
            near = projected;
            best = if (p - projected).dot((b - a).cross(c - a)) < 0. {
                -distance.sqrt()
            } else {
                distance.sqrt()
            };
        }
    }
    (best, near)
}
/// Normal of a least-squares plane, using Jacobi rotations of the covariance.
#[must_use]
pub fn plane_normal(data: &[Vec3], toward: Vec3) -> Vec3 {
    use super::Mat3;
    let mean = super::centre(data.iter().copied());
    let mut cov = Mat3::ZERO;
    for &p in data {
        let d = p - mean;
        cov += Mat3::from_cols(d * d.x, d * d.y, d * d.z);
    }
    let mut basis = Mat3::IDENTITY;
    for _ in 0..12 {
        for (i, j) in [(0, 1), (1, 2), (0, 2)] {
            if cov.col(i)[j].abs() < 1e-20 {
                continue;
            }
            let angle = 0.5 * (2. * cov.col(i)[j]).atan2(cov.col(i)[i] - cov.col(j)[j]);
            let (s, c) = angle.sin_cos();
            let mut r = Mat3::IDENTITY;
            r.col_mut(i)[i] = c;
            r.col_mut(i)[j] = s;
            r.col_mut(j)[i] = -s;
            r.col_mut(j)[j] = c;
            cov = r.transpose() * cov * r;
            basis *= r;
        }
    }
    let mut k = 0;
    for i in 1..3 {
        if cov.col(i)[i] < cov.col(k)[k] {
            k = i;
        }
    }
    let axis = basis.col(k);
    if axis.dot(toward) < 0. {
        -axis
    } else {
        axis
    }
}
impl Body {
    /// # Errors
    /// Missing part.
    pub fn extras(&self, item: &str, all: bool) -> Result<Set> {
        let mut vs = Set::new();
        for (name, parent) in &self.parent {
            if parent == item && (all || name.starts_with("molle_") || name.starts_with("strap_")) {
                vs.extend(self.tree(name)?);
            }
        }
        Ok(vs)
    }
    /// # Errors
    /// Missing part.
    pub fn mounts(&self, names: &str, exclude: &Set) -> Result<Vec<Triangle>> {
        let mut faces = vec![];
        for name in names.split(',').filter(|n| self.parts.contains_key(*n)) {
            faces.extend(self.surface(name)?.0);
        }
        faces.retain(|f| !f.iter().all(|i| exclude.contains(i)));
        Ok(points(&self.pos, &tris(&faces)))
    }
    #[must_use]
    pub fn with_webbing(&self, names: &str) -> String {
        format!(
            "{names},{}",
            self.names
                .iter()
                .filter(|n| n.starts_with("molle_"))
                .cloned()
                .collect::<Vec<_>>()
                .join(",")
        )
    }
}
pub struct Layer {
    pub pos: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub triangles: Vec<Triangle>,
}
pub struct Crossing {
    pub pos: Vec3,
    pub own: f64,
    pub back: f64,
}
impl Layer {
    /// # Errors
    /// Unknown part.
    pub fn new(body: &Body, name: &str) -> Result<Self> {
        let (faces, vs) = body.surface(name)?;
        let (indices, normals) = super::vertex_normals(&body.pos, &faces, &vs);
        Ok(Self {
            pos: indices.iter().map(|&i| body.pos[i]).collect(),
            normals,
            triangles: points(&body.pos, &tris(&faces)),
        })
    }
    #[must_use]
    pub fn gaps(&self, outer: &[Triangle], reach: f64) -> (Vec<f64>, Vec<Crossing>) {
        let (mut gaps, back) = super::ray_hits(&self.pos, &self.normals, outer, reach);
        let ids: Vec<_> = (0..back.len()).filter(|&i| back[i] < gaps[i]).collect();
        let origins: Vec<_> = ids
            .iter()
            .map(|&i| self.pos[i] - self.normals[i] * 1e-4)
            .collect();
        let dirs: Vec<_> = ids.iter().map(|&i| -self.normals[i]).collect();
        let own = super::ray_hits(&origins, &dirs, &self.triangles, reach).0;
        let mut hits = vec![];
        for (i, d) in ids.into_iter().zip(own) {
            let own = d + 1e-4;
            if own >= back[i] - 1e-4 {
                gaps[i] = -back[i];
            }
            hits.push(Crossing {
                pos: self.pos[i],
                own,
                back: back[i],
            });
        }
        gaps.retain(|g| g.is_finite());
        (gaps, hits)
    }
}
#[must_use]
pub fn linspace(start: f64, end: f64, count: usize) -> Vec<f64> {
    (0..count)
        .map(|i| start + super::num(i) * (end - start) / super::num(count.saturating_sub(1).max(1)))
        .collect()
}
pub fn fill_missing(h: &mut [f64]) {
    let median = percentile(h.iter().copied().filter(|v| v.is_finite()).collect(), 0.5);
    for v in h {
        if !v.is_finite() {
            *v = median;
        }
    }
}
#[must_use]
pub fn hit(tri: &[Triangle], origin: Vec3, dir: Vec3, reach: f64) -> f64 {
    tri.iter()
        .filter_map(|&t| genos_character::layer_gaps::intersect(origin, dir, t))
        .filter(|&h| h > 1e-9 && h <= reach)
        .fold(f64::INFINITY, f64::min)
}
#[must_use]
pub fn resample(path: &[Vec3], count: usize) -> Vec<Vec3> {
    let mut lengths = vec![0.];
    let mut total = 0.;
    for w in path.windows(2) {
        total += w[0].distance(w[1]);
        lengths.push(total);
    }
    linspace(0., total, count)
        .into_iter()
        .map(|x| {
            let i = lengths.partition_point(|&d| d < x).clamp(1, path.len() - 1);
            path[i - 1].lerp(
                path[i],
                (x - lengths[i - 1]) / (lengths[i] - lengths[i - 1]),
            )
        })
        .collect()
}
#[must_use]
pub fn tangent(path: &[Vec3], i: usize) -> Vec3 {
    (path[(i + 1).min(path.len() - 1)] - path[i.saturating_sub(1)]).normalize_or_zero()
}
