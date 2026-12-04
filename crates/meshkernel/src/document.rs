//! Open native documents: a [`Mesh`] with a revision, an author journal and
//! undo, edited by command objects.
//!
//! A command is `{"command": "extrude_faces", "faces": [6], "distance": 1}`.
//! A list of up to 1024 runs as one edit: the first refusal puts the mesh
//! back as it was, and the revision moves once, by one. A list of reads
//! (`describe`, `read`) changes nothing and records nothing. Undo gives back
//! the mesh as it was before the last edit (a copy, so it is exact), up to
//! [`HISTORY`] edits deep. The record is `docs/systems/mesh-kernel.md`.

use std::collections::BTreeMap;
use std::path::Path;

use genos_json::{array, bool as json_bool, float, int, object, string, Value};
use genos_meshcheck::topology;

use crate::surface::Projection;
use crate::{primitives, Change, Mesh};

/// How many edits can be undone.
pub const HISTORY: usize = 64;
/// The most commands in one list.
pub const BATCH: usize = 1024;

/// One recorded edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub author: String,
    pub commands: Vec<String>,
    pub before: u64,
    pub after: u64,
}

struct Document {
    mesh: Mesh,
    revision: u64,
    journal: Vec<Entry>,
    history: Vec<Mesh>,
}

/// The native documents held open, by name.
#[derive(Default)]
pub struct Documents {
    open: BTreeMap<String, Document>,
}

impl Documents {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Open `mesh` as `name`, at revision 1.
    ///
    /// # Errors
    /// The name is empty or already open.
    pub fn open(&mut self, name: &str, mesh: Mesh) -> Result<u64, String> {
        if name.is_empty() {
            return Err("a document needs a name".into());
        }
        if self.open.contains_key(name) {
            return Err(format!("{name} is already open"));
        }
        self.open.insert(name.to_owned(), Document { mesh, revision: 1, journal: Vec::new(), history: Vec::new() });
        Ok(1)
    }

    /// # Errors
    /// The document is not open.
    pub fn close(&mut self, name: &str) -> Result<(), String> {
        self.open.remove(name).map(|_| ()).ok_or_else(|| not_open(name))
    }

    #[must_use]
    pub fn holds(&self, name: &str) -> bool {
        self.open.contains_key(name)
    }

    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.open.keys().cloned().collect()
    }

    /// # Errors
    /// The document is not open.
    pub fn revision(&self, name: &str) -> Result<u64, String> {
        self.get(name).map(|d| d.revision)
    }

    /// # Errors
    /// The document is not open.
    pub fn journal(&self, name: &str) -> Result<Vec<Entry>, String> {
        self.get(name).map(|d| d.journal.clone())
    }

    /// Run a command or a list as one edit.
    ///
    /// # Errors
    /// The document is not open, `expect` is not its revision, a command is
    /// refused (the mesh is then as it was), or the list is empty or over [`BATCH`].
    pub fn execute(&mut self, name: &str, author: &str, request: &Value, expect: Option<u64>) -> Result<Value, String> {
        let doc = self.open.get_mut(name).ok_or_else(|| not_open(name))?;
        if let Some(want) = expect {
            if want != doc.revision {
                return Err(format!("{name} is at revision {}, not {want}; read it again", doc.revision));
            }
        }
        let (list, many) = match request.as_array() {
            Some(items) => (items, true),
            None => (std::slice::from_ref(request), false),
        };
        if list.is_empty() || list.len() > BATCH {
            return Err(format!("send 1 to {BATCH} commands"));
        }
        let before = doc.mesh.clone();
        let mut replies = Vec::new();
        let mut names = Vec::new();
        for (at, command) in list.iter().enumerate() {
            match run(&mut doc.mesh, command) {
                Ok((label, reply)) => {
                    names.push(label);
                    replies.push(reply);
                }
                Err(err) => {
                    doc.mesh = before;
                    let label = command.get("command").and_then(Value::as_str).unwrap_or("?");
                    return Err(format!("command {} ({label}): {err}; nothing changed", at + 1));
                }
            }
        }
        if doc.mesh != before {
            doc.history.push(before);
            if doc.history.len() > HISTORY {
                doc.history.remove(0);
            }
            doc.journal.push(Entry { author: author.to_owned(), commands: names, before: doc.revision, after: doc.revision + 1 });
            doc.revision += 1;
        }
        Ok(if many { object([("replies", array(replies))]) } else { replies.into_iter().next().unwrap_or(Value::Null) })
    }

    /// Give back the mesh as it was before the last edit.
    ///
    /// # Errors
    /// The document is not open or has no edit to undo.
    pub fn undo(&mut self, name: &str, author: &str) -> Result<Value, String> {
        let doc = self.open.get_mut(name).ok_or_else(|| not_open(name))?;
        let previous = doc.history.pop().ok_or("nothing to undo")?;
        doc.mesh = previous;
        doc.journal.push(Entry { author: author.to_owned(), commands: vec!["undo".into()], before: doc.revision, after: doc.revision + 1 });
        doc.revision += 1;
        Ok(object([("undone", json_bool(true))]))
    }

    fn get(&self, name: &str) -> Result<&Document, String> {
        self.open.get(name).ok_or_else(|| not_open(name))
    }
}

fn not_open(name: &str) -> String {
    format!("{name} is not an open native document")
}

/// A mesh to open: `{}` is empty, `{"primitive": {...}}` is a primitive and
/// `{"import": "dir or project.json"}` reads a mesh-workbench project.
///
/// # Errors
/// An unknown field, a bad primitive, or a project that does not read.
pub fn starting_mesh(spec: &Value) -> Result<Mesh, String> {
    only(spec, &["primitive", "import"])?;
    match (spec.get("primitive"), spec.get("import")) {
        (Some(_), Some(_)) => Err("give a primitive or an import, not both".into()),
        (Some(primitive), None) => primitive_mesh(primitive),
        (None, Some(path)) => {
            let path = path.as_str().ok_or("import is a path")?;
            genos_meshcheck::load(Path::new(path)).map(Mesh::from_model)
        }
        (None, None) => Ok(Mesh::new()),
    }
}

fn primitive_mesh(spec: &Value) -> Result<Mesh, String> {
    let kind = spec.get("kind").and_then(Value::as_str).ok_or("a primitive needs kind: cuboid, cylinder, uv_sphere or grid")?;
    match kind {
        "cuboid" => {
            only(spec, &["kind", "size"])?;
            primitives::cuboid(vec3(spec, "size", [1.0; 3])?)
        }
        "cylinder" => {
            only(spec, &["kind", "radius", "height", "segments"])?;
            primitives::cylinder(number(spec, "radius", 0.5)?, number(spec, "height", 1.0)?, count(spec, "segments", 16)?)
        }
        "uv_sphere" => {
            only(spec, &["kind", "radius", "segments", "rings"])?;
            primitives::uv_sphere(number(spec, "radius", 0.5)?, count(spec, "segments", 16)?, count(spec, "rings", 8)?)
        }
        "grid" => {
            only(spec, &["kind", "width", "depth", "cells_x", "cells_z"])?;
            primitives::grid(number(spec, "width", 1.0)?, number(spec, "depth", 1.0)?, count(spec, "cells_x", 1)?, count(spec, "cells_z", 1)?)
        }
        other => Err(format!("{other} is not a primitive; use cuboid, cylinder, uv_sphere or grid")),
    }
}

/// Run one command on the mesh. Returns its name and reply.
fn run(mesh: &mut Mesh, command: &Value) -> Result<(String, Value), String> {
    let name = command.get("command").and_then(Value::as_str).ok_or("a command needs command, its name")?;
    if let Some(reply) = run_surface(mesh, name, command)? {
        return Ok((name.to_owned(), reply));
    }
    let reply = match name {
        "describe" => {
            only(command, &["command"])?;
            describe(mesh)
        }
        "read" => {
            only(command, &["command"])?;
            read(mesh)
        }
        "add_primitive" => {
            only(command, &["command", "primitive", "position"])?;
            let primitive = command.get("primitive").ok_or("add_primitive needs primitive")?;
            let added = primitive_mesh(primitive)?;
            let change = mesh.append(&added);
            let at = vec3(command, "position", [0.0; 3])?;
            mesh.translate_vertices(&change.added_vertices, at)?;
            changed(&change)
        }
        "delete_faces" => {
            only(command, &["command", "faces"])?;
            changed(&mesh.delete_faces(&ids(command, "faces")?)?)
        }
        "flip_faces" => {
            only(command, &["command", "faces"])?;
            mesh.flip_faces(&ids(command, "faces")?)?;
            object([])
        }
        "translate_vertices" => {
            only(command, &["command", "vertices", "delta"])?;
            mesh.translate_vertices(&ids(command, "vertices")?, vec3(command, "delta", [0.0; 3])?)?;
            object([])
        }
        "weld" => {
            only(command, &["command", "distance"])?;
            changed(&mesh.weld(number(command, "distance", 1e-6)?)?)
        }
        "mirror" => {
            only(command, &["command", "axis", "weld_distance"])?;
            let axis = match command.get("axis").and_then(Value::as_str) {
                Some("x") => 0,
                Some("y") => 1,
                Some("z") => 2,
                _ => return Err("axis is x, y or z".into()),
            };
            changed(&mesh.mirror(axis, number(command, "weld_distance", 1e-6)?)?)
        }
        "extrude_faces" => {
            only(command, &["command", "faces", "distance"])?;
            changed(&mesh.extrude_faces(&ids(command, "faces")?, number(command, "distance", 0.0)?)?)
        }
        "inset_faces" => {
            only(command, &["command", "faces", "amount"])?;
            changed(&mesh.inset_faces(&ids(command, "faces")?, number(command, "amount", 0.5)?)?)
        }
        "loop_cut" => {
            only(command, &["command", "edge", "position"])?;
            let edge = ids(command, "edge")?;
            let [a, b] = edge[..] else { return Err("edge is two vertex ids".into()) };
            changed(&mesh.loop_cut([a, b], number(command, "position", 0.5)?)?)
        }
        "bevel_edges" => {
            only(command, &["command", "edges", "width"])?;
            changed(&mesh.bevel_edges(&edge_pairs(command, "edges")?, number(command, "width", 0.0)?)?)
        }
        other => return Err(format!("{other} is not a native command")),
    };
    Ok((name.to_owned(), reply))
}

/// The commands on UVs, skin and the checks. `None` when `name` is not one of them.
fn run_surface(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Option<Value>, String> {
    Ok(Some(match name {
        "check" => {
            only(command, &["command", "triangle_budget", "texture_size"])?;
            let mut options = genos_meshcheck::Options::default();
            if command.get("triangle_budget").is_some() {
                options.triangle_budget = Some(usize::try_from(count(command, "triangle_budget", 0)?).unwrap_or(usize::MAX));
            }
            if command.get("texture_size").is_some() {
                options.texture_size = Some(number(command, "texture_size", 0.0)?);
            }
            genos_meshcheck::run(&mesh.model, &options).to_json()
        }
        "project_uvs" => {
            only(command, &["command", "faces", "projection", "axis", "size"])?;
            let faces = if command.get("faces").is_some() { ids(command, "faces")? } else { Vec::new() };
            let projection = match command.get("projection").and_then(Value::as_str) {
                Some("box") => Projection::Box,
                Some("planar") => Projection::Planar(match command.get("axis").and_then(Value::as_str) {
                    Some("x") => 0,
                    Some("y") => 1,
                    Some("z") => 2,
                    _ => return Err("a planar projection needs axis: x, y or z".into()),
                }),
                _ => return Err("projection is box or planar".into()),
            };
            mesh.project_uvs(&faces, projection, number(command, "size", 1.0)?)?;
            object([("faces", size(if faces.is_empty() { mesh.model.faces.len() } else { faces.len() }))])
        }
        "add_bone" => {
            only(command, &["command", "name", "parent", "position", "tail"])?;
            let name = command.get("name").and_then(Value::as_str).ok_or("add_bone needs name")?;
            let tail = if command.get("tail").is_some() { Some(vec3(command, "tail", [0.0; 3])?) } else { None };
            mesh.add_bone(name, command.get("parent").and_then(Value::as_str), vec3(command, "position", [0.0; 3])?, tail)?;
            object([("bones", size(mesh.model.bones.len()))])
        }
        "set_weights" => {
            only(command, &["command", "vertices", "weights"])?;
            let pairs = command.get("weights").and_then(Value::as_array).ok_or("weights is a list of {bone, weight}")?;
            let list: Vec<(String, f64)> = pairs
                .iter()
                .map(|p| Some((p.get("bone")?.as_str()?.to_owned(), p.get("weight")?.as_f64()?)))
                .collect::<Option<_>>()
                .ok_or("each weight is {bone, weight}")?;
            mesh.set_weights(&ids(command, "vertices")?, &list)?;
            object([])
        }
        "auto_weights" => {
            only(command, &["command", "vertices", "count"])?;
            let vertices = if command.get("vertices").is_some() { ids(command, "vertices")? } else { Vec::new() };
            let done = mesh.auto_weights(&vertices, usize::try_from(count(command, "count", 2)?).unwrap_or(0))?;
            object([("weighted", size(done))])
        }
        _ => return Ok(None),
    }))
}

fn describe(mesh: &Mesh) -> Value {
    let found = topology::check(&mesh.model);
    let failures: Vec<Value> = found.failures().into_iter().map(string).collect();
    object([
        ("vertices", size(found.vertices)),
        ("faces", size(found.faces)),
        ("triangles", size(found.triangles)),
        ("boundary_loops", size(found.boundary_loops)),
        ("failures", array(failures)),
    ])
}

fn read(mesh: &Mesh) -> Value {
    let point = |p: &[f64; 3]| array(p.iter().map(|c| float(*c)).collect());
    let vertices = mesh.model.vertices.iter().map(|(k, p)| (k.to_string(), point(p))).collect();
    let faces = mesh.model.faces.iter().map(|(k, c)| (k.to_string(), array(c.iter().map(|v| id(*v)).collect()))).collect();
    Value::Object(vec![("vertices".into(), Value::Object(vertices)), ("faces".into(), Value::Object(faces))])
}

fn changed(change: &Change) -> Value {
    let list = |ids: &[u64]| array(ids.iter().map(|v| id(*v)).collect());
    object([
        ("added_vertices", list(&change.added_vertices)),
        ("removed_vertices", list(&change.removed_vertices)),
        ("added_faces", list(&change.added_faces)),
        ("removed_faces", list(&change.removed_faces)),
    ])
}

fn size(value: usize) -> Value {
    id(u64::try_from(value).unwrap_or(u64::MAX))
}

fn id(value: u64) -> Value {
    int(i64::try_from(value).unwrap_or(i64::MAX))
}

fn only(value: &Value, known: &[&str]) -> Result<(), String> {
    if let Value::Object(pairs) = value {
        if let Some((key, _)) = pairs.iter().find(|(key, _)| !known.contains(&key.as_str())) {
            return Err(format!("no field {key}; it takes {}", known.join(", ")));
        }
    }
    Ok(())
}

fn number(value: &Value, key: &str, default: f64) -> Result<f64, String> {
    match value.get(key) {
        None => Ok(default),
        Some(v) => v.as_f64().ok_or_else(|| format!("{key} is a number")),
    }
}

fn count(value: &Value, key: &str, default: u32) -> Result<u32, String> {
    match value.get(key) {
        None => Ok(default),
        Some(v) => v.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(|| format!("{key} is a whole number")),
    }
}

fn ids(value: &Value, key: &str) -> Result<Vec<u64>, String> {
    let items = value.get(key).and_then(Value::as_array).ok_or_else(|| format!("{key} is a list of ids"))?;
    items.iter().map(|v| v.as_u64().ok_or_else(|| format!("{key} is a list of ids"))).collect()
}

fn edge_pairs(value: &Value, key: &str) -> Result<Vec<[u64; 2]>, String> {
    let list = value.get(key).and_then(Value::as_array).ok_or_else(|| format!("{key} is a list of [vertex, vertex] pairs"))?;
    list.iter()
        .map(|pair| match pair.as_array().map(|p| p.iter().map(Value::as_i64).collect::<Vec<_>>()).as_deref() {
            Some([Some(a), Some(b)]) => Ok([u64::try_from(*a).map_err(|_| "vertex ids are not negative")?, u64::try_from(*b).map_err(|_| "vertex ids are not negative")?]),
            _ => Err(format!("{key} is a list of [vertex, vertex] pairs")),
        })
        .collect()
}

fn vec3(value: &Value, key: &str, default: [f64; 3]) -> Result<[f64; 3], String> {
    let Some(items) = value.get(key) else { return Ok(default) };
    let list = items.as_array().ok_or_else(|| format!("{key} is three numbers"))?;
    match list.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>().as_deref() {
        Some(&[x, y, z]) => Ok([x, y, z]),
        _ => Err(format!("{key} is three numbers")),
    }
}
