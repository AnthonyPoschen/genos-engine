//! The mesh as the checks read it: ids kept, nothing drawn.
//!
//! The source is a mesh-workbench `project.json` (`docs/systems/mesh-workbench.md`).
//! The checks name vertices, faces and bones by the ids that file uses, so an
//! agent can turn a finding straight into an edit.

use std::collections::BTreeMap;
use std::path::Path;

use genos_json::Value;

/// One bone at rest.
#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    pub parent: Option<String>,
    pub position: [f64; 3],
    pub tail: Option<[f64; 3]>,
    /// Blend between linear blend skinning (0.0) and dual quaternion skinning (1.0).
    pub dqs_blend: f64,
}

impl Default for Bone {
    fn default() -> Self {
        Self {
            name: String::new(),
            parent: None,
            position: [0.0; 3],
            tail: None,
            dqs_blend: 1.0,
        }
    }
}

/// One bone's local rotation about an axis, which drives a corrective shape.
#[derive(Clone, Debug, PartialEq)]
pub struct BoneDriver {
    pub bone: String,
    pub axis: [f64; 3],
    pub trigger_deg: f64,
    pub falloff_deg: f64,
}

/// What sets a corrective shape's weight.
#[derive(Clone, Debug, PartialEq)]
pub enum Driver {
    /// A bone angle. The offsets go on after skinning, turned by the bone's parent.
    Bone(BoneDriver),
    /// The equipped slot options that name the shape, each with a weight.
    /// The offsets go on the rest positions before skinning.
    Slots,
}

/// A corrective blendshape: per-vertex offsets and what drives them.
#[derive(Clone, Debug, PartialEq)]
pub struct CorrectiveShape {
    pub name: String,
    pub driver: Driver,
    pub deltas: BTreeMap<u64, [f64; 3]>,
}

impl CorrectiveShape {
    /// The bone driver, or `None` for a slot shape.
    #[must_use]
    pub fn bone(&self) -> Option<&BoneDriver> {
        match &self.driver {
            Driver::Bone(b) => Some(b),
            Driver::Slots => None,
        }
    }

    /// Driven by equipped slot options.
    #[must_use]
    pub fn is_slot_shape(&self) -> bool {
        matches!(self.driver, Driver::Slots)
    }
}

/// How much one bone pulls one vertex.
#[derive(Clone, Debug, PartialEq)]
pub struct Influence {
    pub bone: String,
    pub weight: f64,
}

/// A named set of vertices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    pub name: String,
    pub vertices: Vec<u64>,
}

/// Decoupled collision proxy metadata declared in `project.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CollisionMeta {
    pub shapes: usize,
    pub triangles: usize,
}

/// A mesh with its UVs and rig.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub vertices: BTreeMap<u64, [f64; 3]>,
    pub faces: BTreeMap<u64, Vec<u64>>,
    /// Face id, then vertex id, to the UV of that corner.
    pub uvs: BTreeMap<u64, BTreeMap<u64, [f64; 2]>>,
    pub objects: BTreeMap<u64, Object>,
    pub bones: Vec<Bone>,
    pub weights: BTreeMap<u64, Vec<Influence>>,
    pub correctives: Vec<CorrectiveShape>,
    pub collision: Option<CollisionMeta>,
}

impl Model {
    /// Whether any corrective shape is driven by a bone angle: those need the
    /// CPU pose, as the GPU skin has no corrective pass.
    #[must_use]
    pub fn has_bone_correctives(&self) -> bool {
        self.correctives.iter().any(|c| c.bone().is_some())
    }

    /// The rest positions with slot shapes on: each named slot shape's
    /// offsets times its weight (clamped to 0..=1), added in shape order.
    /// A name that is not a slot shape adds nothing.
    #[must_use]
    pub fn slot_shaped(&self, weights: &BTreeMap<String, f64>) -> BTreeMap<u64, [f64; 3]> {
        let mut out = self.vertices.clone();
        for shape in self.correctives.iter().filter(|c| c.is_slot_shape()) {
            let Some(weight) = weights.get(&shape.name).map(|w| w.clamp(0.0, 1.0)).filter(|w| *w > 0.0) else {
                continue;
            };
            for (id, delta) in &shape.deltas {
                if let Some(p) = out.get_mut(id) {
                    for (c, d) in p.iter_mut().zip(delta) {
                        *c += weight * d;
                    }
                }
            }
        }
        out
    }
}

/// Read `project.json` text.
///
/// # Errors
/// The text is not JSON or has no `mesh`, or an id or a point is malformed.
pub fn parse(text: &str) -> Result<Model, String> {
    let root = genos_json::parse(text)?;
    let mesh = root.get("mesh").ok_or("no mesh in the project")?;
    let mut model = Model {
        vertices: id_map(mesh.get("vertices"), point)?,
        faces: id_map(mesh.get("faces"), ids)?,
        ..Model::default()
    };
    for (face, corners) in object_pairs(mesh.get("uvs")) {
        let face = key(face)?;
        let mut map = BTreeMap::new();
        for (vertex, uv) in object_pairs(Some(corners)) {
            let pair = uv.as_array().ok_or("a UV is two numbers")?;
            let read = |at: usize| {
                pair.get(at)
                    .and_then(Value::as_f64)
                    .ok_or("a UV is two numbers")
            };
            map.insert(key(vertex)?, [read(0)?, read(1)?]);
        }
        model.uvs.insert(face, map);
    }
    for (id, object) in object_pairs(mesh.get("objects")) {
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let vertices = object
            .get("vertices")
            .map(ids)
            .transpose()?
            .unwrap_or_default();
        model.objects.insert(key(id)?, Object { name, vertices });
    }
    if let Some(rig) = mesh.get("rig") {
        for bone in rig.get("bones").and_then(Value::as_array).unwrap_or(&[]) {
            let dqs_blend = match bone.get("dqs_blend") {
                None | Some(Value::Null) => 1.0,
                Some(v) => v
                    .as_f64()
                    .ok_or("dqs_blend is a number")?
                    .clamp(0.0, 1.0),
            };
            model.bones.push(Bone {
                name: bone
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or("a bone has a name")?
                    .to_owned(),
                parent: bone
                    .get("parent")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                position: point(bone.get("position").ok_or("a bone has a position")?)?,
                tail: bone.get("tail").map(point).transpose()?,
                dqs_blend,
            });
        }
        for (vertex, list) in object_pairs(rig.get("weights")) {
            let mut influences = Vec::new();
            for item in list.as_array().ok_or("weights are a list")? {
                influences.push(Influence {
                    bone: item
                        .get("bone")
                        .and_then(Value::as_str)
                        .ok_or("an influence has a bone")?
                        .to_owned(),
                    weight: item
                        .get("weight")
                        .and_then(Value::as_f64)
                        .ok_or("an influence has a weight")?,
                });
            }
            model.weights.insert(key(vertex)?, influences);
        }
        parse_correctives(rig.get("correctives"), &mut model.correctives)?;
    }
    if model.correctives.is_empty() {
        parse_correctives(mesh.get("correctives"), &mut model.correctives)?;
    }
    model.collision = parse_collision(mesh.get("collision").or_else(|| root.get("collision")));
    Ok(model)
}

fn parse_collision(value: Option<&Value>) -> Option<CollisionMeta> {
    let v = value?;
    if let Some(arr) = v.as_array() {
        return Some(CollisionMeta {
            shapes: arr.len(),
            triangles: 0,
        });
    }
    let shapes = v
        .get("shapes")
        .and_then(|s| {
            s.as_array()
                .map(<[Value]>::len)
                .or_else(|| s.as_u64().and_then(|n| usize::try_from(n).ok()))
        })
        .unwrap_or(0);
    let triangles = v
        .get("triangles")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0);
    let shapes = if shapes == 0 && triangles > 0 { 1 } else { shapes };
    Some(CollisionMeta { shapes, triangles })
}

fn parse_axis(value: &Value) -> Result<[f64; 3], String> {
    if let Some(idx) = value.as_u64() {
        return match idx {
            0 => Ok([1.0, 0.0, 0.0]),
            1 => Ok([0.0, 1.0, 0.0]),
            2 => Ok([0.0, 0.0, 1.0]),
            _ => Err("axis index is 0, 1 or 2".into()),
        };
    }
    if let Some(name) = value.as_str() {
        return match name {
            "x" | "+x" | "X" | "+X" => Ok([1.0, 0.0, 0.0]),
            "-x" | "-X" => Ok([-1.0, 0.0, 0.0]),
            "y" | "+y" | "Y" | "+Y" => Ok([0.0, 1.0, 0.0]),
            "-y" | "-Y" => Ok([0.0, -1.0, 0.0]),
            "z" | "+z" | "Z" | "+Z" => Ok([0.0, 0.0, 1.0]),
            "-z" | "-Z" => Ok([0.0, 0.0, -1.0]),
            _ => Err(format!("unknown axis {name:?}")),
        };
    }
    point(value)
}

fn parse_correctives(
    value: Option<&Value>,
    out: &mut Vec<CorrectiveShape>,
) -> Result<(), String> {
    let Some(list) = value.and_then(Value::as_array) else {
        return Ok(());
    };
    for item in list {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .ok_or("a corrective shape has a name")?
            .to_owned();
        let driver = match item.get("driver").and_then(Value::as_str) {
            Some("slots") => Driver::Slots,
            None | Some("bone") => {
                let bone = item
                    .get("bone")
                    .and_then(Value::as_str)
                    .ok_or("a corrective shape has a bone")?
                    .to_owned();
                let axis_val = item
                    .get("axis")
                    .or_else(|| item.get("axis_index"))
                    .ok_or("a corrective shape has an axis")?;
                let axis = parse_axis(axis_val)?;
                let trigger_deg = item
                    .get("trigger_deg")
                    .and_then(Value::as_f64)
                    .ok_or("a corrective shape has trigger_deg")?;
                let falloff_deg = item
                    .get("falloff_deg")
                    .and_then(Value::as_f64)
                    .unwrap_or_else(|| trigger_deg.abs() * 0.5);
                Driver::Bone(BoneDriver { bone, axis, trigger_deg, falloff_deg })
            }
            Some(other) => return Err(format!("a corrective shape's driver is bone or slots, not {other}")),
        };
        let mut deltas = BTreeMap::new();
        if let Some(raw_deltas) = item.get("deltas") {
            if let Some(arr) = raw_deltas.as_array() {
                for row in arr {
                    let cols = row
                        .as_array()
                        .filter(|c| c.len() == 4)
                        .ok_or("a delta entry is [vertex, dx, dy, dz]")?;
                    let id = cols[0].as_u64().ok_or("expected a vertex id")?;
                    let d = [
                        cols[1].as_f64().ok_or("expected a number")?,
                        cols[2].as_f64().ok_or("expected a number")?,
                        cols[3].as_f64().ok_or("expected a number")?,
                    ];
                    deltas.insert(id, d);
                }
            } else {
                for (vid, delta) in object_pairs(Some(raw_deltas)) {
                    deltas.insert(key(vid)?, point(delta)?);
                }
            }
        }
        out.push(CorrectiveShape { name, driver, deltas });
    }
    Ok(())
}

/// Read a workspace directory (its `project.json`) or a `project.json` file.
///
/// # Errors
/// The file cannot be read or parsed.
pub fn load(path: &Path) -> Result<Model, String> {
    let file = if path.is_dir() {
        path.join("project.json")
    } else {
        path.to_path_buf()
    };
    let text =
        std::fs::read_to_string(&file).map_err(|err| format!("{}: {err}", file.display()))?;
    parse(&text).map_err(|err| format!("{}: {err}", file.display()))
}

fn object_pairs(value: Option<&Value>) -> impl Iterator<Item = (&String, &Value)> {
    match value {
        Some(Value::Object(pairs)) => pairs
            .iter()
            .map(|(k, v)| (k, v))
            .collect::<Vec<_>>()
            .into_iter(),
        _ => Vec::new().into_iter(),
    }
}

fn key(text: &str) -> Result<u64, String> {
    text.parse().map_err(|_| format!("id {text}"))
}

fn id_map<T>(
    value: Option<&Value>,
    read: fn(&Value) -> Result<T, String>,
) -> Result<BTreeMap<u64, T>, String> {
    let mut map = BTreeMap::new();
    for (id, item) in object_pairs(value) {
        map.insert(key(id)?, read(item)?);
    }
    Ok(map)
}

fn ids(value: &Value) -> Result<Vec<u64>, String> {
    let items = value.as_array().ok_or("expected a list of ids")?;
    items
        .iter()
        .map(|item| item.as_u64().ok_or_else(|| "expected an id".to_owned()))
        .collect()
}

fn point(value: &Value) -> Result<[f64; 3], String> {
    let items = value.as_array().ok_or("expected three numbers")?;
    let mut out = [0.0; 3];
    if items.len() != 3 {
        return Err("expected three numbers".into());
    }
    for (slot, item) in out.iter_mut().zip(items) {
        *slot = item.as_f64().ok_or("expected a number")?;
    }
    Ok(out)
}

pub(crate) fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// Twice the polygon's area, as a vector (Newell's method).
pub(crate) fn newell(points: &[[f64; 3]]) -> [f64; 3] {
    let mut n = [0.0; 3];
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    n
}

pub(crate) fn count(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

impl Model {
    /// The corner positions of a face, or `None` when a corner has no vertex.
    pub(crate) fn corners(&self, face: &[u64]) -> Option<Vec<[f64; 3]>> {
        face.iter()
            .map(|id| self.vertices.get(id).copied())
            .collect()
    }
}
