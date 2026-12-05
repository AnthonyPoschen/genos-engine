//! Open native documents: a [`Mesh`] held in a [`genos_docstore::Store`], so it
//! has a revision, an author journal and undo, edited by command objects.
//!
//! A command is `{"command": "extrude_faces", "faces": [6], "distance": 1}`.
//! The store runs a list of them as one edit and undoes exactly; this module
//! says what each command does to a mesh. The record is `docs/systems/mesh-kernel.md`.

use std::path::Path;

use genos_docstore::{Editable, Store};
use genos_json::{array, bool as json_bool, float, int, object, string, Value};
use genos_meshcheck::topology;

use crate::surface::Projection;
use crate::{primitives, Change, Limits, Mesh};

pub use genos_docstore::{Entry, BATCH, HISTORY};

/// The native documents held open, by name.
pub type Documents = Store<Mesh>;

impl Editable for Mesh {
    const KIND: &'static str = "native document";

    fn run(&mut self, command: &Value) -> Result<(String, Value), String> {
        run(self, command)
    }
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
    let kind = spec
        .get("kind")
        .and_then(Value::as_str)
        .ok_or("a primitive needs kind: cuboid, cylinder, uv_sphere or grid")?;
    match kind {
        "cuboid" => {
            only(spec, &["kind", "size"])?;
            primitives::cuboid(vec3(spec, "size", [1.0; 3])?)
        }
        "cylinder" => {
            only(spec, &["kind", "radius", "height", "segments"])?;
            primitives::cylinder(
                number(spec, "radius", 0.5)?,
                number(spec, "height", 1.0)?,
                count(spec, "segments", 16)?,
            )
        }
        "uv_sphere" => {
            only(spec, &["kind", "radius", "segments", "rings"])?;
            primitives::uv_sphere(
                number(spec, "radius", 0.5)?,
                count(spec, "segments", 16)?,
                count(spec, "rings", 8)?,
            )
        }
        "grid" => {
            only(spec, &["kind", "width", "depth", "cells_x", "cells_z"])?;
            primitives::grid(
                number(spec, "width", 1.0)?,
                number(spec, "depth", 1.0)?,
                count(spec, "cells_x", 1)?,
                count(spec, "cells_z", 1)?,
            )
        }
        other => Err(format!(
            "{other} is not a primitive; use cuboid, cylinder, uv_sphere or grid"
        )),
    }
}

/// Run one command on the mesh. Returns its name and reply.
#[expect(
    clippy::too_many_lines,
    reason = "each arm is one command in a dispatch table"
)]
fn run(mesh: &mut Mesh, command: &Value) -> Result<(String, Value), String> {
    let name = command
        .get("command")
        .and_then(Value::as_str)
        .ok_or("a command needs command, its name")?;
    if let Some(reply) = run_surface(mesh, name, command)? {
        return Ok((name.to_owned(), reply));
    }
    if let Some(reply) = run_parts(mesh, name, command)? {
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
            let primitive = command
                .get("primitive")
                .ok_or("add_primitive needs primitive")?;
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
            mesh.translate_vertices(
                &ids(command, "vertices")?,
                vec3(command, "delta", [0.0; 3])?,
            )?;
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
            changed(
                &mesh.extrude_faces(&ids(command, "faces")?, number(command, "distance", 0.0)?)?,
            )
        }
        "inset_faces" => {
            only(command, &["command", "faces", "amount"])?;
            changed(&mesh.inset_faces(&ids(command, "faces")?, number(command, "amount", 0.5)?)?)
        }
        "loop_cut" => {
            only(command, &["command", "edge", "position"])?;
            let edge = ids(command, "edge")?;
            let [a, b] = edge[..] else {
                return Err("edge is two vertex ids".into());
            };
            changed(&mesh.loop_cut([a, b], number(command, "position", 0.5)?)?)
        }
        "bevel_edges" => {
            only(
                command,
                &["command", "edges", "width", "segments", "profile"],
            )?;
            let segments = usize::try_from(count(command, "segments", 1)?).unwrap_or(usize::MAX);
            let change = mesh.bevel_rounded(
                &edge_pairs(command, "edges")?,
                number(command, "width", 0.0)?,
                segments,
                number(command, "profile", 0.5)?,
            )?;
            checked(&change, mesh)
        }
        "subdivide" => {
            only(command, &["command", "levels", "creases"])?;
            let levels = usize::try_from(count(command, "levels", 1)?).unwrap_or(usize::MAX);
            let mut creases = Vec::new();
            for item in command
                .get("creases")
                .map_or(&[][..], |c| c.as_array().unwrap_or(&[]))
            {
                let parts = item
                    .as_array()
                    .ok_or("each crease is [vertex, vertex, sharpness]")?;
                let [first, second, sharpness] = parts else {
                    return Err("each crease is [vertex, vertex, sharpness]".into());
                };
                let (Some(first), Some(second), Some(sharpness)) =
                    (first.as_u64(), second.as_u64(), sharpness.as_f64())
                else {
                    return Err("each crease is [vertex, vertex, sharpness]".into());
                };
                creases.push(([first, second], sharpness));
            }
            if command
                .get("creases")
                .is_some_and(|c| c.as_array().is_none())
            {
                return Err("creases is a list of [vertex, vertex, sharpness]".into());
            }
            checked(&mesh.subdivide(levels, &creases)?, mesh)
        }
        other => return Err(format!("{other} is not a native command")),
    };
    Ok((name.to_owned(), reply))
}

/// The commands on UVs, skin and the checks. `None` when `name` is not one of them.
#[expect(
    clippy::too_many_lines,
    reason = "each arm is one command in a dispatch table"
)]
fn run_surface(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Option<Value>, String> {
    if let Some(reply) = run_clips(mesh, name, command)? {
        return Ok(Some(reply));
    }
    Ok(Some(match name {
        "check" => {
            only(command, &["command", "triangle_budget", "texture_size"])?;
            let mut options = genos_meshcheck::Options::default();
            if command.get("triangle_budget").is_some() {
                options.triangle_budget = Some(
                    usize::try_from(count(command, "triangle_budget", 0)?).unwrap_or(usize::MAX),
                );
            }
            if command.get("texture_size").is_some() {
                options.texture_size = Some(number(command, "texture_size", 0.0)?);
            }
            genos_meshcheck::run(&mesh.model, &options).to_json()
        }
        "evaluate" => {
            only(
                command,
                &[
                    "command",
                    "triangle_budget",
                    "texture_size",
                    "inner",
                    "outer",
                    "face",
                ],
            )?;
            evaluate_command(mesh, command)?
        }
        "project_uvs" => {
            only(command, &["command", "faces", "projection", "axis", "size"])?;
            let faces = if command.get("faces").is_some() {
                ids(command, "faces")?
            } else {
                Vec::new()
            };
            let projection = match command.get("projection").and_then(Value::as_str) {
                Some("box") => Projection::Box,
                Some("planar") => {
                    Projection::Planar(match command.get("axis").and_then(Value::as_str) {
                        Some("x") => 0,
                        Some("y") => 1,
                        Some("z") => 2,
                        _ => return Err("a planar projection needs axis: x, y or z".into()),
                    })
                }
                _ => return Err("projection is box or planar".into()),
            };
            mesh.project_uvs(&faces, projection, number(command, "size", 1.0)?)?;
            object([(
                "faces",
                size(if faces.is_empty() {
                    mesh.model.faces.len()
                } else {
                    faces.len()
                }),
            )])
        }
        "mark_seams" => {
            only(command, &["command", "edges", "seam"])?;
            let on = match command.get("seam") {
                None => true,
                Some(v) => v
                    .as_bool()
                    .ok_or("seam is true to mark the edges or false to clear them")?,
            };
            mesh.mark_seams(&edge_pairs(command, "edges")?, on)?;
            seam_list(mesh)
        }
        "seams" => {
            only(command, &["command"])?;
            seam_list(mesh)
        }
        "islands" => {
            only(command, &["command", "faces"])?;
            let faces = if command.get("faces").is_some() {
                ids(command, "faces")?
            } else {
                Vec::new()
            };
            let islands = mesh.islands(&faces)?;
            object([(
                "islands",
                array(
                    islands
                        .iter()
                        .map(|i| array(i.iter().map(|f| id(*f)).collect()))
                        .collect(),
                ),
            )])
        }
        "unwrap_uvs" => {
            only(command, &["command", "faces", "texture_size", "within"])?;
            let faces = if command.get("faces").is_some() {
                ids(command, "faces")?
            } else {
                Vec::new()
            };
            let texture = number(command, "texture_size", 1024.0)?;
            // Within the limits unless the command says `within: false`: an agent gets UVs that pass without asking.
            let within = command.get("within");
            if within.and_then(Value::as_bool) == Some(false) {
                let islands = mesh.unwrap_uvs(&faces)?;
                return Ok(Some(object([
                    ("islands", size(islands)),
                    ("uv", uv_measure(mesh, texture)),
                ])));
            }
            let mut limits = Limits::default();
            if let Some(within) = within.filter(|w| w.as_bool() != Some(true)) {
                only(within, &["stretch", "density_ratio"])?;
                limits = Limits {
                    stretch: number(within, "stretch", limits.stretch)?,
                    density_ratio: number(within, "density_ratio", limits.density_ratio)?,
                };
            }
            let done = mesh.unwrap_uvs_within(&faces, limits)?;
            let cuts = array(
                done.cuts
                    .iter()
                    .map(|[a, b]| array(vec![id(*a), id(*b)]))
                    .collect(),
            );
            object([
                ("islands", size(done.islands)),
                ("cuts", cuts),
                ("unmet", size(done.unmet)),
                ("uv", uv_measure(mesh, texture)),
            ])
        }
        "pack_uvs" => {
            only(command, &["command", "gap", "texture_size"])?;
            let packed = mesh.pack_uvs(number(command, "gap", 0.004)?)?;
            object([
                ("islands", size(packed.islands)),
                ("scale", float(packed.scale)),
                ("used", float(packed.used)),
                (
                    "uv",
                    uv_measure(mesh, number(command, "texture_size", 1024.0)?),
                ),
            ])
        }
        "add_bone" => {
            only(command, &["command", "name", "parent", "position", "tail"])?;
            let name = command
                .get("name")
                .and_then(Value::as_str)
                .ok_or("add_bone needs name")?;
            let tail = if command.get("tail").is_some() {
                Some(vec3(command, "tail", [0.0; 3])?)
            } else {
                None
            };
            mesh.add_bone(
                name,
                command.get("parent").and_then(Value::as_str),
                vec3(command, "position", [0.0; 3])?,
                tail,
            )?;
            object([("bones", size(mesh.model.bones.len()))])
        }
        "set_weights" => {
            only(command, &["command", "vertices", "weights"])?;
            let pairs = command
                .get("weights")
                .and_then(Value::as_array)
                .ok_or("weights is a list of {bone, weight}")?;
            let list: Vec<(String, f64)> = pairs
                .iter()
                .map(|p| {
                    Some((
                        p.get("bone")?.as_str()?.to_owned(),
                        p.get("weight")?.as_f64()?,
                    ))
                })
                .collect::<Option<_>>()
                .ok_or("each weight is {bone, weight}")?;
            mesh.set_weights(&ids(command, "vertices")?, &list)?;
            object([])
        }
        "auto_weights" => {
            only(command, &["command", "vertices", "count"])?;
            let vertices = if command.get("vertices").is_some() {
                ids(command, "vertices")?
            } else {
                Vec::new()
            };
            let done = mesh.auto_weights(
                &vertices,
                usize::try_from(count(command, "count", 2)?).unwrap_or(0),
            )?;
            object([("weighted", size(done))])
        }
        _ => return Ok(None),
    }))
}

fn run_clips(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Option<Value>, String> {
    Ok(Some(match name {
        "set_clip" => {
            only(command, &["command", "name", "duration", "tracks"])?;
            let name = command.get("name").and_then(Value::as_str).ok_or("set_clip needs name")?;
            mesh.set_clip(name, number(command, "duration", 0.0)?, parse_tracks(command)?)?;
            clip_list(mesh)
        }
        "remove_clip" => {
            only(command, &["command", "name"])?;
            let name = command.get("name").and_then(Value::as_str).ok_or("remove_clip needs name")?;
            mesh.remove_clip(name)?;
            clip_list(mesh)
        }
        "clips" => {
            only(command, &["command"])?;
            clip_list(mesh)
        }
        "sample_clip" => {
            only(command, &["command", "name", "time", "loop"])?;
            let name = command.get("name").and_then(Value::as_str).ok_or("sample_clip needs name")?;
            let time = number(command, "time", 0.0)?;
            let wrap = command.get("loop").and_then(Value::as_bool).unwrap_or(false);
            sampled_reply(mesh, name, time, wrap, &mesh.sample_clip(name, time, wrap)?)
        }
        _ => return Ok(None),
    }))
}

fn parse_tracks(command: &Value) -> Result<Vec<crate::Track>, String> {
    let list = command.get("tracks").and_then(Value::as_array).ok_or("set_clip needs tracks")?;
    list.iter()
        .map(|track| {
            let bone = track.get("bone").and_then(Value::as_str).ok_or("each track is {bone, keys}")?;
            let keys = track.get("keys").and_then(Value::as_array).ok_or("each track is {bone, keys}")?;
            let keys = keys
                .iter()
                .map(|key| {
                    let time = key.get("time").and_then(Value::as_f64).ok_or("each key is {time, rotation}")?;
                    Ok(crate::Key { time, rotation: vec3(key, "rotation", [0.0; 3])? })
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(crate::Track { bone: bone.to_owned(), keys })
        })
        .collect()
}

fn clip_list(mesh: &Mesh) -> Value {
    object([(
        "clips",
        array(
            mesh.clips()
                .into_iter()
                .map(|clip| {
                    object([
                        ("name", string(clip.name.clone())),
                        ("duration", float(clip.duration)),
                        ("bones", array(clip.tracks.iter().map(|t| string(t.bone.clone())).collect())),
                    ])
                })
                .collect(),
        ),
    )])
}

fn sampled_reply(mesh: &Mesh, name: &str, time: f64, wrap: bool, posed: &genos_meshcheck::skin::SkinPose) -> Value {
    let duration = mesh.clips().into_iter().find(|clip| clip.name == name).map_or(0.0, |clip| clip.duration);
    let point = |p: [f64; 3]| array(p.iter().copied().map(float).collect());
    let bones = array(
        mesh.model
            .bones
            .iter()
            .map(|bone| {
                let posed_bone = posed.bones.get(&bone.name);
                let tail = posed_bone.and_then(|b| b.tail).or(bone.tail);
                object([
                    ("name", string(bone.name.clone())),
                    ("position", point(posed_bone.map_or(bone.position, |b| b.position))),
                    ("tail", tail.map_or(Value::Null, point)),
                ])
            })
            .collect(),
    );
    let vertices = array(
        posed
            .vertices
            .iter()
            .map(|(vertex, p)| object([("id", id(*vertex)), ("position", point(*p))]))
            .collect(),
    );
    object([
        ("clip", string(name.to_owned())),
        ("time", float(time)),
        ("loop", json_bool(wrap)),
        ("duration", float(duration)),
        ("bones", bones),
        ("vertices", vertices),
    ])
}

fn seam_list(mesh: &Mesh) -> Value {
    object([(
        "seams",
        array(
            mesh.seams()
                .iter()
                .map(|[a, b]| array(vec![id(*a), id(*b)]))
                .collect(),
        ),
    )])
}

/// What the UV check says of the mapped faces: stretch (1 keeps shape) and
/// the texel density ratio between the faces, at `texture_size` pixels.
fn uv_measure(mesh: &Mesh, texture_size: f64) -> Value {
    let uv = genos_meshcheck::uv::check(&mesh.model, Some(texture_size));
    let worst = uv.worst.first().map_or(0.0, |f| f.stretch);
    let (ratio, median) = uv
        .density
        .as_ref()
        .map_or((0.0, 0.0), |d| (d.ratio, d.median));
    object([
        ("mapped_faces", size(uv.mapped_faces)),
        ("stretch_mean", float(uv.stretch_mean)),
        ("stretch_p95", float(uv.stretch_p95)),
        ("stretch_max", float(worst)),
        ("texel_ratio", float(ratio)),
        ("texel_median", float(median)),
        ("mirrored_faces", size(uv.mirrored_faces)),
        ("out_of_range_faces", size(uv.out_of_range_faces)),
    ])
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
        ("parts", size(mesh.parts.len())),
    ])
}

fn read(mesh: &Mesh) -> Value {
    let point = |p: &[f64; 3]| array(p.iter().map(|c| float(*c)).collect());
    let vertices = mesh
        .model
        .vertices
        .iter()
        .map(|(k, p)| (k.to_string(), point(p)))
        .collect();
    let faces = mesh
        .model
        .faces
        .iter()
        .map(|(k, c)| (k.to_string(), array(c.iter().map(|v| id(*v)).collect())))
        .collect();
    Value::Object(vec![
        ("vertices".into(), Value::Object(vertices)),
        ("faces".into(), Value::Object(faces)),
    ])
}

/// What an operation changed, with the topology check of the mesh it left.
fn checked(change: &Change, mesh: &Mesh) -> Value {
    let found = genos_meshcheck::topology::check(&mesh.model);
    let mut reply = changed(change);
    if let Value::Object(pairs) = &mut reply {
        let failures = found
            .failures()
            .iter()
            .map(|f| Value::String(f.clone()))
            .collect();
        pairs.push((
            "check".to_owned(),
            object([
                ("failures", array(failures)),
                ("boundary_edges", size(found.boundary_edges)),
                ("non_manifold_edges", size(found.non_manifold_edges.len())),
                ("degenerate_faces", size(found.degenerate_faces.len())),
                ("faces", size(found.faces)),
            ]),
        ));
    }
    reply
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
        Some(v) => v
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| format!("{key} is a whole number")),
    }
}

fn ids(value: &Value, key: &str) -> Result<Vec<u64>, String> {
    let items = value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{key} is a list of ids"))?;
    items
        .iter()
        .map(|v| v.as_u64().ok_or_else(|| format!("{key} is a list of ids")))
        .collect()
}

fn edge_pairs(value: &Value, key: &str) -> Result<Vec<[u64; 2]>, String> {
    let list = value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{key} is a list of [vertex, vertex] pairs"))?;
    list.iter()
        .map(|pair| {
            match pair
                .as_array()
                .map(|p| p.iter().map(Value::as_i64).collect::<Vec<_>>())
                .as_deref()
            {
                Some([Some(a), Some(b)]) => Ok([
                    u64::try_from(*a).map_err(|_| "vertex ids are not negative")?,
                    u64::try_from(*b).map_err(|_| "vertex ids are not negative")?,
                ]),
                _ => Err(format!("{key} is a list of [vertex, vertex] pairs")),
            }
        })
        .collect()
}

fn vec3(value: &Value, key: &str, default: [f64; 3]) -> Result<[f64; 3], String> {
    let Some(items) = value.get(key) else {
        return Ok(default);
    };
    let list = items
        .as_array()
        .ok_or_else(|| format!("{key} is three numbers"))?;
    match list
        .iter()
        .map(Value::as_f64)
        .collect::<Option<Vec<f64>>>()
        .as_deref()
    {
        Some(&[x, y, z]) => Ok([x, y, z]),
        _ => Err(format!("{key} is three numbers")),
    }
}

fn evaluate_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    let mut options = genos_meshcheck::Options::default();
    if command.get("triangle_budget").is_some() {
        options.triangle_budget =
            Some(usize::try_from(count(command, "triangle_budget", 0)?).unwrap_or(usize::MAX));
    }
    if command.get("texture_size").is_some() {
        options.texture_size = Some(number(command, "texture_size", 0.0)?);
    }
    if let (Some(inner), Some(outer)) = (
        command.get("inner").and_then(Value::as_str),
        command.get("outer").and_then(Value::as_str),
    ) {
        options.clothing = Some(genos_meshcheck::ClothingPair {
            inner: mesh.part_vertices(inner, true)?.into_iter().collect(),
            outer: mesh.part_vertices(outer, true)?.into_iter().collect(),
            inner_name: inner.to_owned(),
            outer_name: outer.to_owned(),
        });
    }
    let face = command.get("face").and_then(Value::as_str).or_else(|| {
        ["face", "head"]
            .into_iter()
            .find(|n| mesh.parts.contains_key(*n))
    });
    if let Some(name) = face {
        options.face_vertices = Some(mesh.part_vertices(name, true)?.into_iter().collect());
    }
    Ok(genos_meshcheck::evaluate(&mesh.model, &options).to_json())
}

#[expect(
    clippy::too_many_lines,
    reason = "each arm is one command in a dispatch table"
)]
fn run_parts(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Option<Value>, String> {
    Ok(Some(match name {
        "add_part" => {
            only(command, &["command", "name", "parent", "vertices", "faces"])?;
            let part = command
                .get("name")
                .and_then(Value::as_str)
                .ok_or("add_part needs name")?;
            let parent = command.get("parent").and_then(Value::as_str);
            let vertices = if command.get("vertices").is_some() {
                ids(command, "vertices")?
            } else {
                Vec::new()
            };
            let faces = if command.get("faces").is_some() {
                ids(command, "faces")?
            } else {
                Vec::new()
            };
            mesh.add_part(part, parent, &vertices, &faces)?;
            object([("parts", size(mesh.parts.len()))])
        }
        "rename_part" => {
            only(command, &["command", "name", "to"])?;
            let part = command
                .get("name")
                .and_then(Value::as_str)
                .ok_or("rename_part needs name")?;
            let to = command
                .get("to")
                .and_then(Value::as_str)
                .ok_or("rename_part needs to")?;
            mesh.rename_part(part, to)?;
            object([])
        }
        "set_part_parent" => {
            only(command, &["command", "name", "parent"])?;
            let part = command
                .get("name")
                .and_then(Value::as_str)
                .ok_or("set_part_parent needs name")?;
            mesh.set_part_parent(part, command.get("parent").and_then(Value::as_str))?;
            object([])
        }
        "set_part_relation" => {
            only(command, &["command", "name", "relation", "of", "axis", "w"])?;
            let part = command
                .get("name")
                .and_then(Value::as_str)
                .ok_or("set_part_relation needs name")?;
            mesh.set_part_relation(part, relation_of(command)?)?;
            object([])
        }
        "remove_part" => {
            only(command, &["command", "name"])?;
            let part = command
                .get("name")
                .and_then(Value::as_str)
                .ok_or("remove_part needs name")?;
            mesh.remove_part(part)?;
            object([("parts", size(mesh.parts.len()))])
        }
        "parts" => {
            only(command, &["command"])?;
            let list: Vec<Value> = mesh
                .parts
                .keys()
                .filter_map(|n| mesh.part_summary(n, false).ok().map(part_json))
                .collect();
            object([("parts", array(list))])
        }
        "part" => {
            only(command, &["command", "name", "descendants", "vertices"])?;
            let part = command
                .get("name")
                .and_then(Value::as_str)
                .ok_or("part needs name")?;
            let descendants = command
                .get("descendants")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let mut reply = part_json(mesh.part_summary(part, descendants)?);
            if command.get("vertices").and_then(Value::as_bool) == Some(true) {
                if let Value::Object(pairs) = &mut reply {
                    let ids: Vec<Value> = mesh
                        .part_vertices(part, descendants)?
                        .into_iter()
                        .map(id)
                        .collect();
                    pairs.push(("vertex_ids".into(), array(ids)));
                }
            }
            reply
        }
        "thicken_part" => {
            only(command, &["command", "name", "amount"])?;
            let part = command
                .get("name")
                .and_then(Value::as_str)
                .ok_or("thicken_part needs name")?;
            changed(&mesh.thicken_part(part, number(command, "amount", 0.1)?)?)
        }
        _ => return Ok(None),
    }))
}

fn relation_of(command: &Value) -> Result<crate::Relation, String> {
    match command.get("relation").and_then(Value::as_str) {
        Some("unique") | None => Ok(crate::Relation::Unique),
        Some("mirrored") => {
            let of = command
                .get("of")
                .and_then(Value::as_str)
                .ok_or("mirrored needs of")?;
            let axis = match command.get("axis").and_then(Value::as_str) {
                Some("x") => 0,
                Some("y") => 1,
                Some("z") => 2,
                None => match command.get("axis").and_then(Value::as_u64) {
                    Some(0) => 0,
                    Some(1) => 1,
                    Some(2) => 2,
                    _ => return Err("axis is x, y or z".into()),
                },
                _ => return Err("axis is x, y or z".into()),
            };
            Ok(crate::Relation::Mirrored {
                of: of.to_owned(),
                axis,
                w: number(command, "w", 0.0)?,
            })
        }
        Some("instance") => {
            let of = command
                .get("of")
                .and_then(Value::as_str)
                .ok_or("instance needs of")?;
            Ok(crate::Relation::Instance { of: of.to_owned() })
        }
        Some(other) => Err(format!(
            "relation is unique, mirrored or instance, not {other}"
        )),
    }
}

fn part_json(summary: crate::PartSummary) -> Value {
    let relation = match &summary.relation {
        crate::Relation::Unique => object([("kind", string("unique"))]),
        crate::Relation::Mirrored { of, axis, w } => object([
            ("kind", string("mirrored")),
            ("of", string(of.clone())),
            ("axis", string(["x", "y", "z"][*axis])),
            ("w", float(*w)),
        ]),
        crate::Relation::Instance { of } => {
            object([("kind", string("instance")), ("of", string(of.clone()))])
        }
    };
    let bounds = summary.bounds.map_or(Value::Null, |(min, max)| {
        object([
            ("min", array(min.iter().map(|c| float(*c)).collect())),
            ("max", array(max.iter().map(|c| float(*c)).collect())),
        ])
    });
    let bones = Value::Object(
        summary
            .bones
            .into_iter()
            .map(|(name, share)| (name, float(share)))
            .collect(),
    );
    let neighbours = Value::Object(
        summary
            .neighbours
            .into_iter()
            .map(|(name, edges)| (name, size(edges)))
            .collect(),
    );
    object([
        ("name", string(summary.name)),
        ("parent", summary.parent.map_or(Value::Null, string)),
        ("relation", relation),
        ("vertices", size(summary.vertices)),
        ("faces", size(summary.faces)),
        (
            "missing",
            array(summary.missing.iter().map(|v| id(*v)).collect()),
        ),
        ("bounds", bounds),
        (
            "centroid",
            array(summary.centroid.iter().map(|c| float(*c)).collect()),
        ),
        ("bones", bones),
        ("neighbours", neighbours),
        ("uv_islands", size(summary.uv_islands)),
    ])
}
