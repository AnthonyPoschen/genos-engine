//! Shared ownership, configuration and UV indexing for the soldier texture pass.
use super::{
    edges, fs, id, json, list, option, BTreeMap, BTreeSet, Body, Faces, HashMap, HashSet, Path,
    Result, Value,
};
use super::{num, Vec3};
use crate::tops::strings;
pub use glam::DVec2 as Vec2;
pub type Edge = (usize, usize);
pub type UV = HashMap<Edge, Vec2>;
pub const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../soldier_tex");
/// # Errors
/// Invalid configuration or inheritance cycle.
pub fn config(a: &mut Vec<String>) -> Result<Config> {
    let mut path = option(a, "--config", Path::new(DIR).join("config.json"))?;
    let mut seen = BTreeSet::new();
    let mut data = json!({});
    let mut order = BTreeMap::new();
    loop {
        if !seen.insert(fs::canonicalize(&path)?) {
            return Err("configuration inheritance cycle".into());
        }
        let src = fs::read_to_string(&path)?;
        let value: Value = serde_json::from_str(&src)?;
        let ordered = genos_json::parse(&src)?;
        for (key, row) in value.as_object().ok_or("expected configuration object")? {
            if data.get(key).is_none() {
                data[key] = row.clone();
                if let Some(genos_json::Value::Object(fields)) = ordered.get(key) {
                    order.insert(key.clone(), fields.iter().map(|(k, _)| k.clone()).collect());
                }
            }
        }
        if let Some(base) = value["extends"].as_str() {
            path.set_file_name(base);
        } else {
            break;
        }
    }
    Ok(Config { data, order })
}
pub struct Config {
    pub data: Value,
    pub order: BTreeMap<String, Vec<String>>,
}
impl std::ops::Deref for Config {
    type Target = Value;
    fn deref(&self) -> &Value {
        &self.data
    }
}
/// # Errors
/// Invalid corner or UV.
pub fn uvs(doc: &Value) -> Result<UV> {
    let mut uv = UV::new();
    for row in list(&doc["mesh"]["uvs"])? {
        uv.insert(
            (id(&row[0])?, id(&row[1])?),
            Vec2::new(
                row[2].as_f64().ok_or("missing u")?,
                row[3].as_f64().ok_or("missing v")?,
            ),
        );
    }
    Ok(uv)
}
pub struct Ownership {
    pub owners: Vec<Option<String>>,
    pub ancestors: BTreeMap<String, Vec<String>>,
}
impl Ownership {
    /// # Errors
    /// Cyclic parent relation or empty face.
    pub fn new(body: &Body) -> Result<Self> {
        let mut ancestors = BTreeMap::new();
        let mut holds = HashMap::<usize, Vec<&String>>::new();
        let mut sets = BTreeMap::new();
        for name in &body.names {
            let mut chain = vec![name.clone()];
            let mut current = name;
            while let Some(parent) = body.parent.get(current) {
                if chain.contains(parent) {
                    return Err("part cycle".into());
                }
                chain.push(parent.clone());
                current = parent;
            }
            ancestors.insert(name.clone(), chain);
            sets.insert(
                name,
                body.part(name)?.iter().copied().collect::<HashSet<_>>(),
            );
        }
        let mut order: Vec<_> = body.names.iter().collect();
        order.sort_by_key(|n| std::cmp::Reverse(ancestors[*n].len()));
        for name in order {
            for &v in &sets[name] {
                holds.entry(v).or_default().push(name);
            }
        }
        let mut owners = vec![];
        for (_, face) in &body.faces {
            let first = face.first().ok_or("empty face")?;
            owners.push(
                holds
                    .get(first)
                    .and_then(|names| {
                        names
                            .iter()
                            .copied()
                            .find(|&n| face.iter().all(|v| sets[n].contains(v)))
                    })
                    .cloned(),
            );
        }
        Ok(Self { owners, ancestors })
    }
    #[must_use]
    pub fn chain(&self, k: usize) -> &[String] {
        self.owners[k]
            .as_ref()
            .map_or(&[], |name| self.ancestors[name].as_slice())
    }
    #[must_use]
    pub fn root(&self, k: usize) -> &str {
        self.chain(k).last().map_or("", String::as_str)
    }
    #[must_use]
    pub fn atlas<'a>(&self, cfg: &'a Value, k: usize) -> (&'a str, f64) {
        let names = self.chain(k);
        let atlas = names
            .iter()
            .find_map(|n| cfg["atlas_roots"][n].as_str())
            .or_else(|| cfg["orphan_atlas"].as_str())
            .unwrap_or("");
        let mut weight = names
            .iter()
            .find_map(|n| cfg["density_weights"][n].as_f64())
            .unwrap_or(1.);
        if names.iter().any(|n| n.contains("_under_")) {
            weight = weight.min(cfg["hidden_weight"].as_f64().unwrap_or(weight));
        }
        (atlas, weight)
    }
    #[must_use]
    pub fn group(&self, cfg: &Value, k: usize) -> String {
        let rules = &cfg["uv_groups"];
        for name in self.chain(k) {
            if let Some(target) = rules["merge_into"][name].as_str() {
                return target.to_owned();
            }
        }
        for name in self.chain(k) {
            if !name.contains("_under_") && !strings(&rules["hide_regions"]).any(|n| n == name) {
                return name.clone();
            }
        }
        self.chain(k)
            .last()
            .cloned()
            .unwrap_or_else(|| cfg["orphan_group"].as_str().unwrap_or("").to_owned())
    }
}
#[must_use]
pub fn edge(i: usize, j: usize) -> Edge {
    (i.min(j), i.max(j))
}
#[must_use]
pub fn edge_faces(body: &Body) -> BTreeMap<Edge, Vec<usize>> {
    let mut map = BTreeMap::<Edge, Vec<usize>>::new();
    for (k, (_, f)) in body.faces.iter().enumerate() {
        for (i, j) in edges(f) {
            map.entry(edge(i, j)).or_default().push(k);
        }
    }
    map
}
fn root(parent: &mut [usize], mut i: usize) -> usize {
    while i != parent[i] {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}
pub fn islands(body: &Body, joined: impl Fn(Edge, usize, usize) -> bool) -> Faces {
    let mut parents: Vec<_> = (0..body.faces.len()).collect();
    for (e, faces) in edge_faces(body) {
        for &k in &faces[1..] {
            if joined(e, k, faces[0]) {
                let i = root(&mut parents, k);
                parents[i] = root(&mut parents, faces[0]);
            }
        }
    }
    let mut result = Faces::new();
    let mut index = BTreeMap::new();
    for i in 0..parents.len() {
        let j = root(&mut parents, i);
        let k = *index.entry(j).or_insert_with(|| {
            result.push(vec![]);
            result.len() - 1
        });
        result[k].push(i);
    }
    result
}
/// # Errors
/// Missing UVs.
pub fn uv_islands(body: &Body, uv: &UV) -> Result<Faces> {
    for (fid, f) in &body.faces {
        if f.iter().any(|&v| !uv.contains_key(&(*fid, v))) {
            return Err(format!("incomplete UVs on face {fid}").into());
        }
    }
    let groups = islands(body, |(i, j), k, other| {
        [i, j].iter().all(|&v| {
            let p = uv[&(body.faces[k].0, v)];
            let q = uv[&(body.faces[other].0, v)];
            (q - p)
                .abs()
                .cmple(Vec2::splat(1e-9) + p.abs() * 1e-5)
                .all()
        })
    });
    Ok(groups)
}
/// Per texel face index and optionally interpolated position and normal.
pub struct Raster {
    pub owner: Vec<usize>,
    pub pos: Vec<glam::Vec3>,
    pub normals: Vec<glam::Vec3>,
}
impl Raster {
    /// # Errors
    /// Missing corner UVs or invalid dimensions.
    pub fn new(
        body: &Body,
        faces: &[usize],
        uv: &UV,
        size: usize,
        normals: Option<&[Vec3]>,
    ) -> Result<Self> {
        use num_traits::ToPrimitive;
        let pixels = size
            .checked_mul(size)
            .filter(|&n| n > 0)
            .ok_or("invalid size")?;
        let count = if normals.is_some() { pixels } else { 0 };
        let mut out = Self {
            owner: vec![usize::MAX; pixels],
            pos: vec![glam::Vec3::ZERO; count],
            normals: vec![glam::Vec3::ZERO; count],
        };
        for &k in faces {
            let (fid, face) = &body.faces[k];
            let coords = face
                .iter()
                .map(|&v| {
                    uv.get(&(*fid, v))
                        .map(|p| *p * num(size) - 0.5)
                        .ok_or("missing corner UV")
                })
                .collect::<std::result::Result<Vec<_>, _>>()?;
            for j in 1..face.len() - 1 {
                let [first, second, last] = [coords[0], coords[j], coords[j + 1]];
                let denom = (first - last).perp_dot(second - last);
                if denom.abs() < 1e-12 {
                    continue;
                }
                let lo = first.min(second).min(last).floor().max(Vec2::ZERO);
                let hi = first
                    .max(second)
                    .max(last)
                    .ceil()
                    .min(Vec2::splat(num(size - 1)));
                if lo.x > hi.x || lo.y > hi.y {
                    continue;
                }
                for y in lo.y.to_usize().unwrap_or_default()..=hi.y.to_usize().unwrap_or_default() {
                    for x in
                        lo.x.to_usize().unwrap_or_default()..=hi.x.to_usize().unwrap_or_default()
                    {
                        let offset = Vec2::new(num(x), num(y)) - last;
                        let w0 = offset.perp_dot(second - last) / denom;
                        let w1 = (first - last).perp_dot(offset) / denom;
                        let w2 = 1. - w0 - w1;
                        if w0.min(w1).min(w2) < -0.02 {
                            continue;
                        }
                        let index = y * size + x;
                        out.owner[index] = k;
                        if let Some(ns) = normals {
                            let value = |attr: &[Vec3]| {
                                attr[face[0]] * w0 + attr[face[j]] * w1 + attr[face[j + 1]] * w2
                            };
                            out.pos[index] = value(&body.pos).as_vec3();
                            let n = value(ns);
                            out.normals[index] = (n / n.length().max(1e-9)).as_vec3();
                        }
                    }
                }
            }
        }
        Ok(out)
    }
}
