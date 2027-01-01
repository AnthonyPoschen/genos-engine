//! Geometry and slot application shared by top generation and fit checks.
use super::{
    edges, id, json, list, num, BTreeMap, Body, Faces, Result, Set, Triangle, Value, Vec3,
};
use num_traits::ToPrimitive;
pub const TOOL: &str = "target/release/examples/mesh_do";
pub const VEST: [&str; 7] = [
    "pouch_front_l",
    "pouch_front_c",
    "pouch_front_r",
    "pouch_admin",
    "pouch_side_l",
    "pouch_side_r",
    "back",
];
/// # Errors
/// Missing array.
pub fn array(v: &mut Value) -> Result<&mut Vec<Value>> {
    v.as_array_mut().ok_or_else(|| "missing array".into())
}
pub fn strings(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str)
}
/// # Errors
/// Invalid slot override.
pub fn wear<'a>(
    assignments: impl IntoIterator<Item = &'a str>,
    remove: bool,
) -> Result<BTreeMap<String, String>> {
    let mut choices = BTreeMap::new();
    for item in assignments {
        let (slot, option) = item.split_once('=').ok_or("expected slot=option")?;
        choices.insert(slot.to_owned(), option.to_owned());
        if remove && slot == "armour" && option == "none" {
            for name in VEST {
                choices.insert(name.to_owned(), "none".to_owned());
            }
        }
    }
    Ok(choices)
}
pub type Weights = BTreeMap<String, f64>;
/// # Errors
/// Malformed slot, correction or mesh index.
pub fn worn(
    doc: &Value,
    body: &mut Body,
    choices: &BTreeMap<String, String>,
) -> Result<Vec<(String, Value)>> {
    let mut opts = vec![];
    let mut weights = Weights::new();
    for slot in list(&doc["mesh"]["slots"])? {
        let name = slot["name"].as_str().ok_or("missing slot")?;
        let selected = choices
            .get(name)
            .map(String::as_str)
            .or_else(|| slot["active"].as_str())
            .or_else(|| slot["default"].as_str())
            .or_else(|| {
                if slot["optional"] == true {
                    None
                } else {
                    slot["options"][0]["name"].as_str()
                }
            })
            .unwrap_or("none");
        let value = if selected == "none" {
            if slot["none"].is_null() {
                continue;
            }
            let mut o = slot["none"].clone();
            o["name"] = json!("none");
            o["parts"] = json!([]);
            o
        } else {
            let Some(o) = list(&slot["options"])?
                .iter()
                .find(|o| o["name"] == selected)
            else {
                continue;
            };
            o.clone()
        };
        if let Some(shapes) = value["shapes"].as_object() {
            for (k, v) in shapes {
                let weight = weights.entry(k.clone()).or_default();
                *weight = (*weight + v.as_f64().ok_or("bad weight")?).min(1.);
            }
        }
        opts.push((name.to_owned(), value));
    }
    body.pos = shaped(doc, body, &weights)?;
    Ok(opts)
}
/// # Errors
/// Invalid delta or missing vertex.
pub fn shaped(doc: &Value, body: &Body, weights: &Weights) -> Result<Vec<Vec3>> {
    let mut pos = body.pos.clone();
    for c in list(&doc["mesh"]["correctives"])? {
        let weight = weights
            .get(c["name"].as_str().unwrap_or(""))
            .copied()
            .unwrap_or(0.);
        if weight <= 0. || c["driver"] != "slots" {
            continue;
        }
        for row in list(&c["deltas"])? {
            let delta: Vec3 = serde_json::from_value(json!([row[1], row[2], row[3]]))?;
            pos[id(&row[0])?] += weight * delta;
        }
    }
    Ok(pos)
}
#[must_use]
pub fn adjacency(faces: &Faces) -> BTreeMap<usize, Set> {
    let mut nb = BTreeMap::<usize, Set>::new();
    for f in faces {
        for (i, j) in edges(f) {
            nb.entry(i).or_default().insert(j);
            nb.entry(j).or_default().insert(i);
        }
    }
    nb
}
#[must_use]
pub fn erode(ids: &Set, nb: &BTreeMap<usize, Set>) -> Set {
    ids.iter()
        .copied()
        .filter(|i| nb.get(i).is_none_or(|v| v.is_subset(ids)))
        .collect()
}
#[must_use]
pub fn newell(pos: &[Vec3], face: &[usize]) -> Vec3 {
    edges(face)
        .map(|(i, j)| {
            let a = pos[i];
            let b = pos[j];
            Vec3::new(
                (a.y - b.y) * (a.z + b.z),
                (a.z - b.z) * (a.x + b.x),
                (a.x - b.x) * (a.y + b.y),
            )
        })
        .sum::<Vec3>()
        .normalize_or_zero()
}
#[must_use]
pub fn ray(triangles: &[Triangle], origin: Vec3, dir: Vec3, reach: f64) -> Option<f64> {
    let mut best = reach;
    for &[a, b, c] in triangles {
        let edge = b - a;
        let other = c - a;
        let h = dir.cross(other);
        let det = edge.dot(h);
        if det.abs() <= 1e-14 {
            continue;
        }
        let offset = origin - a;
        let inverse = det.recip();
        let u = offset.dot(h) * inverse;
        if u < -1e-6 || u > 1.000_002 {
            continue;
        }
        let cross = offset.cross(edge);
        let v = cross.dot(dir) * inverse;
        if v < -1e-6 || u + v > 1.000_001 {
            continue;
        }
        let t = other.dot(cross) * inverse;
        if t > 1e-7 && t < best {
            best = t;
        }
    }
    (best < reach).then_some(best)
}
#[derive(Clone, Copy)]
struct Sample {
    point: Vec3,
    face: usize,
}
/// Dense barycentric samples with a balanced 3D search tree.
pub struct Samples {
    samples: Vec<Sample>,
    normals: Vec<Vec3>,
}
fn build(samples: &mut [Sample], axis: usize) {
    if samples.len() < 2 {
        return;
    }
    let (left, _, right) = samples.select_nth_unstable_by(samples.len() / 2, |a, b| {
        a.point[axis].total_cmp(&b.point[axis])
    });
    build(left, (axis + 1) % 3);
    build(right, (axis + 1) % 3);
}
fn query(samples: &[Sample], axis: usize, p: Vec3, best: &mut (f64, Sample)) {
    if samples.is_empty() {
        return;
    }
    let mid = samples.len() / 2;
    let s = samples[mid];
    let d = s.point.distance_squared(p);
    if d < best.0 {
        *best = (d, s);
    }
    let delta = p[axis] - s.point[axis];
    let (mut near, mut far) = (&samples[..mid], &samples[mid + 1..]);
    if delta > 0. {
        std::mem::swap(&mut near, &mut far);
    }
    query(near, (axis + 1) % 3, p, best);
    if delta * delta <= best.0 {
        query(far, (axis + 1) % 3, p, best);
    }
}
impl Samples {
    /// # Errors
    /// Missing faces or impractical sampling density.
    pub fn new(triangles: &[Triangle], step: f64) -> Result<Self> {
        let mut samples = vec![];
        let mut normals = vec![];
        for (face, &[start, end, third]) in triangles.iter().enumerate() {
            let length = start
                .distance(end)
                .max(end.distance(third))
                .max(start.distance(third));
            let n = (length / step)
                .ceil()
                .to_usize()
                .ok_or("invalid sample count")?
                .max(1);
            for i in 0..=n {
                for j in 0..=n - i {
                    samples.push(Sample {
                        point: start
                            + num(i) / num(n) * (end - start)
                            + num(j) / num(n) * (third - start),
                        face,
                    });
                }
            }
            normals.push((end - start).cross(third - start).normalize_or_zero());
        }
        if samples.is_empty() {
            return Err("empty surface".into());
        }
        build(&mut samples, 0);
        Ok(Self { samples, normals })
    }
    #[must_use]
    pub fn closest(&self, p: Vec3) -> (f64, Vec3, Vec3) {
        let mut best = (f64::INFINITY, self.samples[0]);
        query(&self.samples, 0, p, &mut best);
        (best.0.sqrt(), best.1.point, self.normals[best.1.face])
    }
}
impl Body {
    #[must_use]
    pub fn within(&self, vs: &Set) -> Faces {
        self.faces
            .iter()
            .filter(|(_, f)| f.iter().all(|i| vs.contains(i)))
            .map(|(_, f)| f.clone())
            .collect()
    }
    /// # Errors
    /// Unknown part.
    pub fn union(&self, names: &[&str]) -> Result<Set> {
        let mut vs = Set::new();
        for name in names {
            vs.extend(self.tree(name)?);
        }
        Ok(vs)
    }
}
/// Area-weighted vertex normals from a fan about the first corner.
/// Keep this accumulation order so that fitting near tied contact rays is stable.
#[must_use]
pub fn fan_normals(pos: &[Vec3], faces: &Faces) -> Vec<Vec3> {
    let mut result = vec![Vec3::ZERO; pos.len()];
    for f in faces {
        let p = pos[f[0]];
        let mut normal = Vec3::ZERO;
        for k in 1..f.len() - 1 {
            normal += (pos[f[k]] - p).cross(pos[f[k + 1]] - p);
        }
        for &i in f {
            result[i] += normal;
        }
    }
    for n in &mut result {
        let length = n.length();
        if length > 0. {
            *n /= length;
        }
    }
    result
}
