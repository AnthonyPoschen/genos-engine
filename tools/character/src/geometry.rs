//! Surface geometry, sections and principal axes for character measurements.
use crate::{
    layer_gaps::{intersect, tris, Mesh},
    Mat3, Result, Vec3,
};
use num_traits::ToPrimitive;
use std::collections::BTreeSet;
#[must_use]
pub fn mean(pts: &[Vec3]) -> Vec3 {
    pts.iter().sum::<Vec3>() / pts.len().to_f64().unwrap_or_default()
}
#[must_use]
pub fn bounds(pts: &[Vec3]) -> (Vec3, Vec3) {
    pts.iter().fold(
        (Vec3::splat(f64::INFINITY), Vec3::splat(f64::NEG_INFINITY)),
        |(lo, hi), &p| (lo.min(p), hi.max(p)),
    )
}
#[must_use]
pub fn axis(pts: &[Vec3]) -> (Vec3, Vec3) {
    let center = mean(pts);
    let mut cov = Mat3::ZERO;
    for pt in pts {
        let v = *pt - center;
        cov += Mat3::from_cols(v * v.x, v * v.y, v * v.z);
    }
    let mut dir = cov
        .col(Vec3::new(cov.x_axis.x, cov.y_axis.y, cov.z_axis.z).max_position())
        .normalize_or_zero();
    for _ in 0..64 {
        let next = (cov * dir).normalize_or_zero();
        if next.distance_squared(dir) < 1e-28 {
            break;
        }
        dir = next;
    }
    (center, dir)
}
#[must_use]
pub fn meet(origin: Vec3, direction: Vec3, other: Vec3, along: Vec3) -> Vec3 {
    let delta = origin - other;
    let cosine = direction.dot(along);
    let den = 1. - cosine * cosine;
    let ta = (cosine * along.dot(delta) - direction.dot(delta)) / den;
    let tb = (along.dot(delta) - cosine * direction.dot(delta)) / den;
    (origin + ta * direction + other + tb * along) * 0.5
}
#[must_use]
pub fn closest(point: Vec3, [start, end, third]: [Vec3; 3]) -> Vec3 {
    let ab = end - start;
    let ac = third - start;
    let normal = ab.cross(ac);
    let area = normal.length_squared();
    if area > 1e-30 {
        let offset = point - start;
        let u = offset.cross(ac).dot(normal) / area;
        let v = ab.cross(offset).dot(normal) / area;
        if u >= 0. && v >= 0. && u + v <= 1. {
            return start + u * ab + v * ac;
        }
    }
    let mut best = start;
    for (a, b) in [(start, end), (end, third), (third, start)] {
        let line = b - a;
        let t = (point - a).dot(line) / line.length_squared();
        let q = a + line * t.clamp(0., 1.);
        if q.distance_squared(point) < best.distance_squared(point) {
            best = q;
        }
    }
    best
}
#[must_use]
pub fn edges(faces: &[Vec<usize>]) -> BTreeSet<(usize, usize)> {
    faces
        .iter()
        .flat_map(|f| {
            f.iter()
                .zip(f.iter().cycle().skip(1))
                .map(|(&i, &j)| (i.min(j), i.max(j)))
        })
        .collect()
}
pub struct Surface {
    pub triangles: Vec<[Vec3; 3]>,
    pub edges: Vec<[Vec3; 2]>,
    pub faces: Vec<Vec<usize>>,
}
impl Surface {
    #[must_use]
    pub fn new(m: &Mesh, faces: Vec<Vec<usize>>) -> Self {
        Self {
            edges: edges(&faces)
                .iter()
                .map(|&(i, j)| [m.pos[i], m.pos[j]])
                .collect(),
            triangles: tris(&faces).iter().map(|t| t.map(|i| m.pos[i])).collect(),
            faces,
        }
    }
    /// # Errors
    /// A named part is absent or has invalid vertices.
    pub fn skin(m: &Mesh, part: Option<&str>, skip: &[&str]) -> Result<Self> {
        let mut keep: BTreeSet<_> = if let Some(name) = part {
            m.direct(name)?.into_iter().collect()
        } else {
            (0..m.pos.len()).collect()
        };
        for name in skip {
            if m.parts.contains_key(*name) {
                for i in m.direct(name)? {
                    keep.remove(&i);
                }
            }
        }
        Ok(Self::new(
            m,
            m.faces
                .iter()
                .filter(|f| f.iter().all(|v| keep.contains(v)))
                .cloned()
                .collect(),
        ))
    }
    #[must_use]
    pub fn cut(&self, origin: Vec3, normal: Vec3) -> Vec<Vec3> {
        self.edges
            .iter()
            .filter_map(|&[a, b]| {
                let da = (a - origin).dot(normal);
                let db = (b - origin).dot(normal);
                (da * db <= 0. && (da - db).abs() > f64::EPSILON)
                    .then(|| a + (b - a) * (da / (da - db)))
            })
            .collect()
    }
    #[must_use]
    pub fn slice_plane(&self, origin: Vec3, normal: Vec3) -> Vec<[Vec3; 2]> {
        let mut segments = vec![];
        for tri in &self.triangles {
            let d = tri.map(|p| (p - origin).dot(normal));
            let mut pts = vec![];
            for i in 0..3 {
                let j = (i + 1) % 3;
                if (d[i] < 0.) != (d[j] < 0.) {
                    pts.push(tri[i] + (tri[j] - tri[i]) * (d[i] / (d[i] - d[j])));
                }
            }
            if let [a, b] = pts.as_slice() {
                segments.push([*a, *b]);
            }
        }
        segments
    }
    #[must_use]
    pub fn inside(&self, p: Vec3) -> bool {
        let dir = Vec3::new(1., 0.0123, 0.0071).normalize();
        self.triangles
            .iter()
            .filter(|&&t| intersect(p, dir, t).is_some_and(|d| d > 1e-9))
            .count()
            % 2
            == 1
    }
    #[must_use]
    pub fn ray(&self, p: Vec3, d: Vec3) -> f64 {
        let dir = d.normalize_or_zero();
        self.triangles
            .iter()
            .filter_map(|&t| intersect(p, dir, t))
            .filter(|&x| x > 1e-9)
            .fold(f64::INFINITY, f64::min)
    }
    #[must_use]
    pub fn chord(&self, p: Vec3, d: Vec3) -> (f64, f64) {
        (self.ray(p, -d), self.ray(p, d))
    }
    #[must_use]
    pub fn distance(&self, p: Vec3) -> (f64, Vec3) {
        self.triangles
            .iter()
            .map(|&t| closest(p, t))
            .map(|q| (q.distance(p), q))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap_or((f64::INFINITY, Vec3::ZERO))
    }
}
impl Mesh {
    /// Direct membership excludes descendant parts.
    /// # Errors
    /// Reports absent parts and malformed vertex references.
    pub fn direct(&self, name: &str) -> Result<Vec<usize>> {
        self.parts
            .get(name)
            .ok_or_else(|| format!("missing part {name}"))?["vertices"]
            .as_array()
            .ok_or("invalid part")?
            .iter()
            .map(|v| {
                Ok(*self
                    .index
                    .get(&v.as_u64().ok_or("bad vertex")?)
                    .ok_or("missing vertex")?)
            })
            .collect()
    }
    /// # Errors
    /// Reports malformed parts or vertex references.
    pub fn points(&self, name: &str) -> Result<Vec<Vec3>> {
        let mut ids = self.direct(name)?;
        ids.sort_by_key(|&i| self.ids[i]);
        Ok(ids.into_iter().map(|i| self.pos[i]).collect())
    }
}
