pub use genos_character::{Mat3, Quat, Vec3};
use num_traits::ToPrimitive;
pub use serde_json::{json, Value};
pub use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};
pub type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
pub type Faces = Vec<Vec<usize>>;
pub type Set = BTreeSet<usize>;
pub type Commands = Vec<Value>;
#[must_use]
pub fn args(help: &str) -> Option<Vec<String>> {
    let values: Vec<_> = std::env::args().skip(1).collect();
    if values.iter().any(|s| s == "-h" || s == "--help") {
        println!("{help}");
        None
    } else {
        Some(values)
    }
}
pub fn flag(values: &mut Vec<String>, key: &str) -> bool {
    if let Some(i) = values.iter().position(|k| k == key) {
        values.remove(i);
        true
    } else {
        false
    }
}
/// # Errors
/// A flag lacks its argument or the argument has the wrong type.
pub fn option<T: std::str::FromStr>(values: &mut Vec<String>, key: &str, default: T) -> Result<T> {
    let Some(i) = values.iter().position(|k| k == key) else {
        return Ok(default);
    };
    values.remove(i);
    if i == values.len() {
        return Err(format!("missing {key} value").into());
    }
    values
        .remove(i)
        .parse()
        .map_err(|_| format!("invalid {key} value").into())
}
/// # Errors
/// The file cannot be read or decoded.
pub fn read(path: impl AsRef<Path>) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
/// # Errors
/// The destination cannot be created or written.
pub fn save(path: impl AsRef<Path>, data: &Value) -> Result {
    fs::write(path, serde_json::to_vec(data)?)?;
    Ok(())
}
/// # Errors
/// The expected array is missing.
pub fn list(value: &Value) -> Result<&[Value]> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "expected array".into())
}
/// # Errors
/// A mesh index is missing or out of range.
pub fn id(value: &Value) -> Result<usize> {
    Ok(usize::try_from(value.as_u64().ok_or("expected index")?)?)
}
/// # Errors
/// The vertex list contains a non-integer.
pub fn ids(value: &Value) -> Result<Vec<usize>> {
    list(value)?.iter().map(id).collect()
}
#[must_use]
pub fn num(n: usize) -> f64 {
    n.to_f64().unwrap_or(0.)
}
#[must_use]
pub fn round(v: Vec3) -> Vec3 {
    v.map(|x| (x * 1e7).round_ties_even() / 1e7)
}
pub fn movement(out: &mut Commands, vertex: usize, delta: Vec3) {
    out.push(json!({"command":"select","mode":"vertex","by":"ids","vertices":[vertex]}));
    out.push(json!({"command":"select_move","delta":delta}));
}
pub fn centre(points: impl IntoIterator<Item = Vec3>) -> Vec3 {
    let mut sum = Vec3::ZERO;
    let mut n = 0;
    for p in points {
        sum += p;
        n += 1;
    }
    sum / num(n.max(1))
}
pub struct Body {
    pub pos: Vec<Vec3>,
    pub vertices: Vec<usize>,
    pub faces: Vec<(usize, Vec<usize>)>,
    pub parts: BTreeMap<String, Vec<usize>>,
    pub parent: BTreeMap<String, String>,
    pub names: Vec<String>,
}
impl Body {
    /// # Errors
    /// The document contains invalid vertices, faces or parts.
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let doc = read(path)?;
        Self::parse(&doc)
    }
    /// # Errors
    /// The document contains invalid vertices, faces or parts.
    pub fn parse(doc: &Value) -> Result<Self> {
        let mesh = &doc["mesh"];
        let mut pos = vec![];
        let mut vertices = vec![];
        for v in list(&mesh["vertices"])? {
            let i = id(&v[0])?;
            if i >= pos.len() {
                pos.try_reserve(i - pos.len() + 1)?;
                pos.resize(i + 1, Vec3::ZERO);
            }
            pos[i] = serde_json::from_value(json!([v[1], v[2], v[3]]))?;
            vertices.push(i);
        }
        let mut faces = vec![];
        for f in list(&mesh["faces"])? {
            faces.push((id(&f[0])?, ids(&f[1])?));
        }
        let (mut parts, mut parent, mut names) = (BTreeMap::new(), BTreeMap::new(), vec![]);
        for p in list(&mesh["parts"])? {
            let name = p["name"].as_str().ok_or("missing part name")?.to_owned();
            if let Some(n) = p["parent"].as_str() {
                parent.insert(name.clone(), n.to_owned());
            }
            names.push(name.clone());
            parts.insert(name, ids(&p["vertices"])?);
        }
        Ok(Self {
            pos,
            vertices,
            faces,
            parts,
            parent,
            names,
        })
    }
    /// # Errors
    /// A requested part is missing.
    pub fn part(&self, name: &str) -> Result<&[usize]> {
        self.parts
            .get(name)
            .map(Vec::as_slice)
            .ok_or_else(|| format!("unknown part {name}").into())
    }
    /// # Errors
    /// A requested part is missing.
    pub fn tree(&self, name: &str) -> Result<Set> {
        let mut result: Set = self.part(name)?.iter().copied().collect();
        for (k, p) in &self.parent {
            if p == name {
                result.extend(self.tree(k)?);
            }
        }
        Ok(result)
    }
    #[must_use]
    pub fn mean(&self, vs: &[usize]) -> Vec3 {
        centre(vs.iter().map(|&i| self.pos[i]))
    }
    #[must_use]
    pub fn normals(&self, only: Option<&Set>) -> Vec<Vec3> {
        let mut ns = vec![Vec3::ZERO; self.pos.len()];
        for (_, face) in &self.faces {
            if only.is_some_and(|s| !face.iter().all(|v| s.contains(v))) {
                continue;
            }
            let normal = edges(face)
                .map(|(i, j)| self.pos[i].cross(self.pos[j]))
                .sum::<Vec3>();
            for &i in face {
                ns[i] += normal;
            }
        }
        for n in &mut ns {
            *n = n.normalize_or_zero();
        }
        ns
    }
}
pub fn edges(face: &[usize]) -> impl Iterator<Item = (usize, usize)> + '_ {
    face.iter()
        .copied()
        .zip(face.iter().copied().cycle().skip(1))
}
pub mod doc;
pub mod kit;
pub use genos_character::layer_gaps::{facing_hits, ray_hits, tris, vertex_normals};
pub mod geometry;
pub use geometry::*;
/// # Errors
/// Invalid slot definitions.
pub fn slots(doc: &Value, active: bool) -> Result<Vec<(String, String)>> {
    let mut slots: Vec<_> = list(&doc["mesh"]["slots"])?.iter().collect();
    slots.sort_by_key(|s| (s["order"].as_i64(), s["name"].as_str()));
    let mut rows = vec![];
    for slot in slots {
        let name = slot["name"].as_str().ok_or("unnamed slot")?;
        let options = list(&slot["options"])?;
        let fallback = if slot["optional"] == true {
            None
        } else {
            options.first().and_then(|o| o["name"].as_str())
        };
        let default = slot["default"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or(fallback);
        let mut parts = vec![];
        for o in options {
            if active && o["name"].as_str() != default {
                continue;
            }
            if o["parts"].is_null() {
                continue;
            }
            for p in list(&o["parts"])? {
                parts.push((
                    name.to_owned(),
                    p.as_str().ok_or("invalid part")?.to_owned(),
                ));
            }
        }
        if active {
            parts.sort();
        }
        rows.extend(parts);
    }
    Ok(rows)
}
pub mod sheet;
pub const MESH_DO: &str = "../../target/release/examples/mesh_do";
/// # Errors
/// The mesh command could not be run or failed.
pub fn mesh(binary: &str, doc: &str, commands: &Value, write: bool) -> Result<String> {
    let mut cmd = std::process::Command::new(binary);
    cmd.arg(doc).arg(serde_json::to_string(commands)?);
    if !write {
        cmd.arg("--no-save");
    }
    cmd.arg("--full");
    let output = cmd.output()?;
    let text = String::from_utf8(output.stdout)?;
    if !output.status.success() {
        return Err(format!(
            "mesh_do failed: {} {text}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(text)
}
/// # Errors
/// Failed to decode the mesh command replies.
pub fn replies(text: &str) -> Result<Value> {
    let value = serde_json::Deserializer::from_str(text)
        .into_iter::<Value>()
        .next()
        .ok_or("no mesh replies")??;
    Ok(value["replies"].clone())
}
pub mod filters;
pub mod tex;
pub mod tops;
