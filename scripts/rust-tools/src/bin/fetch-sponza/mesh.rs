use genos_tools::Result;
use num_traits::ToPrimitive;
use serde_json::{json, Value};
use std::{collections::HashMap, fs, path::Path};
type Point = [f64; 3];
type Corner = [Option<usize>; 3];
#[derive(Default)]
pub struct Model {
    positions: Vec<Point>,
    normals: Vec<Point>,
    uv: Vec<[f64; 2]>,
    pub groups: Vec<(String, Vec<Corner>)>,
}
fn index(s: &str, n: usize) -> Result<Option<usize>> {
    if s.is_empty() {
        return Ok(None);
    }
    let i = s.parse::<isize>()?;
    let i = if i < 0 {
        n.checked_add_signed(i)
    } else {
        usize::try_from(i)?.checked_sub(1)
    };
    Ok(Some(i.filter(|x| *x < n).ok_or("invalid OBJ index")?))
}
fn corner(s: &str, m: &Model) -> Result<Corner> {
    let mut p = s.split('/');
    let mut next = |n| index(p.next().unwrap_or(""), n);
    Ok([
        next(m.positions.len())?,
        next(m.uv.len())?,
        next(m.normals.len())?,
    ])
}
pub fn parse(path: &Path) -> Result<Model> {
    let mut m = Model::default();
    let mut group = 0;
    for line in String::from_utf8_lossy(&fs::read(path)?).lines() {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("v" | "vn" | "vt") => {
                let mut number =
                    || -> Result<f64> { Ok(words.next().ok_or("short vector")?.parse()?) };
                let (x, y) = (number()?, number()?);
                if line.starts_with("vt ") {
                    m.uv.push([x, 1. - y]);
                } else if line.starts_with("vn ") {
                    m.normals.push([x, y, number()?]);
                } else {
                    m.positions.push([x * 0.01, y * 0.01, number()? * 0.01]);
                }
            }
            Some("usemtl") => {
                let name = words.next().ok_or("missing material")?;
                group = m
                    .groups
                    .iter()
                    .position(|(s, _)| s == name)
                    .unwrap_or_else(|| {
                        m.groups.push((name.into(), vec![]));
                        m.groups.len() - 1
                    });
            }
            Some("f") => {
                let first = corner(words.next().ok_or("short face")?, &m)?;
                let mut prev = corner(words.next().ok_or("short face")?, &m)?;
                for word in words {
                    let v = corner(word, &m)?;
                    m.groups
                        .get_mut(group)
                        .ok_or("missing material")?
                        .1
                        .extend([first, prev, v]);
                    prev = v;
                }
            }
            _ => (),
        }
    }
    Ok(m)
}
fn normal(a: Point, b: Point, c: Point) -> Point {
    let [ux, uy, uz] = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let [vx, vy, vz] = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx];
    let length = n.iter().map(|x| x * x).sum::<f64>().sqrt();
    if length < 1e-12 {
        [0., 1., 0.]
    } else {
        n.map(|x| x / length)
    }
}
#[derive(Default)]
pub struct Buffer {
    pub data: Vec<u8>,
    pub views: Vec<Value>,
    pub accessors: Vec<Value>,
}
impl Buffer {
    fn append(&mut self, kind: &str, count: usize, bytes: impl Iterator<Item = u8>) -> usize {
        let offset = self.data.len();
        self.data.extend(bytes);
        let index = self.views.len();
        let indices = kind == "SCALAR";
        self.views.push(json!({"buffer":0,"byteOffset":offset,"byteLength":self.data.len()-offset,"target":if indices{34963}else{34962}}));
        self.accessors.push(json!({"bufferView":index,"componentType":if indices{5125}else{5126},"type":kind,"count":count}));
        index
    }
    fn floats<const N: usize>(&mut self, values: &[[f64; N]]) -> usize {
        self.append(
            if N == 3 { "VEC3" } else { "VEC2" },
            values.len(),
            values
                .iter()
                .flatten()
                .flat_map(|v| v.to_f32().unwrap_or_default().to_le_bytes()),
        )
    }
    pub fn primitive(
        &mut self,
        model: &Model,
        corners: &[Corner],
        material: usize,
    ) -> Result<Value> {
        let mut seen = HashMap::new();
        let (mut pos, mut uv, mut normals, mut indices) = (vec![], vec![], vec![], vec![]);
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for &[p, t, n] in corners {
            let k = *seen.entry([p, t, n]).or_insert(pos.len());
            if k == pos.len() {
                let point = model.positions[p.ok_or("missing position")?];
                for i in 0..3 {
                    low[i] = low[i].min(point[i]);
                    high[i] = high[i].max(point[i]);
                }
                pos.push(point);
                uv.push(t.map_or([0., 0.], |i| model.uv[i]));
                normals.push(n.map(|i| model.normals[i]));
            }
            indices.push(k);
        }
        for t in indices.as_chunks::<3>().0 {
            if t.iter().any(|&i| normals[i].is_none()) {
                let n = normal(pos[t[0]], pos[t[1]], pos[t[2]]);
                for &i in t {
                    normals[i].get_or_insert(n);
                }
            }
        }
        let p = self.floats(&pos);
        self.accessors[p]["min"] = json!(low);
        self.accessors[p]["max"] = json!(high);
        let n = self.floats(&normals.into_iter().flatten().collect::<Vec<_>>());
        let t = self.floats(&uv);
        let raw = indices
            .into_iter()
            .map(u32::try_from)
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let i = self.append(
            "SCALAR",
            raw.len(),
            raw.into_iter().flat_map(u32::to_le_bytes),
        );
        println!(
            "material {material}: {} triangles, {low:?} to {high:?}",
            corners.len() / 3
        );
        Ok(
            json!({"attributes":{"POSITION":p,"NORMAL":n,"TEXCOORD_0":t},"indices":i,"material":material}),
        )
    }
}
