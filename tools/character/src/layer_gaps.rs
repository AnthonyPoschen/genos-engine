//! Triangulation and signed normal-ray measurements for clothing fits.
use crate::{Result, Vec3};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::Path,
};
pub type Faces = Vec<Vec<usize>>;
pub type Vertices = BTreeSet<usize>;
pub struct Mesh {
    pub ids: Vec<u64>,
    pub pos: Vec<Vec3>,
    pub index: HashMap<u64, usize>,
    pub faces: Faces,
    pub parts: BTreeMap<String, Value>,
}
#[derive(Deserialize)]
struct Document {
    mesh: Raw,
}
#[derive(Deserialize)]
struct Raw {
    vertices: Vec<(u64, f64, f64, f64)>,
    faces: Vec<Value>,
    parts: Vec<Value>,
}
/// # Errors
/// Rejects unreadable documents, duplicate vertex IDs or missing face vertices.
pub fn load(path: &Path) -> Result<Mesh> {
    let m = serde_json::from_slice::<Document>(&fs::read(path)?)?.mesh;
    let mut ids = vec![];
    let mut pos = vec![];
    let mut index = HashMap::new();
    for (id, x, y, z) in m.vertices {
        if index.insert(id, ids.len()).is_some() {
            return Err("duplicate vertex ID".into());
        }
        ids.push(id);
        pos.push(Vec3::new(x, y, z));
    }
    let mut faces = vec![];
    for f in m.faces {
        let mut face = vec![];
        for id in f[1].as_array().ok_or("invalid face")? {
            face.push(
                *index
                    .get(&id.as_u64().ok_or("invalid vertex ID")?)
                    .ok_or("missing face vertex")?,
            );
        }
        faces.push(face);
    }
    let mut parts = BTreeMap::new();
    for p in m.parts {
        parts.insert(p["name"].as_str().ok_or("missing part name")?.to_owned(), p);
    }
    Ok(Mesh {
        ids,
        pos,
        index,
        faces,
        parts,
    })
}
impl Mesh {
    /// # Errors
    /// Reports missing parts or vertices and cycles in the part hierarchy.
    pub fn tree(&self, name: &str) -> Result<Vertices> {
        let mut out = Vertices::new();
        let mut seen = BTreeSet::new();
        let mut queue = vec![name];
        while let Some(n) = queue.pop() {
            if !seen.insert(n) {
                return Err("cyclic part hierarchy".into());
            }
            let part = self
                .parts
                .get(n)
                .ok_or_else(|| format!("unknown part {n}"))?;
            for v in part["vertices"].as_array().ok_or("missing vertices")? {
                out.insert(
                    *self
                        .index
                        .get(&v.as_u64().ok_or("invalid ID")?)
                        .ok_or("missing part vertex")?,
                );
            }
            for (key, value) in &self.parts {
                if value["parent"] == n {
                    queue.push(key);
                }
            }
        }
        Ok(out)
    }
    /// # Errors
    /// Propagates malformed part hierarchies from [`Self::tree`].
    pub fn part_faces(&self, name: &str) -> Result<(Faces, Vertices)> {
        let vertices = self.tree(name)?;
        Ok((
            self.faces
                .iter()
                .filter(|f| f.iter().all(|i| vertices.contains(i)))
                .cloned()
                .collect(),
            vertices,
        ))
    }
}
#[must_use]
pub fn tris(faces: &[Vec<usize>]) -> Vec<[usize; 3]> {
    faces
        .iter()
        .flat_map(|f| (2..f.len()).map(move |i| [f[0], f[i - 1], f[i]]))
        .collect()
}
#[must_use]
pub fn vertex_normals(
    pos: &[Vec3],
    faces: &[Vec<usize>],
    verts: &Vertices,
) -> (Vec<usize>, Vec<Vec3>) {
    let mut sums = vec![Vec3::ZERO; pos.len()];
    for face in faces {
        let normal: Vec3 = face
            .iter()
            .zip(face.iter().cycle().skip(1))
            .map(|(&i, &j)| pos[i].cross(pos[j]))
            .sum();
        for &v in face {
            sums[v] += normal;
        }
    }
    verts
        .iter()
        .map(|&v| (v, sums[v].normalize_or_zero()))
        .unzip()
}
#[must_use]
pub fn intersect(origin: Vec3, dir: Vec3, [a, b, c]: [Vec3; 3]) -> Option<f64> {
    let edge = b - a;
    let other = c - a;
    let cross = dir.cross(other);
    let det = edge.dot(cross);
    if det.abs() <= 1e-14 {
        return None;
    }
    let delta = origin - a;
    let bary_u = delta.dot(cross) / det;
    let parallel = delta.cross(edge);
    let bary_v = dir.dot(parallel) / det;
    (bary_u >= 0. && bary_v >= 0. && bary_u + bary_v <= 1.).then(|| other.dot(parallel) / det)
}
// Sort by the widest dimension. The triangle radius makes the interval
// conservative even for long thin triangles at a clothing seam.
fn hits(
    origins: &[Vec3],
    directions: &[Vec3],
    triangles: &[[Vec3; 3]],
    reach: f64,
) -> Vec<(f64, f64, Vec3)> {
    let mut centers = vec![];
    let mut radius = 0_f64;
    let mut lo = Vec3::splat(f64::INFINITY);
    let mut hi = -lo;
    for (i, tri) in triangles.iter().enumerate() {
        let center = tri.iter().sum::<Vec3>() / 3.;
        for p in tri {
            radius = radius.max(center.distance(*p));
        }
        centers.push((center, i));
        lo = lo.min(center);
        hi = hi.max(center);
    }
    let axis = (hi - lo).max_position();
    centers.sort_unstable_by(|a, b| a.0[axis].total_cmp(&b.0[axis]));
    origins
        .iter()
        .zip(directions)
        .map(|(&p, &dir)| {
            let dist = radius + reach;
            let start = centers.partition_point(|(c, _)| c[axis] < p[axis] - dist);
            let end = centers.partition_point(|(c, _)| c[axis] <= p[axis] + dist);
            let (mut front, mut back, mut normal) = (f64::INFINITY, f64::INFINITY, Vec3::ZERO);
            for &(center, i) in &centers[start..end] {
                if center.distance_squared(p) > dist * dist {
                    continue;
                }
                let tri = triangles[i];
                if let Some(t) = intersect(p, dir, tri) {
                    if t.abs() > reach || t.abs() <= 1e-9 {
                        continue;
                    }
                    if t < 0. {
                        back = back.min(-t);
                    } else if t < front {
                        front = t;
                        normal = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize_or_zero();
                    }
                }
            }
            (front, back, normal)
        })
        .collect()
}
#[must_use]
pub fn ray_hits(
    origins: &[Vec3],
    directions: &[Vec3],
    triangles: &[[Vec3; 3]],
    reach: f64,
) -> (Vec<f64>, Vec<f64>) {
    hits(origins, directions, triangles, reach)
        .into_iter()
        .map(|(f, b, _)| (f, b))
        .unzip()
}
#[must_use]
pub fn facing_hits(
    origins: &[Vec3],
    directions: &[Vec3],
    triangles: &[[Vec3; 3]],
    reach: f64,
) -> (Vec<f64>, Vec<Vec3>) {
    hits(origins, directions, triangles, reach)
        .into_iter()
        .map(|(f, _, n)| (f, n))
        .unzip()
}
#[test]
fn rays_separate_front_and_back() {
    let tri = |z| {
        [
            Vec3::new(-1., -1., z),
            Vec3::new(1., -1., z),
            Vec3::new(0., 1., z),
        ]
    };
    let faces = [tri(-0.01), tri(0.03)];
    let (a, b) = ray_hits(&[Vec3::ZERO], &[Vec3::Z], &faces, 0.05);
    assert_eq!((a, b), (vec![0.03], vec![0.01]));
    let (a, b) = facing_hits(&[Vec3::ZERO], &[Vec3::Z], &faces, 0.02);
    assert!(a[0].is_infinite());
    assert_eq!(b, [Vec3::ZERO]);
}
