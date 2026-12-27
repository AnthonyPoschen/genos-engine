use super::{model::num, read, Result, Value};
use num_traits::ToPrimitive;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

pub type P = [f64; 3];
pub type Tri = [P; 3];
pub fn point(v: &Value) -> P {
    [0, 1, 2].map(|i| num(&v[i]))
}
pub fn add(a: P, b: P) -> P {
    [0, 1, 2].map(|i| a[i] + b[i])
}
pub fn sub(a: P, b: P) -> P {
    [0, 1, 2].map(|i| a[i] - b[i])
}
pub fn mul(a: P, k: f64) -> P {
    a.map(|v| v * k)
}
pub fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: P, b: P) -> P {
    [0, 1, 2].map(|i| a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3])
}
pub fn length(a: P) -> f64 {
    dot(a, a).sqrt()
}
pub fn unit(a: P) -> P {
    mul(a, 1. / length(a))
}
pub fn min(p: &[P], i: usize) -> f64 {
    p.iter().map(|q| q[i]).fold(f64::INFINITY, f64::min)
}
pub fn max(p: &[P], i: usize) -> f64 {
    p.iter().map(|q| q[i]).fold(f64::NEG_INFINITY, f64::max)
}
pub fn mean(p: &[P], i: usize) -> f64 {
    p.iter().map(|q| q[i]).sum::<f64>() / p.len().to_f64().unwrap_or_default()
}
pub fn quantile(mut v: Vec<f64>, t: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_unstable_by(f64::total_cmp);
    let x = t * (v.len() - 1).to_f64().unwrap_or_default();
    v[x.floor().to_usize().unwrap_or_default()] * (1. - x.fract())
        + v[x.ceil().to_usize().unwrap_or_default()] * x.fract()
}

pub struct Mesh {
    pub points: Vec<P>,
    pub tris: Vec<[usize; 3]>,
    pub uv: Vec<Option<[[f64; 2]; 3]>>,
    pub parts: HashMap<String, Vec<usize>>,
    parents: HashMap<String, String>,
    pub sockets: HashMap<String, Value>,
    pub slots: Vec<Value>,
}
impl Mesh {
    pub fn load(path: &Path) -> Result<Self> {
        let doc = read(path)?;
        let mesh = &doc["mesh"];
        let vertices = mesh["vertices"].as_array().ok_or("missing mesh vertices")?;
        let mut indices = HashMap::new();
        let mut points = Vec::new();
        for (i, row) in vertices.iter().enumerate() {
            indices.insert(row[0].as_u64().ok_or("expected u64")?, i);
            points.push([1, 2, 3].map(|k| num(&row[k])));
        }
        let id = |vertices: &Value| {
            indices
                .get(&vertices.as_u64().ok_or("invalid vertex")?)
                .copied()
                .ok_or("unknown vertex")
        };
        let mut tris = Vec::new();
        let mut parts = HashMap::new();
        let mut parents = HashMap::new();
        let mut uv = Vec::new();
        let mut coords = HashMap::new();
        for row in mesh["uvs"].as_array().into_iter().flatten() {
            coords.insert(
                (row[0].as_u64().ok_or("invalid UV face")?, id(&row[1])?),
                [num(&row[2]), num(&row[3])],
            );
        }
        for f in mesh["faces"].as_array().ok_or("missing faces")? {
            let verts = f[1].as_array().ok_or("invalid face")?;
            for pair in verts[1..].windows(2) {
                let tri = [id(&verts[0])?, id(&pair[0])?, id(&pair[1])?];
                tris.push(tri);
                let face_id = f[0].as_u64().ok_or("invalid face")?;
                let pos = tri.map(|k| coords.get(&(face_id, k)).copied());
                uv.push(match pos {
                    [Some(a), Some(b), Some(c)] => Some([a, b, c]),
                    _ => None,
                });
            }
        }
        for part in mesh["parts"].as_array().ok_or("missing parts")? {
            let name = part["name"].as_str().ok_or("expected str")?;
            parts.insert(
                name.to_owned(),
                part["vertices"]
                    .as_array()
                    .ok_or("expected array")?
                    .iter()
                    .map(id)
                    .collect::<std::result::Result<Vec<_>, _>>()?,
            );
            if let Some(parent) = part["parent"].as_str() {
                parents.insert(name.to_owned(), parent.to_owned());
            }
        }
        let sockets = doc["sockets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| Some((s["name"].as_str()?.to_owned(), s.clone())))
            .collect();
        let slots = mesh["slots"].as_array().cloned().unwrap_or_default();
        Ok(Self {
            points,
            tris,
            uv,
            parts,
            parents,
            sockets,
            slots,
        })
    }
    pub fn socket(&self, name: &str) -> P {
        point(&self.sockets[name]["position"])
    }
    pub fn ids(&self, name: &str) -> HashSet<usize> {
        let mut out = HashSet::new();
        let mut queue = vec![name];
        while let Some(n) = queue.pop() {
            out.extend(self.parts.get(n).into_iter().flatten().copied());
            queue.extend(
                self.parents
                    .iter()
                    .filter(|(_, par)| *par == n)
                    .map(|(child, _)| child.as_str()),
            );
        }
        out
    }
    pub fn part(&self, name: &str) -> Vec<P> {
        self.parts[name].iter().map(|&i| self.points[i]).collect()
    }
    pub fn family(&self, name: &str) -> Vec<P> {
        self.ids(name).into_iter().map(|i| self.points[i]).collect()
    }
    pub fn triangles(&self, names: &[&str]) -> Vec<Tri> {
        let ids: HashSet<_> = names
            .iter()
            .flat_map(|&name| self.parts.get(name).into_iter().flatten().copied())
            .collect();
        self.tris
            .iter()
            .filter(|tri| tri.iter().all(|i| ids.contains(i)))
            .map(|tri| tri.map(|i| self.points[i]))
            .collect()
    }
}

fn distance(point: P, [a, b, c]: Tri) -> f64 {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(point, a);
    let normal = cross(ab, ac);
    let nn = dot(normal, normal);
    if nn < 1e-18 {
        return f64::INFINITY;
    }
    let weight_b = dot(cross(ap, ac), normal);
    let weight_c = dot(cross(ab, ap), normal);
    if weight_b >= 0. && weight_c >= 0. && weight_b + weight_c <= nn {
        return dot(ap, normal).abs() / nn.sqrt();
    }
    [(a, b), (b, c), (c, a)]
        .into_iter()
        .map(|(start, end)| {
            let edge = sub(end, start);
            let offset = sub(point, start);
            length(sub(
                offset,
                mul(edge, (dot(offset, edge) / dot(edge, edge)).clamp(0., 1.)),
            ))
        })
        .fold(f64::INFINITY, f64::min)
}
pub struct Surface {
    lo: P,
    hi: P,
    leaf: Vec<Tri>,
    children: Option<Box<[Surface; 2]>>,
}
impl Surface {
    pub fn new(tris: &mut [Tri]) -> Self {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in tris.iter().flatten() {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        let mut s = Self {
            lo,
            hi,
            leaf: Vec::new(),
            children: None,
        };
        if tris.len() <= 8 {
            s.leaf = tris.to_vec();
        } else {
            let size = sub(hi, lo);
            let axis = (0..3)
                .max_by(|&a, &b| size[a].total_cmp(&size[b]))
                .unwrap_or_default();
            let middle = tris.len() / 2;
            let centre = |t: &Tri| t[0][axis] + t[1][axis] + t[2][axis];
            tris.select_nth_unstable_by(middle, |a, b| centre(a).total_cmp(&centre(b)));
            let (a, b) = tris.split_at_mut(middle);
            s.children = Some(Box::new([Self::new(a), Self::new(b)]));
        }
        s
    }
    pub fn nearest(&self, p: P, mut limit: f64) -> f64 {
        if (0..3).any(|i| p[i] < self.lo[i] - limit || p[i] > self.hi[i] + limit) {
            return limit;
        }
        if let Some(pair) = &self.children {
            for child in pair {
                limit = child.nearest(p, limit);
            }
        } else {
            for &t in &self.leaf {
                limit = limit.min(distance(p, t));
            }
        }
        limit
    }
    pub fn gap(&self, points: &[P]) -> f64 {
        points
            .iter()
            .fold(f64::INFINITY, |d, &p| self.nearest(p, d))
    }
}
pub fn check(fails: &mut usize, label: &str, ok: bool, detail: impl std::fmt::Display) {
    println!("{} {label}: {detail}", if ok { "PASS" } else { "FAIL" });
    *fails += usize::from(!ok);
}
pub fn finish(fails: usize) -> Result<()> {
    if fails != 0 {
        return Err(format!("FAIL ({fails} failed)").into());
    }
    println!("PASS (0 failed)");
    Ok(())
}
