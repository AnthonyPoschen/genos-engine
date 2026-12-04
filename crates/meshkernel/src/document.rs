//! Open native documents: a [`Mesh`] held in a [`genos_docstore::Store`], so it
//! has a revision, an author journal and undo, edited by command objects.
//!
//! A command is `{"command": "extrude_faces", "faces": [6], "distance": 1}`.
//! The store runs a list of them as one edit and undoes exactly; this module
//! says what each command does to a mesh. The record is `docs/systems/mesh-kernel.md`.

use std::path::Path;

use genos_docstore::{Editable, Store};
use genos_json::{array, float, int, object, string, Value};
use genos_meshcheck::topology;

use crate::surface::Projection;
use crate::{primitives, Change, Limits, Mesh};

pub use genos_docstore::{Entry, BATCH, HISTORY};

/// The native documents held open, by name.
pub type Documents = Store<Mesh>;

impl Editable for Mesh {
    const KIND: &'static str = "native document";

    fn run(&mut self, command: &Value) -> Result<(String, Value), String> {
        let reply = run(self, command)?;
        self.prune_selection();
        Ok(reply)
    }

    /// Selecting (and saving a selection) is not an undo step of its own.
    fn undoable_change(&self, before: &Self) -> bool {
        !self.same_except_selection(before)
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
    if let Some(reply) = run_select(mesh, name, command)? {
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
        "add_feature" => {
            only(
                command,
                &["command", "kind", "name", "center", "size", "facing"],
            )?;
            let kind = text(command, "kind")?;
            let name = command
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(kind)
                .to_owned();
            let change = mesh.add_feature(
                crate::features::Feature::parse(kind)?,
                &name,
                vec3(command, "center", [0.0; 3])?,
                number(command, "size", 0.0)?,
                number(command, "facing", 0.0)?,
            )?;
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

/// A list of `[x, y, z]` points under `key`.
fn point_list(value: &Value, key: &str) -> Result<Vec<[f64; 3]>, String> {
    let list = value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{key} is a list of [x, y, z] points"))?;
    list.iter()
        .map(|p| match p.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).as_deref() {
            Some(&[x, y, z]) => Ok([x, y, z]),
            _ => Err(format!("each {key} point is [x, y, z]")),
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

/// The evaluator's faults as JSON.
fn fault_values(faults: &[crate::surface_quality::Fault]) -> Value {
    array(
        faults
            .iter()
            .map(|f| {
                object([
                    ("kind", string(f.kind)),
                    ("at", array(f.at.iter().map(|x| float(*x)).collect())),
                    ("part", f.part.clone().map_or(Value::Null, string)),
                    ("vertices", size(f.vertices)),
                    ("length", float(f.length)),
                    ("peak_degrees", float(f.peak_degrees)),
                    ("severity", string(f.severity)),
                ])
            })
            .collect(),
    )
}

/// A surface-quality profile's thresholds; an unlimited count is null.
fn thresholds(p: &crate::surface_quality::Profile) -> Value {
    let limit = |n: usize| {
        if n == usize::MAX {
            Value::Null
        } else {
            size(n)
        }
    };
    object([
        ("rough_degrees", float(p.rough_degrees)),
        ("p95_degrees", float(p.p95_degrees)),
        ("max_ridges", limit(p.max_ridges)),
        ("max_crescents", limit(p.max_crescents)),
        ("max_bumps", limit(p.max_bumps)),
        ("lines_allowed", genos_json::bool(p.lines_allowed)),
        ("band_p95_degrees", float(p.band_p95_degrees)),
        ("max_bands", limit(p.max_bands)),
    ])
}

/// The heat-map PNG for `surface_quality`, when `png` is given.
fn quality_heat(
    mesh: &Mesh,
    command: &Value,
    profile: &crate::surface_quality::Profile,
    scope: &crate::surface_quality::Scope,
) -> Result<(), String> {
    if let Some(path) = command.get("png").and_then(Value::as_str) {
        let (yaw, pitch) = (number(command, "yaw", 0.0)?, number(command, "pitch", 0.0)?);
        let mut camera = mesh.frame(&std::collections::BTreeSet::new(), yaw, pitch);
        if command.get("center").is_some() {
            camera.center = vec3(command, "center", [0.0; 3])?;
            camera.extent = number(command, "extent", camera.extent)?;
        }
        let size = usize::try_from(count(command, "size", 768)?).unwrap_or(768);
        let (values, top) = match command.get("heat").and_then(Value::as_str) {
            None | Some("lumps") => (
                mesh.roughness_at(scope.scale, scope.laplacian),
                profile.rough_degrees * 3.0,
            ),
            Some("bands") => (
                mesh.band_relief(scope.band_scale),
                profile.band_p95_degrees.min(30.0) * 3.0,
            ),
            Some(other) => return Err(format!("heat is lumps or bands, not {other}")),
        };
        let png = mesh.heat_png(&camera, size.clamp(64, 2048), &values, top);
        std::fs::write(path, png).map_err(|e| format!("could not write {path}: {e}"))?;
    }
    Ok(())
}

/// The opt-in surface-quality evaluator: a profile (organic, stylised or
/// `hard_surface`), any threshold overridden, scoped by part, excluded
/// parts and the mask.
/// Narrow a quality check to the selection (`selection: true`) and/or a
/// ball (`ball: {center, radius}`), on top of any part, so a pass on one
/// feature is judged on that feature and not watered down by the whole mesh.
fn quality_region(
    mesh: &Mesh,
    command: &Value,
    only: Option<std::collections::BTreeSet<u64>>,
) -> Result<Option<std::collections::BTreeSet<u64>>, String> {
    let mut only = only;
    let mut narrow = |set: std::collections::BTreeSet<u64>| {
        only = Some(match only.take() {
            Some(old) => old.intersection(&set).copied().collect(),
            None => set,
        });
    };
    if command.get("selection").and_then(Value::as_bool) == Some(true) {
        if mesh.selection.vertices.is_empty() {
            return Err("selection: true, but nothing is selected".into());
        }
        narrow(mesh.selection.vertices.clone());
    }
    if let Some(ball) = command.get("ball") {
        let center = vec3(ball, "center", [0.0; 3])?;
        let radius = ball.get("radius").and_then(Value::as_f64).ok_or("ball is {center, radius}")?;
        narrow(
            mesh.model
                .vertices
                .iter()
                .filter(|(_, p)| crate::vec3::length(crate::vec3::sub(**p, center)) <= radius)
                .map(|(v, _)| *v)
                .collect(),
        );
    }
    Ok(only)
}

/// A list of `[right, up]` view offsets under `key`.
fn view_points(command: &Value, key: &str) -> Result<Vec<[f64; 2]>, String> {
    command
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{key} is a list of [right, up] points"))?
        .iter()
        .map(|p| match p.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).as_deref() {
            Some(&[x, y]) => Ok([x, y]),
            _ => Err(format!("each {key} point is [right, up]")),
        })
        .collect()
}

/// Points traced for an outline: `[right, up]` in the view given by yaw,
/// pitch and center, or, with `region`, pixels on that region's reference
/// image carried into its view; with `mirror`, one half of each (the
/// outline from the centre line round one side back to it, the parting from
/// one end to the centre line), the other half mirrored.
struct Traced {
    camera: crate::shade::Camera,
    outline: Vec<[f64; 2]>,
    parting: Option<Vec<[f64; 2]>>,
}

fn traced_points(mesh: &Mesh, command: &Value) -> Result<Traced, String> {
    let mirror = command.get("mirror").and_then(Value::as_bool) == Some(true);
    let mut outline = view_points(command, "outline")?;
    let mut parting = if command.get("parting").is_some() { Some(view_points(command, "parting")?) } else { None };
    let camera = if let Some(name) = command.get("region").and_then(Value::as_str) {
        let region = mesh.regions.get(name).ok_or_else(|| format!("no region {name}"))?;
        let path = region.reference.as_deref().ok_or_else(|| format!("region {name} has no reference image"))?;
        let size = crate::trace::image_size(path)?;
        let carry = |pts: &[[f64; 2]]| pts.iter().map(|p| crate::trace::pixel_to_view(region, size, *p)).collect::<Vec<_>>();
        outline = carry(&outline);
        parting = parting.map(|p| carry(&p));
        crate::shade::Camera { yaw: region.yaw, pitch: region.pitch, center: region.center, extent: region.radius }
    } else {
        crate::shade::Camera {
            yaw: number(command, "yaw", 0.0)?,
            pitch: number(command, "pitch", 0.0)?,
            center: vec3(command, "center", [0.0; 3])?,
            extent: 1.0,
        }
    };
    if mirror {
        outline = crate::trace::mirror_outline(&outline);
        parting = parting.map(|p| crate::trace::mirror_line(&p));
    }
    Ok(Traced { camera, outline, parting })
}

/// The faces whose silhouette `outline_fit` measures: a part's, else the
/// selected faces, else the faces wholly inside the selected vertices.
fn fit_faces(mesh: &Mesh, command: &Value) -> Result<std::collections::BTreeSet<u64>, String> {
    let within = |set: &std::collections::BTreeSet<u64>| -> std::collections::BTreeSet<u64> {
        mesh.model.faces.iter().filter(|(_, c)| c.iter().all(|v| set.contains(v))).map(|(f, _)| *f).collect()
    };
    let faces = if let Some(name) = command.get("part").and_then(Value::as_str) {
        within(&mesh.parts.get(name).ok_or_else(|| format!("no part {name}"))?.vertices)
    } else if mesh.selection.faces.is_empty() {
        within(&mesh.selection.vertices)
    } else {
        mesh.selection.faces.clone()
    };
    if faces.is_empty() {
        return Err("the feature needs faces: select them or name a part".into());
    }
    Ok(faces)
}

fn outline_fit_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "region", "outline", "mirror", "part", "visible", "strict", "radius", "grid", "png", "size", "yaw", "pitch", "center"])?;
    let traced = traced_points(mesh, command)?;
    let region = command.get("region").and_then(Value::as_str).and_then(|n| mesh.regions.get(n));
    let radius = region.map_or(number(command, "radius", 0.1)?, |r| r.radius);
    let mut faces = fit_faces(mesh, command)?;
    if command.get("visible").and_then(Value::as_bool) == Some(true) {
        faces = mesh.visible_faces(&traced.camera, &faces);
    }
    // A selection that is the lasso of this very outline fits it by
    // construction: the number says nothing about the mesh.
    let lassoed = mesh.lasso_faces(&traced.camera, &traced.outline);
    let shared = faces.intersection(&lassoed).count();
    let union = faces.union(&lassoed).count().max(1);
    let circular = command.get("part").is_none() && shared * 10 >= union * 9;
    if circular && command.get("strict").and_then(Value::as_bool) == Some(true) {
        return Err("the selected faces are the lasso of this same outline, so the fit is circular: fit a part (`part`, with `visible` for what shows) or faces picked another way".into());
    }
    let grid = usize::try_from(count(command, "grid", 256)?).unwrap_or(256);
    let fit = mesh.outline_fit(&traced.camera, radius, &traced.outline, &faces, grid)?;
    let mut written = Value::Null;
    if let Some(path) = command.get("png").and_then(Value::as_str) {
        let region = region.ok_or("png needs a region")?;
        let spec = region_focus(region, usize::try_from(count(command, "size", 400)?).unwrap_or(400));
        let mut lines = vec![(traced.outline.clone(), true, [255, 40, 40])];
        lines.extend(mesh.faces_outline(&traced.camera, &faces).into_iter().map(|s| (s.to_vec(), false, [40, 220, 255])));
        std::fs::write(path, mesh.focus_png_marked(&spec, &lines)?).map_err(|e| format!("could not write {path}: {e}"))?;
        written = string(path);
    }
    let four = |b: [f64; 4]| array(b.iter().map(|v| float(*v)).collect());
    Ok(object([
        ("iou", float(fit.iou)),
        ("width_ratio", float(fit.width_ratio)),
        ("height_ratio", float(fit.height_ratio)),
        ("area_ratio", float(fit.area_ratio)),
        ("offset", array(vec![float(fit.offset[0]), float(fit.offset[1])])),
        ("mesh_box", four(fit.mesh_box)),
        ("reference_box", four(fit.reference_box)),
        ("faces", size(faces.len())),
        ("circular", Value::Bool(circular)),
        (
            "warning",
            if circular {
                string("CIRCULAR: the selected faces are the lasso of this same outline, so this fit says nothing about the mesh; fit a part (`part`, with `visible` for what shows) or faces picked another way")
            } else {
                Value::Null
            },
        ),
        ("png", written),
    ]))
}

/// A view point `[right, up]` in `camera` as a world point on the plane
/// through the region's centre facing the view.
fn view_to_world(camera: &crate::shade::Camera, at: [f64; 2]) -> [f64; 3] {
    let (right, up, _) = camera.axes();
    [0, 1, 2].map(|k| camera.center[k] + right[k] * at[0] + up[k] * at[1])
}

fn world_to_view(camera: &crate::shade::Camera, p: [f64; 3]) -> [f64; 2] {
    let (right, up, _) = camera.axes();
    let d = crate::vec3::sub(p, camera.center);
    [crate::vec3::dot(d, right), crate::vec3::dot(d, up)]
}

/// Landmarks named on a region's reference, in the image's own pixels, and
/// the conversion between those pixels and the region's view and world.
/// `landmark_set` (one `name` and `pixel`, or `landmarks` as a map of name to
/// pixel), `landmark_get`, `landmark_clear` (a `name`, or all),
/// `pixel_to_world` (`points` as pixels) and `world_to_pixel` (`points` as
/// world positions). World positions are on the plane through the region's
/// centre that faces the view: a pixel has no depth.
fn landmark_command(mesh: &mut Mesh, which: &str, command: &Value) -> Result<Value, String> {
    only(command, &["command", "region", "name", "pixel", "landmarks", "points"])?;
    let region_name = text(command, "region")?.to_owned();
    let region = mesh.regions.get(&region_name).cloned().ok_or_else(|| format!("no region {region_name}"))?;
    let path = region.reference.as_deref().ok_or_else(|| format!("region {region_name} has no reference image"))?;
    let dims = crate::trace::image_size(path)?;
    let camera = crate::shade::Camera { yaw: region.yaw, pitch: region.pitch, center: region.center, extent: region.radius };
    let pair = |v: &Value, what: &str| -> Result<[f64; 2], String> {
        match v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).as_deref() {
            Some(&[x, y]) => Ok([x, y]),
            _ => Err(format!("{what} is [x, y] in the reference's pixels")),
        }
    };
    let describe = |name: &str, pixel: [f64; 2]| {
        let view = crate::trace::pixel_to_view(&region, dims, pixel);
        object([
            ("name", string(name)),
            ("pixel", array(vec![float(pixel[0]), float(pixel[1])])),
            ("view", array(vec![float(view[0]), float(view[1])])),
            ("world", array(view_to_world(&camera, view).iter().map(|c| float(*c)).collect())),
        ])
    };
    match which {
        "landmark_set" => {
            let mut given: Vec<(String, [f64; 2])> = Vec::new();
            if let Some(pairs) = command.get("landmarks") {
                let Value::Object(pairs) = pairs else { return Err("landmarks is a map of name to [x, y] pixels".into()) };
                for (n, p) in pairs {
                    given.push((n.clone(), pair(p, n)?));
                }
            }
            if let Some(n) = command.get("name").and_then(Value::as_str) {
                given.push((n.to_owned(), pair(command.get("pixel").ok_or("landmark_set with a name needs pixel")?, n)?));
            }
            if given.is_empty() {
                return Err("landmark_set needs name and pixel, or landmarks".into());
            }
            let entry = mesh.regions.get_mut(&region_name).ok_or("region vanished")?;
            for (n, p) in &given {
                entry.landmarks.insert(n.clone(), *p);
            }
            Ok(object([("landmarks", array(given.iter().map(|(n, p)| describe(n, *p)).collect())), ("count", size(entry.landmarks.len()))]))
        }
        "landmark_get" => Ok(object([("landmarks", array(region.landmarks.iter().map(|(n, p)| describe(n, *p)).collect()))])),
        "landmark_clear" => {
            let entry = mesh.regions.get_mut(&region_name).ok_or("region vanished")?;
            match command.get("name").and_then(Value::as_str) {
                Some(n) => {
                    entry.landmarks.remove(n).ok_or_else(|| format!("no landmark {n}"))?;
                }
                None => entry.landmarks.clear(),
            }
            Ok(object([("count", size(entry.landmarks.len()))]))
        }
        "pixel_to_world" => {
            let points = command.get("points").and_then(Value::as_array).ok_or("pixel_to_world needs points as [x, y] pixels")?;
            let mut out = Vec::new();
            for p in points {
                let pixel = pair(p, "a point")?;
                let view = crate::trace::pixel_to_view(&region, dims, pixel);
                out.push(object([("view", array(vec![float(view[0]), float(view[1])])), ("world", array(view_to_world(&camera, view).iter().map(|c| float(*c)).collect()))]));
            }
            Ok(object([("points", array(out))]))
        }
        _ => {
            let points = command.get("points").and_then(Value::as_array).ok_or("world_to_pixel needs points as [x, y, z] world positions")?;
            let mut out = Vec::new();
            for p in points {
                let w: Vec<f64> = p.as_array().map_or_default(|a| a.iter().filter_map(Value::as_f64).collect());
                let [x, y, z] = w[..] else { return Err("a world point is [x, y, z]".into()) };
                let view = world_to_view(&camera, [x, y, z]);
                let pixel = crate::trace::view_to_pixel(&region, dims, view);
                out.push(object([("view", array(vec![float(view[0]), float(view[1])])), ("pixel", array(vec![float(pixel[0]), float(pixel[1])]))]));
            }
            Ok(object([("points", array(out))]))
        }
    }
}

/// A whole pixel index from a JSON number (negative reads as 0).
fn pixel_index(value: f64) -> usize {
    format!("{:.0}", value.max(0.0).round()).parse().unwrap_or(0)
}

fn pixel_numbers(value: &Value, what: &str, want: usize) -> Result<Vec<usize>, String> {
    let list: Vec<usize> = value.as_array().map_or_else(Vec::new, |items| items.iter().filter_map(Value::as_f64).map(pixel_index).collect());
    if list.len() == want {
        Ok(list)
    } else {
        Err(format!("{what} is {want} numbers in image pixels"))
    }
}

fn pixel_boxes(command: &Value, key: &str) -> Result<Vec<[usize; 4]>, String> {
    let Some(list) = command.get(key) else { return Ok(Vec::new()) };
    let items = list.as_array().ok_or_else(|| format!("{key} is a list of [x0, y0, x1, y1] pixel boxes"))?;
    items
        .iter()
        .map(|item| {
            let n = pixel_numbers(item, &format!("each {key} box [x0, y0, x1, y1]"), 4)?;
            Ok([n[0], n[1], n[2], n[3]])
        })
        .collect()
}

fn round_json(r: &crate::conform_warp::Round, scale: f64) -> Value {
    object([
        ("views", array(r.views.iter().map(|v| object([("p95", float(v.p95 * scale)), ("max", float(v.max * scale)), ("mean_abs", float(v.mean_abs * scale))])).collect())),
        ("pins", r.pins.map_or(Value::Null, |p| object([("mean", float(p[0] * scale)), ("max", float(p[1] * scale))]))),
        ("ring_roughness", object([("mean_deg", float(r.roughness[0])), ("max_deg", float(r.roughness[1]))])),
        ("ripple_deg", float(r.ripple)),
        ("ripple_excess_deg", float(r.ripple_excess)),
        ("moved_max", float(r.moved_max * scale)),
        ("kept", Value::Bool(r.kept)),
    ])
}

/// The vertices inside `ripple_box` (`[min, max]` world), for the ripple guard.
fn ripple_box_of(mesh: &Mesh, command: &Value) -> Result<Option<std::collections::BTreeSet<u64>>, String> {
    let Some(b) = command.get("ripple_box") else { return Ok(None) };
    let (lo, hi) = (vec3(b, "min", [0.0; 3])?, vec3(b, "max", [0.0; 3])?);
    Ok(Some(mesh.model.vertices.iter().filter(|(_, p)| (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k])).map(|(v, _)| *v).collect()))
}

/// `conform_warp`: warp every in-scope vertex toward the reference outlines of
/// one or more views (and landmark pins), so the whole volume follows and
/// curved surfaces stay curved. Reports each round's numbers, in mm.
fn conform_warp_command(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "views", "pins", "rounds", "strength", "tolerance", "locked", "locked_part", "ripple_box", "ripple_tolerance", "base_window", "detail_reach", "pull", "detail_pull", "part", "all", "unit_scale"])?;
    let items = command.get("views").and_then(Value::as_array).ok_or("conform_warp needs views: a list of {region, outline} (outline in the reference's pixels)")?;
    let scale = number(command, "unit_scale", 1000.0)?;
    let faces: std::collections::BTreeSet<u64> = if command.get("all").and_then(Value::as_bool) == Some(true) { mesh.model.faces.keys().copied().collect() } else { fit_faces(mesh, command)? };
    let mut views = Vec::new();
    let mut regions: Vec<Option<String>> = Vec::new();
    for item in items {
        only(item, &["region", "outline", "mirror", "ignore", "yaw", "pitch", "center", "radius", "reach", "step"])?;
        let traced = traced_points(mesh, item)?;
        let region = item.get("region").and_then(Value::as_str).and_then(|n| mesh.regions.get(n));
        let radius = region.map_or(number(item, "radius", 0.1)?, |r| r.radius);
        regions.push(item.get("region").and_then(Value::as_str).map(str::to_owned));
        views.push(crate::conform_warp::View {
            camera: traced.camera,
            radius,
            outline: traced.outline,
            options: crate::contour_deviation::Options {
                grid: 768,
                step: number(item, "step", radius / 150.0)?,
                reach: number(item, "reach", radius * 0.4)?,
                ignore: view_boxes(item, "ignore")?,
                spans: Vec::new(),
                landmarks: Vec::new(),
                landmark_reach: radius * 0.12,
                vertex_reach: radius / 40.0,
                scale,
                unit: "mm".into(),
            },
        });
    }
    let mut pins = Vec::new();
    for p in command.get("pins").and_then(Value::as_array).map_or(&[][..], |a| a) {
        only(p, &["vertex", "view", "pixel", "landmark"])?;
        let vertex = u64::from(count(p, "vertex", 0)?);
        let view = usize::try_from(count(p, "view", 0)?).unwrap_or(0);
        let name = regions.get(view).and_then(Option::as_ref).ok_or_else(|| format!("pin view {view} has no region: pins need a view with a region"))?;
        let region = mesh.regions.get(name).ok_or_else(|| format!("no region {name}"))?;
        let reference = region.reference.as_deref().ok_or_else(|| format!("region {name} has no reference image"))?;
        let dims = crate::trace::image_size(reference)?;
        let pixel = if let Some(l) = p.get("landmark").and_then(Value::as_str) {
            *region.landmarks.get(l).ok_or_else(|| format!("region {name} has no landmark {l}"))?
        } else {
            let n: Vec<f64> = p.get("pixel").and_then(Value::as_array).map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect());
            let [x, y] = n[..] else { return Err("a pin needs a landmark name or a pixel [x, y]".into()) };
            [x, y]
        };
        pins.push(crate::conform_warp::Pin { vertex, view, target: crate::trace::pixel_to_view(region, dims, pixel) });
    }
    let mut locked: std::collections::BTreeSet<u64> = if command.get("locked").is_some() { ids(command, "locked")?.into_iter().collect() } else { std::collections::BTreeSet::new() };
    if let Some(name) = command.get("locked_part").and_then(Value::as_str) {
        locked.extend(mesh.parts.get(name).ok_or_else(|| format!("no part {name}"))?.vertices.iter().copied());
    }
    let radius = views.iter().map(|v| v.radius).fold(0.0, f64::max);
    let params = crate::conform_warp::Params {
        rounds: usize::try_from(count(command, "rounds", 6)?).unwrap_or(6).min(40),
        strength: number(command, "strength", 0.8)?,
        tolerance: number(command, "tolerance", 0.004)?,
        locked,
        ripple_scope: ripple_box_of(mesh, command)?,
        ripple_tolerance: number(command, "ripple_tolerance", 0.75)?,
        base_window: number(command, "base_window", radius * 0.25)?,
        detail_reach: number(command, "detail_reach", radius * 0.1)?,
        pull: number(command, "pull", 0.05)?,
        detail_pull: number(command, "detail_pull", 1.0)?,
    };
    let report = mesh.conform_warp(&views, &pins, &faces, &params)?;
    Ok(object([
        ("before", round_json(&report.before, scale)),
        ("rounds", array(report.rounds.iter().map(|r| round_json(r, scale)).collect())),
        ("stopped", string(&report.stopped)),
        ("note", string("every in-scope vertex moved by the displacement of least bending energy that pulls the silhouette vertices to the outlines in each view plane and the pins to their targets; locked vertices stayed; each round was scored with outline_deviation, pins, and ring roughness; a round that made the worst view worse was undone")),
    ]))
}

/// `ripple_report`: a multi-scale ripple and banding measure over a scope,
/// worst vertices, and an optional heat png from a region's view.
fn ripple_report_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "part", "all", "scales", "limit", "top", "region", "png", "size", "within", "exclude_intended", "exclude_openings", "exclude_parts"])?;
    let scope: std::collections::BTreeSet<u64> = if command.get("all").and_then(Value::as_bool) == Some(true) {
        mesh.model.vertices.keys().copied().collect()
    } else if let Some(name) = command.get("part").and_then(Value::as_str) {
        mesh.parts.get(name).ok_or_else(|| format!("no part {name}"))?.vertices.clone()
    } else if mesh.selection.vertices.is_empty() {
        return Err("ripple_report needs a scope: select vertices, name a part, or all: true".into());
    } else {
        mesh.selection.vertices.clone()
    };
    let scales: Vec<f64> = if command.get("scales").is_some() { ids_f64(command, "scales")? } else { vec![0.004, 0.008, 0.016, 0.032] };
    let limit = number(command, "limit", 4.0)?;
    let mut scope = scope;
    if let Some(names) = command.get("exclude_parts").and_then(Value::as_array) {
        for name in names {
            let name = name.as_str().ok_or("exclude_parts lists part names")?;
            let part = mesh.parts.get(name).ok_or_else(|| format!("no part {name}"))?;
            scope.retain(|v| !part.vertices.contains(v));
        }
    }
    let mut seeds = std::collections::BTreeSet::new();
    if command.get("exclude_intended").and_then(Value::as_bool) == Some(true) {
        seeds.extend(mesh.feature_zone());
    }
    if command.get("exclude_openings").and_then(Value::as_bool) == Some(true) {
        seeds.extend(mesh.boundary_edges().into_iter().flatten());
    }
    let ripple = mesh.ripple_excluding(&scope, &scales, &seeds);
    let top = usize::try_from(count(command, "top", 6)?).unwrap_or(6);
    let mut worst: Vec<(f64, u64, usize)> = ripple.per_vertex.iter().flat_map(|(v, a)| a.iter().enumerate().map(move |(k, x)| (*x, *v, k))).collect();
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut seen = std::collections::BTreeSet::new();
    let worst: Vec<_> = worst.into_iter().filter(|w| seen.insert(w.1)).take(top).collect();
    let mut written = Value::Null;
    if let Some(path) = command.get("png").and_then(Value::as_str) {
        let name = text(command, "region")?;
        let region = mesh.regions.get(name).ok_or_else(|| format!("no region {name}"))?;
        let camera = crate::shade::Camera { yaw: region.yaw, pitch: region.pitch, center: region.center, extent: region.radius };
        let (right, up, toward) = camera.axes();
        let side_px = usize::try_from(count(command, "size", 1024)?).unwrap_or(1024).clamp(64, 1024);
        let normals = mesh.normals_at(&scope);
        let half = region.radius / 120.0;
        let mut marks: Vec<crate::regions::Mark> = Vec::new();
        for (v, angles) in &ripple.per_vertex {
            let (Some(p), Some(n)) = (mesh.model.vertices.get(v), normals.get(v)) else { continue };
            if crate::vec3::dot(*n, toward) < 0.1 {
                continue;
            }
            let d = crate::vec3::sub(*p, region.center);
            let at = [crate::vec3::dot(d, right), crate::vec3::dot(d, up)];
            let level = (angles.iter().copied().fold(0.0, f64::max) / (2.0 * limit)).clamp(0.0, 1.0);
            let shade = |k: f64| (0..=255_u8).rev().find(|c| f64::from(*c) <= k * 255.0).unwrap_or(0);
            let colour = [shade(level * 2.0), shade((1.0 - level) * 2.0), 0];
            marks.push((vec![[at[0] - half, at[1]], [at[0] + half, at[1]]], false, colour));
            marks.push((vec![[at[0], at[1] - half], [at[0], at[1] + half]], false, colour));
        }
        std::fs::write(path, mesh.focus_png_annotated(&region_focus(region, side_px), &marks, 1, &[])?).map_err(|e| format!("could not write {path}: {e}"))?;
        written = string(path);
    }
    let flagged = |k: usize| ripple.per_vertex.values().filter(|a| a[k] > limit).count();
    let finest = ripple.finest_flagged(limit);
    let banded = ripple.index() > limit;
    Ok(object([
        ("scales", array(ripple.scales.iter().enumerate().map(|(k, s)| object([
            ("scale_mm", float(s.scale * 1000.0)),
            ("mean_deg", float(s.mean)),
            ("p95_deg", float(s.p95)),
            ("max_deg", float(s.max)),
            ("flagged", size(flagged(k))),
            ("scored", size(s.scored)),
            ("worst_at", s.worst.map_or(Value::Null, |(_, p)| array(p.iter().map(|c| float(*c)).collect()))),
        ])).collect())),
        ("index_deg", float(ripple.index())),
        ("finest_flagged_scale_mm", finest.map_or(Value::Null, |d| float(d * 1000.0))),
        ("limit_deg", float(limit)),
        ("banded", Value::Bool(banded)),
        ("worst", array(worst.iter().map(|(deg, v, k)| object([("vertex", id(*v)), ("deg", float(*deg)), ("scale_mm", float(scales[*k] * 1000.0))])).collect())),
        ("vertices", size(scope.len())),
        ("png", written),
        ("note", string("angle between each vertex normal and the mean normal of the scope's vertices within each scale, in degrees: large at the wavelength of a ripple or band; roughness (one ring) misses ripples spread over several rings")),
    ]))
}

fn ids_f64(command: &Value, key: &str) -> Result<Vec<f64>, String> {
    command.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_f64).collect()).filter(|v: &Vec<f64>| !v.is_empty()).ok_or_else(|| format!("{key} is a list of numbers"))
}

/// `outline_extract`: the silhouette of the subject in a reference image
/// (`path`, or a `region`'s reference) as an outline in the image's own
/// pixels, for `outline_fit`, `outline_deviation` and `select` by outline.
/// What is left out on purpose (`crop`, `erase`) is echoed back; `add` forces
/// boxes in, `seed` picks the piece under a pixel.
fn outline_extract_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "path", "region", "threshold", "blur", "open", "simplify", "seed", "crop", "erase", "add"])?;
    let path = match (command.get("path").and_then(Value::as_str), command.get("region").and_then(Value::as_str)) {
        (Some(p), _) => p.to_owned(),
        (None, Some(r)) => mesh.regions.get(r).ok_or_else(|| format!("no region {r}"))?.reference.clone().ok_or_else(|| format!("region {r} has no reference image"))?,
        _ => return Err("outline_extract needs a path or a region with a reference".into()),
    };
    let image = genos_load::decode_image(&std::fs::read(&path).map_err(|e| format!("could not read {path}: {e}"))?).map_err(|e| format!("{path}: {e:?}"))?;
    let (cols, rows) = (usize::try_from(image.width).unwrap_or(0), usize::try_from(image.height).unwrap_or(0));
    let mut lum = Vec::with_capacity(cols * rows);
    for y in 0..image.height {
        for x in 0..image.width {
            let [r, g, b, _] = image.pixel(x, y).unwrap_or([0; 4]);
            lum.push(0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b));
        }
    }
    let seed = command.get("seed").map(|v| pixel_numbers(v, "seed [x, y]", 2)).transpose()?.map(|n| [n[0], n[1]]);
    let crop = command.get("crop").map(|v| pixel_numbers(v, "crop [x0, y0, x1, y1]", 4)).transpose()?.map(|n| [n[0], n[1], n[2], n[3]]);
    let params = crate::silhouette::Params {
        threshold: number(command, "threshold", 25.0)?,
        blur: usize::try_from(count(command, "blur", 2)?).unwrap_or(2),
        open: usize::try_from(count(command, "open", 3)?).unwrap_or(3),
        simplify: number(command, "simplify", 3.0)?,
        seed,
        crop,
        erase: pixel_boxes(command, "erase")?,
        add: pixel_boxes(command, "add")?,
    };
    let found = crate::silhouette::extract(&lum, cols, rows, &params)?;
    let boxes = |list: &[[usize; 4]]| array(list.iter().map(|b| array(b.iter().map(|v| size(*v)).collect())).collect());
    Ok(object([
        ("points", array(found.points.iter().map(|p| array(vec![float(p[0]), float(p[1])])).collect())),
        ("count", size(found.points.len())),
        ("area_px", size(found.area)),
        ("bbox", array(found.bbox.iter().map(|v| size(*v)).collect())),
        ("background", float(found.background)),
        ("image", array(vec![size(cols), size(rows)])),
        ("crop", params.crop.map_or(Value::Null, |c| array(c.iter().map(|v| size(*v)).collect()))),
        ("erase", boxes(&params.erase)),
        ("add", boxes(&params.add)),
        ("note", string("points are in the image's own pixels, ready for outline_fit, outline_deviation and select by outline; crop, erase and add are the only parts left out or forced in")),
    ]))
}

/// A list of `[min right, min up, max right, max up]` boxes under `key`.
fn view_boxes(command: &Value, key: &str) -> Result<Vec<[f64; 4]>, String> {
    let Some(list) = command.get(key) else { return Ok(Vec::new()) };
    list.as_array()
        .ok_or_else(|| format!("{key} is a list of [min right, min up, max right, max up] boxes"))?
        .iter()
        .map(|b| match b.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).as_deref() {
            Some(&[a, b, c, d]) => Ok([a, b, c, d]),
            _ => Err(format!("each {key} box is [min right, min up, max right, max up]")),
        })
        .collect()
}

/// `outline_deviation`: the signed distance from the reference outline to
/// the mesh silhouette along the whole contour, in named spans, so the reply
/// says which part of the mesh is off and which way. Overlap is a second
/// number only: it is not a form gate.
#[expect(clippy::too_many_lines, reason = "one command: options in, report and overlay out")]
fn outline_deviation_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(
        command,
        &[
            "command", "region", "outline", "mirror", "part", "visible", "all", "radius", "grid", "step", "reach", "ignore", "spans", "tolerance", "top",
            "vertices", "vertex_reach", "landmarks", "landmark_reach", "unit", "unit_scale", "png", "size", "yaw", "pitch", "center",
        ],
    )?;
    let traced = traced_points(mesh, command)?;
    let region = command.get("region").and_then(Value::as_str).and_then(|n| mesh.regions.get(n));
    let radius = region.map_or(number(command, "radius", 0.1)?, |r| r.radius);
    let mut faces = if command.get("all").and_then(Value::as_bool) == Some(true) { mesh.model.faces.keys().copied().collect() } else { fit_faces(mesh, command)? };
    if command.get("visible").and_then(Value::as_bool) == Some(true) {
        faces = mesh.visible_faces(&traced.camera, &faces);
    }
    let (right, up, _) = traced.camera.axes();
    let mut spans = Vec::new();
    for item in command.get("spans").and_then(Value::as_array).map_or(&[][..], |a| a) {
        let name = item.get("name").and_then(Value::as_str).ok_or("each span needs a name")?;
        let boxed = if let Some(b) = item.get("box") {
            view_boxes(&object([("b", array(vec![b.clone()]))]), "b")?.first().copied().ok_or("a span box is [min right, min up, max right, max up]")?
        } else if let Some(r) = item.get("region").and_then(Value::as_str) {
            let r = mesh.regions.get(r).ok_or_else(|| format!("no region {r}"))?;
            let d = crate::vec3::sub(r.center, traced.camera.center);
            let c = [crate::vec3::dot(d, right), crate::vec3::dot(d, up)];
            [c[0] - r.radius, c[1] - r.radius, c[0] + r.radius, c[1] + r.radius]
        } else {
            return Err(format!("span {name} needs a box or a region"));
        };
        spans.push((name.to_owned(), boxed));
    }
    // Landmarks named on the region's reference name the spans, unless told not to.
    let mut landmarks: Vec<(String, [f64; 2])> = Vec::new();
    if command.get("landmarks").and_then(Value::as_bool) != Some(false) {
        if let Some((r, path)) = region.and_then(|r| r.reference.as_deref().map(|p| (r, p))) {
            if !r.landmarks.is_empty() {
                let dims = crate::trace::image_size(path)?;
                landmarks = r.landmarks.iter().map(|(n, p)| (n.clone(), crate::trace::pixel_to_view(r, dims, *p))).collect();
            }
        }
    }
    let grid = usize::try_from(count(command, "grid", 768)?).unwrap_or(768);
    let scale = number(command, "unit_scale", 1000.0)?;
    let options = crate::contour_deviation::Options {
        grid,
        step: number(command, "step", radius / 150.0)?,
        reach: number(command, "reach", radius * 0.4)?,
        ignore: view_boxes(command, "ignore")?,
        spans,
        landmarks,
        landmark_reach: number(command, "landmark_reach", radius * 0.12)?,
        vertex_reach: number(command, "vertex_reach", radius / 40.0)?,
        scale,
        unit: command.get("unit").and_then(Value::as_str).unwrap_or("mm").to_owned(),
    };
    let report = mesh.contour_deviation(&traced.camera, radius, &traced.outline, &faces, &options)?;
    let tolerance = number(command, "tolerance", 0.0)?;
    let pass = if tolerance > 0.0 { Value::Bool(report.p95 <= tolerance && report.max <= tolerance * 2.0) } else { Value::Null };
    let top = usize::try_from(count(command, "top", 8)?).unwrap_or(8);
    let with_vertices = command.get("vertices").and_then(Value::as_bool) == Some(true);
    let id = |v: u64| size(usize::try_from(v).unwrap_or(0));
    let span_json = |s: &crate::contour_deviation::SpanReport, rank: usize| {
        let mut fields = vec![
            ("rank", size(rank + 1)),
            ("span", string(&s.name)),
            ("says", string(&s.says)),
            ("worst", float(s.worst * scale)),
            ("mean", float(s.mean * scale)),
            ("samples", size(s.samples)),
            ("arc", float(s.arc * scale)),
            ("centre", array(vec![float(s.centre[0] * scale), float(s.centre[1] * scale)])),
            ("worst_at", array(vec![float(s.worst_at[0] * scale), float(s.worst_at[1] * scale)])),
            ("anchor", array(vec![float(s.anchor[0] * scale), float(s.anchor[1] * scale)])),
            ("extent", array(s.extent.iter().map(|v| float(*v * scale)).collect())),
            ("capped", size(s.capped)),
            ("vertex_count", size(s.vertices.len())),
        ];
        if with_vertices {
            fields.push(("vertices", array(s.vertices.iter().take(400).map(|v| id(*v)).collect())));
        }
        genos_json::Value::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
    };
    let mut written = Value::Null;
    if let Some(path) = command.get("png").and_then(Value::as_str) {
        let region = region.ok_or("png needs a region")?;
        let side_px = usize::try_from(count(command, "size", 1024)?).unwrap_or(1024).clamp(64, 1024);
        let spec = region_focus(region, side_px);
        let scale_px = if side_px >= 900 { 3 } else { 2 };
        let full = tolerance.max(options.reach / 12.0) * 3.0;
        let mut lines: Vec<crate::regions::Mark> = Vec::new();
        for pair in report.samples.windows(2) {
            let (Some(d), Some(_)) = (pair[0].deviation, pair[1].deviation) else { continue };
            let heat = (d.abs() / full).clamp(0.0, 1.0);
            let fade = |k: f64| (0..=255_u8).rev().find(|v| f64::from(*v) <= k * 255.0).unwrap_or(0);
            let colour = if d.abs() <= tolerance.max(options.reach / 60.0) {
                [0, 200, 60]
            } else if d >= 0.0 {
                [255, fade(0.85 * (1.0 - heat)), 0]
            } else {
                [fade(0.6 * (1.0 - heat)), fade(0.85 * (1.0 - heat)), 255]
            };
            lines.push((vec![pair[0].point, pair[1].point], false, colour));
        }
        let edge = |s: &crate::contour_deviation::Sample| s.deviation.filter(|_| !s.capped).map(|t| [s.point[0] + s.normal[0] * t, s.point[1] + s.normal[1] * t]);
        let mut edge_lines: Vec<crate::regions::Mark> = Vec::new();
        for pair in report.samples.windows(2) {
            if let (Some(a), Some(b)) = (edge(&pair[0]), edge(&pair[1])) {
                edge_lines.push((vec![a, b], false, [255, 255, 255]));
            }
        }
        // An arrow from where the mesh edge is to where the reference is: the
        // way the mesh must move. With no mesh edge in reach it points in from
        // the outline.
        let mut arrows: Vec<crate::regions::Mark> = Vec::new();
        let mut labels: Vec<crate::regions::Label> = Vec::new();
        let view_per_px = 2.0 * radius / f64::from(u32::try_from(side_px).unwrap_or(1));
        let mut placed: Vec<[f64; 4]> = Vec::new();
        let width_view = |text: &str| {
            let [w, _] = crate::bitmap_font::text_size(text, scale_px);
            f64::from(u32::try_from(w).unwrap_or(0)) / f64::from(u32::try_from(side_px).unwrap_or(1)) * 2.0 * radius
        };
        for (k, s) in report.spans.iter().take(top.min(9)).enumerate() {
            let capped = s.capped > 0 && s.worst.abs() >= options.reach * 0.999;
            let tip = s.anchor;
            let tail = if capped {
                let away = if s.worst < 0.0 { -1.0 } else { 1.0 };
                [tip[0] + s.anchor_normal[0] * away * radius * 0.2, tip[1] + s.anchor_normal[1] * away * radius * 0.2]
            } else {
                s.worst_at
            };
            let shaft = [tip[0] - tail[0], tip[1] - tail[1]];
            let len = shaft[0].hypot(shaft[1]).max(1e-9);
            let (ux, uy) = (shaft[0] / len, shaft[1] / len);
            let head = (len * 0.35).clamp(radius * 0.02, radius * 0.05);
            let rot = |a: f64| [tip[0] - head * (ux * a.cos() - uy * a.sin()), tip[1] - head * (ux * a.sin() + uy * a.cos())];
            arrows.push((vec![tail, tip], false, [255, 230, 0]));
            arrows.push((vec![rot(0.5), tip, rot(-0.5)], false, [255, 230, 0]));
            let value = if capped { format!(">{:.0}", options.reach * scale) } else { format!("{:+.0}", s.worst * scale) };
            let text = format!("{} {} {value}", k + 1, s.name);
            let out = [s.anchor_normal[0] * radius * 0.06, s.anchor_normal[1] * radius * 0.06];
            let mut at = [tip[0] + out[0], tip[1] + out[1]];
            if s.anchor_normal[0] < 0.0 {
                at[0] -= width_view(&text);
            }
            // Keep labels from sitting on one another: move a label along the
            // height until it is clear of those placed before it, and join it to
            // its anchor with a thin line so it still points at its own arc.
            let (w, h) = (width_view(&text), view_per_px * 7.0 * f64::from(u32::try_from(scale_px).unwrap_or(2)));
            let gap = h * 0.9;
            let mut tries: u32 = 0;
            while tries < 40 && placed.iter().any(|p: &[f64; 4]| at[0] < p[2] && at[0] + w > p[0] && at[1] - h < p[3] && at[1] > p[1]) {
                tries += 1;
                let sign = if tries.is_multiple_of(2) { 1.0 } else { -1.0 };
                at[1] += sign * (h + gap) * f64::from(tries.div_ceil(2));
            }
            // Keep the label on the panel.
            at[1] = at[1].clamp(-radius + h * 1.2, radius - h * 0.2);
            at[0] = at[0].clamp(-radius + view_per_px * 4.0, (radius - w - view_per_px * 4.0).max(-radius));
            placed.push([at[0], at[1] - h, at[0] + w, at[1]]);
            arrows.push((vec![tip, [at[0] + if s.anchor_normal[0] < 0.0 { w } else { 0.0 }, at[1] - h * 0.5]], false, [255, 230, 0]));
            labels.push(crate::regions::Label { text, at, colour: [255, 230, 0], scale: scale_px });
        }
        let mut all = lines;
        all.extend(edge_lines);
        all.extend(arrows);
        std::fs::write(path, mesh.focus_png_annotated(&spec, &all, 1, &labels)?).map_err(|e| format!("could not write {path}: {e}"))?;
        written = string(path);
    }
    let fit = mesh.outline_fit(&traced.camera, radius, &traced.outline, &faces, grid.min(1024))?;
    Ok(object([
        ("p95", float(report.p95 * scale)),
        ("max", float(report.max * scale)),
        ("mean_abs", float(report.mean_abs * scale)),
        ("unit", string(&options.unit)),
        ("tolerance", if tolerance > 0.0 { float(tolerance * scale) } else { Value::Null }),
        ("pass", pass),
        ("scored_samples", size(report.scored)),
        ("ignored_samples", size(report.ignored)),
        ("scored_arc", float((report.arc_total - report.arc_ignored) * scale)),
        ("ignored_arc", float(report.arc_ignored * scale)),
        ("ignore", array(options.ignore.iter().map(|b| array(b.iter().map(|v| float(*v)).collect())).collect())),
        ("worst_spans", array(report.spans.iter().take(top).enumerate().map(|(k, s)| span_json(s, k)).collect())),
        ("spans", size(report.spans.len())),
        ("iou_secondary", float(fit.iou)),
        ("note", string("iou_secondary is overlap only and is not a form gate: a smooth blob can overlap well while a nose, brow or chin is missing; read worst_spans")),
        ("png", written),
    ]))
}

/// `pole_report`: poles near the border of the selected faces (or a part),
/// and whether the rings stepped out and in from the border keep its shape.
fn pole_report_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "region", "part", "rings", "reach", "limit", "border", "outline", "mirror", "yaw", "pitch", "center", "png", "size"])?;
    let faces = fit_faces(mesh, command)?;
    let rings = usize::try_from(count(command, "rings", 4)?).unwrap_or(4).min(20);
    let reference = match command.get("border").and_then(Value::as_str).unwrap_or("selection") {
        "selection" if command.get("outline").is_none() => crate::poles::Border::Selection,
        "selection" | "outline" => {
            if command.get("outline").is_none() {
                return Err("border outline needs an outline: the feature's border in the region reference's pixels (with region), or view offsets (with yaw, pitch, center)".into());
            }
            let traced = traced_points(mesh, command)?;
            crate::poles::Border::Outline { camera: traced.camera, points: traced.outline }
        }
        "features" => crate::poles::Border::Edges(mesh.feature_lines.iter().copied().collect()),
        other => return Err(format!("border is selection, features or outline, not {other}")),
    };
    let report = mesh.pole_report(&faces, rings, number(command, "reach", 6.0)?, &reference)?;
    let mut written = Value::Null;
    if let Some(path) = command.get("png").and_then(Value::as_str) {
        let name = text(command, "region")?;
        let region = mesh.regions.get(name).ok_or_else(|| format!("no region {name}"))?;
        let camera = crate::shade::Camera { yaw: region.yaw, pitch: region.pitch, center: region.center, extent: region.radius };
        let spec = region_focus(region, usize::try_from(count(command, "size", 600)?).unwrap_or(600));
        std::fs::write(path, mesh.focus_png_marked(&spec, &mesh.pole_marks(&camera, &report))?).map_err(|e| format!("could not write {path}: {e}"))?;
        written = string(path);
    }
    let id = |v: u64| size(usize::try_from(v).unwrap_or(0));
    let limit = usize::try_from(count(command, "limit", 40)?).unwrap_or(40);
    let poles = report.poles.iter().take(limit).map(|p| {
        object([
            ("vertex", id(p.vertex)),
            ("position", array(p.position.iter().map(|c| float(*c)).collect())),
            ("valence", size(p.valence)),
            ("border_distance", float(p.border_distance)),
            ("on_border", Value::Bool(p.on_border)),
            ("inside", Value::Bool(p.inside)),
        ])
    });
    let rings_out = report.rings.iter().map(|r| {
        object([
            ("step", float(f64::from(i32::try_from(r.step).unwrap_or(0)))),
            ("loops", size(r.loops)),
            ("edges", size(r.edges.len())),
            ("pinched", size(r.pinched)),
            ("poles_on", array(r.poles_on.iter().map(|v| id(*v)).collect())),
        ])
    });
    Ok(object([
        ("border_edges", size(report.border.len())),
        ("border_loops", size(report.border_loops)),
        ("mean_edge", float(report.mean_edge)),
        ("poles_on_border", size(report.poles.iter().filter(|p| p.on_border).count())),
        ("poles_in_reach", size(report.poles.len())),
        ("poles", array(poles.collect())),
        ("rings", array(rings_out.collect())),
        ("non_quads", size(report.non_quads)),
        ("circles", Value::Bool(report.circles)),
        ("png", written),
    ]))
}

/// A focus of `region` itself, isolated, beside its reference, `size` wide.
fn region_focus(region: &crate::regions::Region, size: usize) -> crate::regions::Focus {
    crate::regions::Focus {
        center: region.center,
        radius: region.radius,
        yaw: region.yaw,
        pitch: region.pitch,
        size: size.clamp(64, 1024),
        isolate: true,
        reference: region.reference.clone(),
        crop: region.crop,
    }
}

/// Snap a rough outline picked on a region's reference to the strongest
/// edges in the picture. Points in, points out, in the image's own pixels,
/// so the result goes straight into `outline_trace`, `outline_patch`,
/// `outline_fit` or `select by outline`.
fn outline_snap_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "region", "points", "search", "closed", "png", "size"])?;
    let name = text(command, "region")?;
    let region = mesh.regions.get(name).ok_or_else(|| format!("no region {name}"))?;
    let path = region.reference.as_deref().ok_or_else(|| format!("region {name} has no reference image"))?;
    let image = genos_load::decode_image(&std::fs::read(path).map_err(|e| format!("could not read {path}: {e}"))?).map_err(|e| format!("{path}: {e:?}"))?;
    let rough = view_points(command, "points")?;
    let closed = command.get("closed").and_then(Value::as_bool) == Some(true);
    let snapped = crate::edge_snap::snap_to_edges(&image, &rough, number(command, "search", 12.0)?, closed)?;
    let mut written = Value::Null;
    if let Some(file) = command.get("png").and_then(Value::as_str) {
        let size = [f64::from(image.width), f64::from(image.height)];
        let view = |pts: Vec<[f64; 2]>| pts.into_iter().map(|p| crate::trace::pixel_to_view(region, size, p)).collect::<Vec<_>>();
        let lines = vec![
            (view(rough.clone()), closed, [255, 220, 40]),
            (view(snapped.iter().map(|s| s.point).collect()), closed, [255, 40, 40]),
        ];
        let spec = region_focus(region, usize::try_from(count(command, "size", 600)?).unwrap_or(600));
        std::fs::write(file, mesh.focus_png_marked(&spec, &lines)?).map_err(|e| format!("could not write {file}: {e}"))?;
        written = string(file);
    }
    let pair = |p: [f64; 2]| array(vec![float(p[0]), float(p[1])]);
    Ok(object([
        ("points", array(snapped.iter().map(|s| pair(s.point)).collect())),
        ("shifts", array(snapped.iter().map(|s| float(s.shift)).collect())),
        ("strengths", array(snapped.iter().map(|s| float(s.strength)).collect())),
        ("snapped", size(snapped.iter().filter(|s| s.strength > 0.0).count())),
        ("png", written),
    ]))
}

fn outline_trace_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "region", "outline", "parting", "mirror", "png", "size", "yaw", "pitch", "center"])?;
    let traced = traced_points(mesh, command)?;
    let pairs = |pts: &[[f64; 2]]| array(pts.iter().map(|p| array(vec![float(p[0]), float(p[1])])).collect());
    let mut written = Value::Null;
    if let Some(path) = command.get("png").and_then(Value::as_str) {
        let name = text(command, "region")?;
        let region = mesh.regions.get(name).ok_or_else(|| format!("no region {name}"))?;
        let spec = region_focus(region, usize::try_from(count(command, "size", 400)?).unwrap_or(400));
        let mut lines = vec![(traced.outline.clone(), true, [255, 40, 40])];
        if let Some(p) = &traced.parting {
            lines.push((p.clone(), false, [255, 40, 40]));
        }
        std::fs::write(path, mesh.focus_png_marked(&spec, &lines)?).map_err(|e| format!("could not write {path}: {e}"))?;
        written = string(path);
    }
    Ok(object([
        ("outline", pairs(&traced.outline)),
        ("parting", traced.parting.as_deref().map_or(Value::Null, pairs)),
        ("yaw", float(traced.camera.yaw)),
        ("pitch", float(traced.camera.pitch)),
        ("center", array(traced.camera.center.iter().map(|c| float(*c)).collect())),
        ("png", written),
    ]))
}

fn outline_patch_command(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(
        command,
        &["command", "outline", "parting", "parting_depth", "open", "yaw", "pitch", "center", "rings", "bulge", "depth", "region", "mirror", "taper", "opposite"],
    )?;
    let opposite = command.get("opposite").and_then(Value::as_bool) == Some(true);
    let traced = traced_points(mesh, command)?;
    let outline = traced.outline;
    let inner = if let Some(line) = traced.parting {
        crate::Inner::Parting { line, depth: number(command, "parting_depth", 0.0)? }
    } else if let Some(f) = command.get("open").and_then(Value::as_f64) {
        crate::Inner::Open(f)
    } else {
        crate::Inner::Centre
    };
    let bulge = match command.get("bulge") {
        None => [0.1, 0.1],
        Some(v) => {
            if let Some(&[u, l]) = v.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).as_deref() {
                [u, l]
            } else {
                let b = v.as_f64().ok_or("bulge is a number or [upper, lower]")?;
                [b, b]
            }
        }
    };
    let xs: Vec<f64> = outline.iter().map(|p| p[0]).collect();
    let width = xs.iter().copied().fold(f64::MIN, f64::max) - xs.iter().copied().fold(f64::MAX, f64::min);
    let patch = crate::OutlinePatch {
        camera: traced.camera,
        outline,
        inner,
        rings: usize::try_from(count(command, "rings", 4)?).unwrap_or(4),
        bulge,
        depth: number(command, "depth", width * 0.5)?,
        taper: command.get("taper").and_then(Value::as_bool) != Some(false),
    };
    let mut change = mesh.outline_patch(&patch)?;
    if opposite {
        // The same patch across the x = 0 symmetry plane: the mirror image
        // of a view is the view from the mirrored yaw, with right flipped,
        // traced the other way round so the faces still point out.
        let flip = |pts: &[[f64; 2]]| pts.iter().take(1).chain(pts.iter().skip(1).rev()).map(|p| [-p[0], p[1]]).collect::<Vec<_>>();
        let flip_line = |pts: &[[f64; 2]]| pts.iter().map(|p| [-p[0], p[1]]).collect::<Vec<_>>();
        let mirrored = crate::OutlinePatch {
            camera: crate::shade::Camera {
                yaw: -patch.camera.yaw,
                pitch: patch.camera.pitch,
                center: [-patch.camera.center[0], patch.camera.center[1], patch.camera.center[2]],
                extent: patch.camera.extent,
            },
            outline: flip(&patch.outline),
            inner: match &patch.inner {
                crate::Inner::Parting { line, depth } => crate::Inner::Parting { line: flip_line(line), depth: *depth },
                other @ (crate::Inner::Centre | crate::Inner::Open(_)) => other.clone(),
            },
            ..patch.clone()
        };
        let other = mesh.outline_patch(&mirrored)?;
        change.added_faces.extend(other.added_faces);
        change.removed_faces.extend(other.removed_faces);
        change.added_vertices.extend(other.added_vertices);
        change.removed_vertices.extend(other.removed_vertices);
    }
    Ok(object([
        ("added_faces", size(change.added_faces.len())),
        ("removed_faces", size(change.removed_faces.len())),
        ("added_vertices", size(change.added_vertices.len())),
    ]))
}

fn surface_quality_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(
        command,
        &[
            "command",
            "profile",
            "rough_degrees",
            "p95_degrees",
            "max_ridges",
            "max_crescents",
            "max_bumps",
            "lines_allowed",
            "band_p95_degrees",
            "max_bands",
            "band_scale",
            "heat",
            "part",
            "selection",
            "ball",
            "exclude",
            "skip_masked", "exclude_intended",
            "scale",
            "filter",
            "png",
            "yaw",
            "pitch",
            "center",
            "extent",
            "size",
        ],
    )?;
    let mut profile = crate::surface_quality::Profile::named(
        command
            .get("profile")
            .and_then(Value::as_str)
            .unwrap_or("organic"),
    )?;
    profile.rough_degrees = number(command, "rough_degrees", profile.rough_degrees)?;
    profile.p95_degrees = number(command, "p95_degrees", profile.p95_degrees)?;
    profile.band_p95_degrees = number(command, "band_p95_degrees", profile.band_p95_degrees)?;
    for (key, slot) in [
        ("max_ridges", &mut profile.max_ridges),
        ("max_crescents", &mut profile.max_crescents),
        ("max_bumps", &mut profile.max_bumps),
        ("max_bands", &mut profile.max_bands),
    ] {
        if let Some(n) = command.get(key).and_then(Value::as_u64) {
            *slot = usize::try_from(n).unwrap_or(usize::MAX);
        }
    }
    if let Some(b) = command.get("lines_allowed").and_then(Value::as_bool) {
        profile.lines_allowed = b;
    }
    let mut scope = crate::surface_quality::Scope {
        only: match command.get("part").and_then(Value::as_str) {
            Some(name) => Some(mesh.part_vertices(name, true)?),
            None => None,
        },
        skip_masked: command.get("skip_masked").and_then(Value::as_bool) == Some(true),
        scale: number(command, "scale", 0.0)?,
        band_scale: number(command, "band_scale", 0.0)?,
        laplacian: match command.get("filter").and_then(Value::as_str) {
            None | Some("taubin") => false,
            Some("laplacian") => true,
            Some(other) => return Err(format!("filter is taubin or laplacian, not {other}")),
        },
        ..crate::surface_quality::Scope::default()
    };
    scope.only = quality_region(mesh, command, scope.only)?;
    scope.without.extend(if command.get("exclude_intended").and_then(Value::as_bool) == Some(true) { mesh.feature_zone() } else { std::collections::BTreeSet::new() });
    if let Some(list) = command.get("exclude") {
        for name in list.as_array().ok_or("exclude is a list of part names")? {
            let name = name.as_str().ok_or("exclude is a list of part names")?;
            scope.without.extend(mesh.part_vertices(name, true)?);
        }
    }
    let r = mesh.surface_quality(&profile, &scope);
    quality_heat(mesh, command, &profile, &scope)?;
    Ok(object([
        ("profile", string(r.profile.name.clone())),
        ("pass", genos_json::bool(r.pass)),
        ("scale", float(scope.scale)),
        ("measured", size(r.measured)),
        ("mean_degrees", float(r.mean_degrees)),
        ("p95_degrees", float(r.p95_degrees)),
        ("max_degrees", float(r.max_degrees)),
        ("rough", size(r.rough)),
        ("ridges", size(r.ridges)),
        ("crescents", size(r.crescents)),
        ("bumps", size(r.bumps)),
        ("band_scale", float(r.band_scale)),
        ("band_p95_degrees", float(r.band_p95_degrees)),
        ("band_max_degrees", float(r.band_max_degrees)),
        ("bands", size(r.bands)),
        ("thresholds", thresholds(&r.profile)),
        (
            "faults",
            fault_values(&r.faults),
        ),
    ]))
}

/// A pair from a number or `[start, end]` under `key`, if given.
fn pair_of(command: &Value, key: &str) -> Result<Option<[f64; 2]>, String> {
    match command.get(key) {
        None => Ok(None),
        Some(Value::Array(pair)) => {
            let n: Vec<f64> = pair.iter().filter_map(Value::as_f64).collect();
            let [start, end] = n[..] else {
                return Err(format!("{key} is a number or [start, end]"));
            };
            Ok(Some([start, end]))
        }
        Some(_) => {
            let one = number(command, key, 0.0)?;
            Ok(Some([one, one]))
        }
    }
}

/// A stroke's per-dab strength: `strength` as given, or `height` (the
/// world distance a draw or inflate stroke raises its centre line, at any
/// spacing) divided by how much the dabs build up.
fn stroke_strength(
    command: &Value,
    kind: crate::deform_ops::Brush,
    spacing: f64,
) -> Result<[f64; 2], String> {
    let strength = pair_of(command, "strength")?;
    let Some(height) = pair_of(command, "height")? else {
        return Ok(strength.unwrap_or([0.0, 0.0]));
    };
    if strength.is_some() {
        return Err("give strength or height, not both".into());
    }
    if !matches!(
        kind,
        crate::deform_ops::Brush::Draw | crate::deform_ops::Brush::Inflate
    ) {
        return Err("height is for draw and inflate strokes; others take strength".into());
    }
    let per = crate::multires::build_up(spacing, &tip_of(command)?);
    Ok([height[0] / per, height[1] / per])
}

/// The paint mask commands; each replies with the mask's count and mean.
fn mask_command(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Value, String> {
    let mut touched = 0;
    match name {
        "mask_paint" => {
            only(
                command,
                &[
                    "command", "center", "radius", "value", "strength", "falloff", "curve",
                    "feather",
                ],
            )?;
            touched = mesh.mask_paint(
                vec3(command, "center", [0.0; 3])?,
                number(command, "radius", 0.0)?,
                number(command, "value", 1.0)?,
                number(command, "strength", 1.0)?,
                &tip_of(command)?,
            )?;
        }
        "mask_selection" => {
            only(command, &["command", "value"])?;
            touched = mesh.mask_selection(number(command, "value", 1.0)?)?;
        }
        "mask_invert" => {
            only(command, &["command"])?;
            mesh.mask_invert();
        }
        "mask_blur" => {
            only(command, &["command", "repeat"])?;
            mesh.mask_blur(count(command, "repeat", 1)?)?;
        }
        "mask_clear" => {
            only(command, &["command"])?;
            mesh.mask.clear();
        }
        _ => only(command, &["command"])?,
    }
    let (masked, mean) = mesh.mask_info();
    Ok(object([
        ("touched", size(touched)),
        ("masked", size(masked)),
        ("mean", float(mean)),
    ]))
}

/// Parts a brush must leave alone: `lock` (a list of part names) and
/// `only` (one part: everything else is held). Held vertices are masked
/// for the one command, then the mask is put back as it was.
struct Lock {
    held: std::collections::BTreeSet<u64>,
    keep: Option<std::collections::BTreeSet<u64>>,
}

impl Lock {
    fn of(mesh: &Mesh, command: &Value) -> Result<Self, String> {
        let mut held = std::collections::BTreeSet::new();
        if let Some(list) = command.get("lock") {
            for name in list.as_array().ok_or("lock is a list of part names")? {
                let name = name.as_str().ok_or("lock is a list of part names")?;
                held.extend(mesh.part_vertices(name, true)?);
            }
        }
        let keep = match command.get("only").and_then(Value::as_str) {
            Some(name) => Some(mesh.part_vertices(name, true)?),
            None => None,
        };
        Ok(Self { held, keep })
    }

    fn during<T>(
        &self,
        mesh: &mut Mesh,
        edit: impl FnOnce(&mut Mesh) -> Result<T, String>,
    ) -> Result<T, String> {
        if self.held.is_empty() && self.keep.is_none() {
            return edit(mesh);
        }
        let saved = mesh.mask.clone();
        let ids: Vec<u64> = mesh.model.vertices.keys().copied().collect();
        for v in ids {
            let out = self.keep.as_ref().is_some_and(|k| !k.contains(&v));
            if out || self.held.contains(&v) {
                mesh.mask.insert(v, 1.0);
            }
        }
        let result = edit(mesh);
        mesh.mask = saved;
        result
    }
}

/// A brush tip from `falloff` (with `curve` for custom) and `feather`.
fn tip_of(command: &Value) -> Result<crate::tip::Tip, String> {
    let curve: Option<Vec<f64>> = match command.get("curve") {
        None => None,
        Some(Value::Array(items)) => Some(
            items
                .iter()
                .map(Value::as_f64)
                .collect::<Option<Vec<f64>>>()
                .ok_or("curve is a list of weights")?,
        ),
        Some(_) => return Err("curve is a list of weights".into()),
    };
    let falloff = match command.get("falloff").and_then(Value::as_str) {
        Some(name) => crate::tip::Falloff::parse(name, curve.as_deref())?,
        None if curve.is_some() => crate::tip::Falloff::parse("custom", curve.as_deref())?,
        None => crate::tip::Falloff::Smooth,
    };
    crate::tip::Tip::new(falloff, number(command, "feather", 1.0)?)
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
            let given = command.get("vertices").is_some() || command.get("faces").is_some();
            let vertices = if command.get("vertices").is_some() {
                ids(command, "vertices")?
            } else if given {
                Vec::new()
            } else {
                mesh.selection.vertices.iter().copied().collect()
            };
            let faces = if command.get("faces").is_some() {
                ids(command, "faces")?
            } else if given {
                Vec::new()
            } else {
                mesh.selection.faces.iter().copied().collect()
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

type Picked = (
    std::collections::BTreeSet<u64>,
    std::collections::BTreeSet<[u64; 2]>,
    std::collections::BTreeSet<u64>,
);

fn text<'a>(command: &'a Value, key: &str) -> Result<&'a str, String> {
    command
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{key} is text"))
}

fn axis_of(command: &Value) -> Result<usize, String> {
    match command.get("axis").and_then(Value::as_str).unwrap_or("x") {
        "x" => Ok(0),
        "y" => Ok(1),
        "z" => Ok(2),
        other => Err(format!("axis is x, y or z, not {other}")),
    }
}

fn pivot_of(command: &Value) -> Result<crate::select::Pivot, String> {
    match command.get("pivot") {
        None => Ok(crate::select::Pivot::Median),
        Some(Value::String(s)) if s == "median" => Ok(crate::select::Pivot::Median),
        Some(Value::String(s)) if s == "bounds" => Ok(crate::select::Pivot::Bounds),
        Some(Value::Array(_)) => Ok(crate::select::Pivot::Point(vec3(
            command, "pivot", [0.0; 3],
        )?)),
        Some(_) => Err("pivot is median, bounds or a point".into()),
    }
}

/// Read `follow`: a strength (0 to 1, or `true` for 1), or an object with
/// `strength`, `min_dot`, `rings` and `exclude` (a saved selection or part
/// name whose vertices neither snap nor serve as targets).
fn follow_of(mesh: &Mesh, command: &Value) -> Result<Option<crate::deform_ops::Follow>, String> {
    let mut follow = crate::deform_ops::Follow::default();
    match command.get("follow") {
        None | Some(Value::Bool(false)) => return Ok(None),
        Some(Value::Bool(true)) => {}
        Some(Value::Number(_)) => follow.strength = number(command, "follow", 1.0)?,
        Some(spec @ Value::Object(_)) => {
            only(spec, &["strength", "min_dot", "rings", "exclude"])?;
            follow.strength = number(spec, "strength", follow.strength)?;
            follow.min_dot = number(spec, "min_dot", follow.min_dot)?;
            follow.rings = usize::try_from(count(spec, "rings", 8)?).unwrap_or(8);
            if let Some(name) = spec.get("exclude").and_then(Value::as_str) {
                follow.exclude = if let Some(saved) = mesh.saved_selections.get(name) {
                    saved.vertices.clone()
                } else {
                    mesh.part_vertices(name, true).map_err(|_| format!("follow exclude {name} is neither a saved selection nor a part"))?
                };
            }
        }
        Some(_) => return Err("follow is a strength, true, or an object".into()),
    }
    Ok(Some(follow))
}

/// Run a selection transform; with `follow`, carry what it moved back onto
/// the surface as it was before, locally and facing the same way.
fn followed(mesh: &mut Mesh, command: &Value, op: impl FnOnce(&mut Mesh) -> Result<(), String>) -> Result<(), String> {
    let follow = follow_of(mesh, command)?;
    let before = follow.as_ref().map(|_| mesh.model.vertices.clone());
    op(mesh)?;
    if let (Some(follow), Some(before)) = (follow, before) {
        mesh.follow_surface(&before.into_iter().collect(), &follow)?;
    }
    Ok(())
}

fn proportional_of(command: &Value) -> Result<Option<crate::select::Proportional>, String> {
    let Some(p) = command.get("proportional") else {
        return Ok(None);
    };
    Ok(Some(crate::select::Proportional {
        radius: number(p, "radius", 0.0)?,
        falloff: crate::select::Falloff::parse(
            p.get("falloff").and_then(Value::as_str).unwrap_or("smooth"),
        )?,
        connected: p.get("connected").and_then(Value::as_bool) != Some(false),
    }))
}

/// The edge a loop or ring starts from: `edge` as two vertex ids, or the
/// edge nearest `center`.
fn loop_edge(mesh: &Mesh, command: &Value) -> Result<[u64; 2], String> {
    if command.get("center").is_some() && command.get("edge").is_none() {
        let center = vec3(command, "center", [0.0; 3])?;
        return mesh.edge_nearest(center).ok_or_else(|| "the mesh has no edges".into());
    }
    let edge = ids(command, "edge")?;
    let [a, b] = edge[..] else {
        return Err("edge is two vertex ids, or give center for the edge nearest it".into());
    };
    Ok([a, b])
}

/// `select by path`: shortest edge paths between two vertex ids, or through
/// waypoints.
fn select_path(mesh: &Mesh, command: &Value) -> Result<Picked, String> {
    let path = if command.get("points").is_some() {
        let outward = command.get("outward").and_then(Value::as_bool) == Some(true);
        let corridor = command.get("corridor").and_then(Value::as_f64);
        let snap = if command.get("snap").is_some() { Some(vec3(command, "snap", [0.0; 3])?) } else { None };
        mesh.path_through_snapped(&point_list(command, "points")?, outward, corridor, snap)?
    } else {
        let from = command.get("from").and_then(Value::as_u64).ok_or("path needs from and to (vertex ids) or points")?;
        let to = command.get("to").and_then(Value::as_u64).ok_or("path needs to, a vertex id")?;
        mesh.shortest_path(from, to)?
    };
    let edges = path.windows(2).map(|w| if w[0] < w[1] { [w[0], w[1]] } else { [w[1], w[0]] }).collect();
    Ok((path.into_iter().collect(), edges, std::collections::BTreeSet::new()))
}

fn select_set(mesh: &Mesh, command: &Value) -> Result<Picked, String> {
    use std::collections::BTreeSet;
    let by = text(command, "by")?;
    let all_vertices = |keep: &dyn Fn(u64) -> bool| -> BTreeSet<u64> {
        mesh.model
            .vertices
            .keys()
            .copied()
            .filter(|v| keep(*v))
            .collect()
    };
    let from_vertices = |v: BTreeSet<u64>| mesh.by_vertex(|id, _| v.contains(&id), false);
    Ok(match by {
        "all" => mesh.by_vertex(|_, _| true, false),
        "none" => (BTreeSet::new(), BTreeSet::new(), BTreeSet::new()),
        "outline" => {
            let traced = traced_points(mesh, command)?;
            let faces = mesh.lasso_faces(&traced.camera, &traced.outline);
            let vertices = faces.iter().filter_map(|f| mesh.model.faces.get(f)).flatten().copied().collect();
            (vertices, BTreeSet::new(), faces)
        }
        "ids" => {
            let list = |k: &str| -> Result<BTreeSet<u64>, String> { if command.get(k).is_some() { Ok(ids(command, k)?.into_iter().collect()) } else { Ok(BTreeSet::new()) } };
            let edges = if command.get("edges").is_some() { edge_pairs(command, "edges")?.into_iter().map(|[a, b]| if a < b { [a, b] } else { [b, a] }).collect() } else { BTreeSet::new() };
            (list("vertices")?, edges, list("faces")?)
        }
        "part" => {
            let descendants = command.get("descendants").and_then(Value::as_bool).unwrap_or(true);
            from_vertices(mesh.part_vertices(text(command, "name")?, descendants)?)
        }
        "object" | "material" => {
            let name = text(command, "name")?;
            let wanted: BTreeSet<u64> = mesh.model.objects.values().filter(|o| o.name == name).flat_map(|o| o.vertices.iter().copied()).collect();
            if wanted.is_empty() {
                return Err(format!("no object named {name}"));
            }
            from_vertices(wanted)
        }
        "box" => {
            let (lo, hi) = (vec3(command, "min", [0.0; 3])?, vec3(command, "max", [0.0; 3])?);
            mesh.by_vertex(|_, p| (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k]), true)
        }
        "sphere" => {
            let c = vec3(command, "center", [0.0; 3])?;
            if command.get("radius").is_some_and(|r| r.as_array().is_some()) {
                // An ellipsoid: radius [rx, ry, rz], each above 0.
                let radii = vec3(command, "radius", [0.0; 3])?;
                if radii.iter().any(|r| !(*r > 0.0 && r.is_finite())) {
                    return Err("each radius is above 0".into());
                }
                mesh.by_vertex(
                    |_, p| (0..3).map(|i| ((p[i] - c[i]) / radii[i]).powi(2)).sum::<f64>() <= 1.0,
                    true,
                )
            } else {
                let r = number(command, "radius", 0.0)?;
                mesh.by_vertex(|_, p| crate::vec3::length(crate::vec3::sub(p, c)) <= r, true)
            }
        }
        "normal" => mesh.by_normal(vec3(command, "direction", [0.0, 1.0, 0.0])?, number(command, "angle", 30.0)?),
        "loop" | "ring" => {
            let [a, b] = loop_edge(mesh, command)?;
            if by == "loop" {
                let max_turn = command.get("max_turn").and_then(Value::as_f64);
                let edges = mesh.edge_loop_turning([a, b], max_turn)?;
                let verts = edges.iter().flat_map(|e| [e[0], e[1]]).collect();
                (verts, edges, BTreeSet::new())
            } else {
                let (edges, faces) = mesh.edge_ring([a, b])?;
                let verts = edges.iter().flat_map(|e| [e[0], e[1]]).collect();
                (verts, edges, faces)
            }
        }
        "uv_island" => {
            let face = command.get("face").and_then(Value::as_u64).ok_or("uv_island needs face")?;
            let faces = mesh.uv_island_of(face)?;
            let verts: BTreeSet<u64> = faces.iter().filter_map(|f| mesh.model.faces.get(f)).flatten().copied().collect();
            let mut picked = from_vertices(verts);
            picked.2 = faces;
            picked
        }
        "bone" => {
            let bone = text(command, "bone")?;
            let least = number(command, "min_weight", 0.5)?;
            from_vertices(all_vertices(&|v| mesh.model.weights.get(&v).is_some_and(|w| w.iter().any(|i| i.bone == bone && i.weight >= least))))
        }
        "boundary" => {
            let edges = mesh.boundary_edges();
            let verts = edges.iter().flat_map(|e| [e[0], e[1]]).collect();
            (verts, edges, BTreeSet::new())
        }
        "non_manifold" => {
            let edges = mesh.non_manifold_edges();
            let verts = edges.iter().flat_map(|e| [e[0], e[1]]).collect();
            (verts, edges, BTreeSet::new())
        }
        "path" => select_path(mesh, command)?,
        "mirror" => from_vertices(mesh.mirrored_vertices(axis_of(command)?, number(command, "tolerance", 1e-4)?)),
        other => return Err(format!("select by all, none, ids, part, object, box, sphere, normal, loop, ring, uv_island, bone, boundary, non_manifold, path or mirror, not {other}")),
    })
}

fn checkpoint_json(mesh: &Mesh) -> Value {
    let opt = |x: Option<f64>| x.map_or(Value::Null, float);
    let name = |x: &Option<String>| x.as_ref().map_or(Value::Null, |n| string(n.as_str()));
    let log = mesh
        .checkpoint_log()
        .into_iter()
        .map(|e| {
            object([
                ("name", string(&e.name)),
                ("parent", name(&e.parent)),
                ("note", string(&e.note)),
                ("score", opt(e.score)),
                ("delta", opt(e.delta)),
            ])
        })
        .collect();
    object([("current", name(&mesh.current_checkpoint)), ("checkpoints", array(log))])
}

fn selection_json(mesh: &Mesh, with_ids: bool) -> Value {
    let i = mesh.inspect_selection();
    let v3 = |p: [f64; 3]| array(p.iter().map(|x| float((x * 1e6).round() / 1e6)).collect());
    let mut pairs = vec![
        ("mode".to_owned(), string(i.mode.name())),
        ("vertices".to_owned(), size(i.vertices)),
        ("edges".to_owned(), size(i.edges)),
        ("faces".to_owned(), size(i.faces)),
        ("centroid".to_owned(), v3(i.centroid)),
        ("normal".to_owned(), v3(i.normal)),
        ("components".to_owned(), size(i.components)),
        ("boundary_edges".to_owned(), size(i.boundary_edges)),
    ];
    if let Some((lo, hi)) = i.bounds {
        pairs.push((
            "bounds".to_owned(),
            object([("min", v3(lo)), ("max", v3(hi))]),
        ));
    }
    if with_ids {
        pairs.push((
            "vertex_ids".to_owned(),
            array(mesh.selection.vertices.iter().map(|v| id(*v)).collect()),
        ));
        pairs.push((
            "face_ids".to_owned(),
            array(mesh.selection.faces.iter().map(|v| id(*v)).collect()),
        ));
        pairs.push((
            "edge_ids".to_owned(),
            array(
                mesh.selection
                    .edges
                    .iter()
                    .map(|e| array(vec![id(e[0]), id(e[1])]))
                    .collect(),
            ),
        ));
    }
    Value::Object(pairs)
}

fn with_selection(mesh: &Mesh, change: &Change) -> Value {
    let mut reply = changed(change);
    if let Value::Object(pairs) = &mut reply {
        pairs.push(("selection".to_owned(), selection_json(mesh, false)));
    }
    reply
}

/// The selection commands. `None` when `name` is not one of them.
#[expect(
    clippy::too_many_lines,
    reason = "each arm is one command in a dispatch table"
)]
fn run_select(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Option<Value>, String> {
    let none = Change::default();
    let reply = match name {
        "select_mode" => {
            only(command, &["command", "mode"])?;
            mesh.set_select_mode(crate::select::Mode::parse(text(command, "mode")?)?);
            selection_json(mesh, false)
        }
        "select" => {
            only(
                command,
                &[
                    "command",
                    "by",
                    "op",
                    "mode",
                    "vertices",
                    "edges",
                    "faces",
                    "name",
                    "descendants",
                    "min",
                    "max",
                    "center",
                    "radius",
                    "direction",
                    "angle",
                    "edge",
                    "face",
                    "bone",
                    "min_weight",
                    "axis",
                    "tolerance",
                    "from",
                    "to",
                    "points",
                    "outward",
                    "corridor",
                    "snap",
                    "max_turn",
                    "region",
                    "outline",
                    "mirror",
                    "yaw",
                    "pitch",
                ],
            )?;
            if let Some(mode) = command.get("mode").and_then(Value::as_str) {
                mesh.set_select_mode(crate::select::Mode::parse(mode)?);
            }
            let op = crate::select::SetOp::parse(
                command.get("op").and_then(Value::as_str).unwrap_or("set"),
            )?;
            match text(command, "by")? {
                "grow" => mesh.grow_selection(),
                "shrink" => mesh.shrink_selection(),
                "linked" => mesh.select_linked(),
                _ => {
                    let (v, e, f) = select_set(mesh, command)?;
                    mesh.apply_selection(op, v, e, f);
                }
            }
            selection_json(mesh, false)
        }
        "select_skin" => {
            only(command, &["command", "direction", "angle", "max_turn", "min_share"])?;
            let toward = if command.get("direction").is_some() { vec3(command, "direction", [0.0, 0.0, 1.0])? } else { [0.0, 0.0, 1.0] };
            let candidates = if mesh.selection.faces.is_empty() { mesh.model.faces.keys().copied().collect() } else { mesh.selection.faces.clone() };
            let faces = mesh.outer_skin_faces(&candidates, toward, number(command, "angle", 85.0)?, number(command, "max_turn", 50.0)?, number(command, "min_share", 0.5)?)?;
            let vertices = faces.iter().filter_map(|f| mesh.model.faces.get(f)).flatten().copied().collect();
            mesh.apply_selection(crate::select::SetOp::Set, vertices, std::collections::BTreeSet::new(), faces);
            selection_json(mesh, false)
        }
        "select_boundary" => {
            only(command, &["command", "op"])?;
            let op = crate::select::SetOp::parse(
                command.get("op").and_then(Value::as_str).unwrap_or("set"),
            )?;
            let edges = mesh.boundary_edges();
            let verts = edges.iter().flat_map(|e| [e[0], e[1]]).collect();
            mesh.apply_selection(op, verts, edges, std::collections::BTreeSet::new());
            selection_json(mesh, false)
        }
        "region_set" => {
            only(command, &["command", "name", "center", "radius", "yaw", "pitch", "reference", "crop", "details", "structure_only"])?;
            let name = text(command, "name")?.to_owned();
            let old = mesh.regions.get(&name).cloned();
            let crop: Vec<f64> = command
                .get("crop")
                .and_then(Value::as_array)
                .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect());
            let mut region = crate::regions::Region {
                center: vec3(command, "center", old.as_ref().map_or([0.0; 3], |r| r.center))?,
                radius: number(command, "radius", old.as_ref().map_or(0.0, |r| r.radius))?,
                yaw: number(command, "yaw", old.as_ref().map_or(0.0, |r| r.yaw))?,
                pitch: number(command, "pitch", old.as_ref().map_or(0.0, |r| r.pitch))?,
                reference: command
                    .get("reference")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| old.as_ref().and_then(|r| r.reference.clone())),
                crop: match crop[..] {
                    [a, b, c, d] => [a, b, c, d],
                    [] => old.as_ref().map_or([0.0, 0.0, 1.0, 1.0], |r| r.crop),
                    _ => return Err("crop is [left, top, right, bottom] as fractions".into()),
                },
                details: old.as_ref().map_or_else(Vec::new, |r| r.details.clone()),
                landmarks: old.map_or_else(std::collections::BTreeMap::new, |r| r.landmarks),
            };
            if !(region.radius > 0.0 && region.radius.is_finite()) {
                return Err("a region needs a radius above 0".into());
            }
            for d in command.get("details").and_then(Value::as_array).into_iter().flatten() {
                let d = d.as_str().ok_or("details is a list of detail names")?;
                if !region.details.iter().any(|x| x.name == d) {
                    region.details.push(crate::regions::Detail { name: d.to_owned(), status: crate::regions::Status::Todo, note: String::new() });
                }
            }
            let mut list = region.checklist();
            let primary = region.reference.as_deref().and_then(|r| mesh.is_primary_reference(r));
            let late = crate::subject::late_details(region.details.iter().map(|d| d.name.as_str()));
            let structure_only = command.get("structure_only").and_then(Value::as_bool) == Some(true);
            if let Value::Object(pairs) = &mut list {
                if let Some(is_primary) = primary {
                    pairs.push(("reference_is_primary".into(), Value::Bool(is_primary)));
                    if !is_primary && !structure_only {
                        pairs.push(("warning".into(), string("this reference is not the subject's primary reference: use it for age-independent structure only (proportion, landmarks), never for surface creases or wear; pass structure_only: true to acknowledge")));
                    }
                }
                if !late.is_empty() {
                    pairs.push(("late_layer".into(), array(late.iter().map(string).collect())));
                    pairs.push(("late_layer_note".into(), string("these details depend on age or wear: leave them for the final deliberate detail layer, and take them from the primary reference only")));
                }
            }
            mesh.regions.insert(name, region);
            list
        }
        "landmark_set" | "landmark_get" | "landmark_clear" | "pixel_to_world" | "world_to_pixel" => landmark_command(mesh, name, command)?,
        "subject_set" => {
            only(command, &["command", "age", "build", "primary_ref", "source", "licence", "notes"])?;
            let old = mesh.subject.clone().unwrap_or_default();
            let pick = |key: &str, was: &str| command.get(key).and_then(Value::as_str).map_or_else(|| was.to_owned(), str::to_owned);
            let subject = crate::subject::Subject {
                age: pick("age", &old.age),
                build: pick("build", &old.build),
                primary_ref: pick("primary_ref", &old.primary_ref),
                source: pick("source", &old.source),
                licence: pick("licence", &old.licence),
                notes: pick("notes", &old.notes),
            };
            if subject.age.is_empty() || subject.primary_ref.is_empty() {
                return Err("a subject needs an age and a primary_ref (the matched front and side reference every target comes from)".into());
            }
            let reply = subject.to_value();
            mesh.subject = Some(subject);
            reply
        }
        "subject_get" => {
            only(command, &["command"])?;
            mesh.subject.as_ref().map_or(Value::Null, crate::subject::Subject::to_value)
        }
        "region_tick" => {
            only(command, &["command", "name", "detail", "status", "note"])?;
            let name = text(command, "name")?;
            let region = mesh.regions.get_mut(name).ok_or_else(|| format!("no region {name}"))?;
            let detail = text(command, "detail")?;
            let entry = region
                .details
                .iter_mut()
                .find(|d| d.name == detail)
                .ok_or_else(|| format!("region {name} has no detail {detail}; add it with region_set details"))?;
            entry.status = crate::regions::Status::parse(text(command, "status")?)?;
            if let Some(note) = command.get("note").and_then(Value::as_str) {
                note.clone_into(&mut entry.note);
            }
            region.checklist()
        }
        "region_list" => {
            only(command, &["command", "name"])?;
            match command.get("name").and_then(Value::as_str) {
                Some(name) => mesh.regions.get(name).ok_or_else(|| format!("no region {name}"))?.checklist(),
                None => crate::regions::regions_value(mesh),
            }
        }
        "focus" => {
            only(command, &["command", "region", "center", "radius", "yaw", "pitch", "size", "isolate", "reference", "crop", "png"])?;
            let saved = match command.get("region").and_then(Value::as_str) {
                Some(name) => Some(mesh.regions.get(name).ok_or_else(|| format!("no region {name}"))?.clone()),
                None => None,
            };
            let crop: Vec<f64> = command
                .get("crop")
                .and_then(Value::as_array)
                .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect());
            let spec = crate::regions::Focus {
                center: vec3(command, "center", saved.as_ref().map_or([0.0; 3], |r| r.center))?,
                radius: number(command, "radius", saved.as_ref().map_or(0.0, |r| r.radius))?,
                yaw: number(command, "yaw", saved.as_ref().map_or(0.0, |r| r.yaw))?,
                pitch: number(command, "pitch", saved.as_ref().map_or(0.0, |r| r.pitch))?,
                size: usize::try_from(count(command, "size", 400)?).unwrap_or(400).clamp(64, 1024),
                isolate: command.get("isolate").and_then(Value::as_bool) != Some(false),
                reference: command
                    .get("reference")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| saved.as_ref().and_then(|r| r.reference.clone())),
                crop: match crop[..] {
                    [a, b, c, d] => [a, b, c, d],
                    _ => saved.as_ref().map_or([0.0, 0.0, 1.0, 1.0], |r| r.crop),
                },
            };
            let path = text(command, "png")?;
            std::fs::write(path, mesh.focus_png(&spec)?).map_err(|e| format!("could not write {path}: {e}"))?;
            let (inside, mean_edge) = mesh.edge_stats_near(spec.center, spec.radius);
            object([
                ("png", string(path)),
                ("vertices", size(inside)),
                ("mean_edge", float(mean_edge)),
                ("checklist", saved.map_or(Value::Null, |r| r.checklist())),
            ])
        }
        "select_outline_loop" => {
            only(command, &["command", "point"])?;
            mesh.select_outline_loop(vec3(command, "point", [0.0; 3])?)?;
            selection_json(mesh, false)
        }
        "select_loop_profile" => {
            only(command, &["command", "height", "width", "start", "toward", "reverse", "falloff", "relative"])?;
            let profile = |key: &str| -> Result<Option<crate::loop_profile::Profile>, String> {
                let Some(list) = command.get(key) else { return Ok(None) };
                let keys = list
                    .as_array()
                    .ok_or_else(|| format!("{key} is [[t, value], ...]"))?
                    .iter()
                    .map(|k| match k.as_array().map(|a| (a.first().and_then(Value::as_f64), a.get(1).and_then(Value::as_f64), a.len())) {
                        Some((Some(t), Some(v), 2)) => Ok((t, v)),
                        _ => Err(format!("each {key} key is [t, value]")),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                crate::loop_profile::Profile::new(keys).map(Some)
            };
            let (moved, span) = mesh.loop_profile(&crate::loop_profile::LoopProfile {
                height: profile("height")?,
                width: profile("width")?,
                start: vec3(command, "start", [0.0; 3])?,
                toward: if command.get("toward").is_some() { Some(vec3(command, "toward", [0.0; 3])?) } else { None },
                reverse: command.get("reverse").and_then(Value::as_bool).unwrap_or(false),
                falloff: number(command, "falloff", 0.0)?,
                relative: command.get("relative").and_then(Value::as_bool).unwrap_or(false),
            })?;
            object([("moved", size(moved)), ("span", float(span))])
        }
        "select_smooth_curve" => {
            only(command, &["command", "factor", "repeat"])?;
            let repeat = count(command, "repeat", 10)?;
            let on = mesh.smooth_curve(number(command, "factor", 0.5)?, repeat)?;
            object([("on_chain", size(on))])
        }
        "checkpoint" => {
            only(command, &["command", "name", "note", "score"])?;
            let what = command.get("note").and_then(Value::as_str).unwrap_or("");
            let score = match command.get("score") {
                Some(_) => Some(number(command, "score", 0.0)?),
                None => None,
            };
            mesh.checkpoint(text(command, "name")?, what, score)?;
            checkpoint_json(mesh)
        }
        "checkpoint_revert" => {
            only(command, &["command", "name"])?;
            mesh.revert_to(text(command, "name")?)?;
            checkpoint_json(mesh)
        }
        "checkpoint_prune" => {
            only(command, &["command", "keep"])?;
            let keep = usize::try_from(count(command, "keep", 5)?).unwrap_or(usize::MAX);
            let dropped = mesh.prune_checkpoints(keep);
            let mut reply = checkpoint_json(mesh);
            if let Value::Object(pairs) = &mut reply {
                pairs.push(("dropped".to_owned(), size(dropped)));
            }
            reply
        }
        "checkpoint_list" => {
            only(command, &["command"])?;
            checkpoint_json(mesh)
        }
        "select_outline" => {
            only(command, &["command"])?;
            let chosen = mesh.selection.faces.clone();
            if chosen.is_empty() {
                return Err("select_outline needs selected faces".into());
            }
            let mut uses: std::collections::BTreeMap<[u64; 2], usize> = std::collections::BTreeMap::new();
            for f in &chosen {
                if let Some(c) = mesh.model.faces.get(f) {
                    for i in 0..c.len() {
                        let (a, b) = (c[i], c[(i + 1) % c.len()]);
                        *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
                    }
                }
            }
            let edges: std::collections::BTreeSet<[u64; 2]> =
                uses.into_iter().filter(|(_, n)| *n == 1).map(|(e, _)| e).collect();
            let verts = edges.iter().flat_map(|e| [e[0], e[1]]).collect();
            mesh.set_select_mode(crate::select::Mode::Vertex);
            mesh.apply_selection(crate::select::SetOp::Set, verts, edges, std::collections::BTreeSet::new());
            selection_json(mesh, false)
        }
        "selection_save" => {
            only(command, &["command", "name"])?;
            let name = text(command, "name")?.to_owned();
            mesh.saved_selections.insert(name, mesh.selection.clone());
            object([("saved", size(mesh.saved_selections.len()))])
        }
        "selection_load" => {
            only(command, &["command", "name", "op"])?;
            let name = text(command, "name")?;
            let saved = mesh
                .saved_selections
                .get(name)
                .cloned()
                .ok_or_else(|| format!("no saved selection {name}"))?;
            let op = crate::select::SetOp::parse(
                command.get("op").and_then(Value::as_str).unwrap_or("set"),
            )?;
            let keep = |set: &std::collections::BTreeSet<u64>| {
                set.iter()
                    .copied()
                    .filter(|v| mesh.model.vertices.contains_key(v))
                    .collect::<std::collections::BTreeSet<u64>>()
            };
            let verts = keep(&saved.vertices);
            let faces: std::collections::BTreeSet<u64> = saved
                .faces
                .iter()
                .copied()
                .filter(|f| mesh.model.faces.contains_key(f))
                .collect();
            let edges: std::collections::BTreeSet<[u64; 2]> = saved
                .edges
                .iter()
                .copied()
                .filter(|e| verts.contains(&e[0]) && verts.contains(&e[1]))
                .collect();
            mesh.apply_selection(op, verts, edges, faces);
            selection_json(mesh, false)
        }
        "selection_inspect" => {
            only(command, &["command", "ids", "png"])?;
            let mut reply = selection_json(
                mesh,
                command.get("ids").and_then(Value::as_bool) == Some(true),
            );
            if let Some(path) = command.get("png").and_then(Value::as_str) {
                let bytes = crate::raster::selection_png(mesh);
                std::fs::write(path, &bytes).map_err(|e| format!("could not write {path}: {e}"))?;
                if let Value::Object(pairs) = &mut reply {
                    pairs.push(("png".to_owned(), string(path)));
                    pairs.push(("png_bytes".to_owned(), size(bytes.len())));
                }
            }
            reply
        }
        "select_move" => {
            only(command, &["command", "delta", "proportional", "follow"])?;
            let delta = vec3(command, "delta", [0.0; 3])?;
            followed(mesh, command, |m| m.move_selection(delta, proportional_of(command)?))?;
            with_selection(mesh, &none)
        }
        "select_scale" => {
            only(command, &["command", "factor", "pivot", "proportional", "follow"])?;
            let factor = match command.get("factor") {
                Some(Value::Array(_)) => vec3(command, "factor", [1.0; 3])?,
                _ => [number(command, "factor", 1.0)?; 3],
            };
            followed(mesh, command, |m| m.scale_selection(factor, pivot_of(command)?, proportional_of(command)?))?;
            with_selection(mesh, &none)
        }
        "select_rotate" => {
            only(
                command,
                &["command", "axis", "degrees", "pivot", "proportional", "follow"],
            )?;
            let (axis, degrees) = (vec3(command, "axis", [0.0, 1.0, 0.0])?, number(command, "degrees", 0.0)?);
            followed(mesh, command, |m| m.rotate_selection(axis, degrees, pivot_of(command)?, proportional_of(command)?))?;
            with_selection(mesh, &none)
        }
        "select_extrude" => {
            only(command, &["command", "distance", "direction", "round_outline"])?;
            let rounds = count(command, "round_outline", 0)?;
            if rounds > 0 {
                mesh.round_outline(rounds)?;
            }
            let direction = if command.get("direction").is_some() {
                Some(vec3(command, "direction", [0.0; 3])?)
            } else {
                None
            };
            let change = mesh.extrude_selection(number(command, "distance", 0.0)?, direction)?;
            with_selection(mesh, &change)
        }
        "select_extrude_steps" => {
            only(command, &["command", "direction", "segments", "taper"])?;
            let change = mesh.extrude_steps(
                vec3(command, "direction", [0.0; 3])?,
                count(command, "segments", 1)?,
                number(command, "taper", 1.0)?,
            )?;
            with_selection(mesh, &change)
        }
        "select_inset" => {
            only(command, &["command", "thickness", "amount"])?;
            let thickness = if command.get("thickness").is_some() {
                "thickness"
            } else {
                "amount"
            };
            let change = mesh.inset_selection(number(command, thickness, 0.0)?)?;
            with_selection(mesh, &change)
        }
        "select_bevel" => {
            only(command, &["command", "width", "segments", "profile"])?;
            let segments = usize::try_from(count(command, "segments", 1)?).unwrap_or(usize::MAX);
            let change = mesh.bevel_selection(
                number(command, "width", 0.0)?,
                segments,
                number(command, "profile", 0.5)?,
            )?;
            with_selection(mesh, &change)
        }
        "select_loop_cut" => {
            only(command, &["command", "position"])?;
            let change = mesh.loop_cut_selection(number(command, "position", 0.5)?)?;
            with_selection(mesh, &change)
        }
        "select_bridge" => {
            only(command, &["command"])?;
            let change = mesh.bridge_selection()?;
            with_selection(mesh, &change)
        }
        "select_fill" => {
            only(command, &["command"])?;
            let change = mesh.fill_selection()?;
            with_selection(mesh, &change)
        }
        "select_delete" => {
            only(command, &["command"])?;
            let change = mesh.delete_selection()?;
            with_selection(mesh, &change)
        }
        "symmetrize" => {
            only(command, &["command", "axis", "keep", "weld"])?;
            let keep_positive = command.get("keep").and_then(Value::as_str).unwrap_or("+") != "-";
            let change = mesh.symmetrize(
                axis_of(command)?,
                keep_positive,
                number(command, "weld", 1e-4)?,
            )?;
            with_selection(mesh, &change)
        }
        "select_duplicate" => {
            only(command, &["command"])?;
            let change = mesh.duplicate_selection()?;
            with_selection(mesh, &change)
        }
        "select_separate" => {
            only(command, &["command", "name", "parent"])?;
            let parent = command.get("parent").and_then(Value::as_str);
            let change = mesh.separate_selection(text(command, "name")?, parent)?;
            with_selection(mesh, &change)
        }
        "select_shrink_fatten" => {
            only(command, &["command", "distance", "proportional"])?;
            mesh.shrink_fatten(number(command, "distance", 0.0)?, proportional_of(command)?)?;
            with_selection(mesh, &none)
        }
        "select_smooth" => {
            only(command, &["command", "factor", "repeat", "mode", "scale", "fade", "strict"])?;
            let fade = number(command, "fade", 0.0)?;
            if !(fade >= 0.0 && fade.is_finite()) {
                return Err("fade is 0 or more, in world units".into());
            }
            let before: std::collections::BTreeMap<u64, [f64; 3]> = if fade > 0.0 {
                mesh.selection.vertices.iter().filter_map(|v| mesh.model.vertices.get(v).map(|p| (*v, *p))).collect()
            } else {
                std::collections::BTreeMap::new()
            };
            let mode = crate::clothing_ops::SmoothMode::parse(
                command
                    .get("mode")
                    .and_then(Value::as_str)
                    .unwrap_or("laplacian"),
            )?;
            if command.get("scale").is_some() {
                if command.get("repeat").is_some() || command.get("factor").is_some() {
                    return Err("give scale, or factor and repeat, not both".into());
                }
                let asked = number(command, "scale", 0.0)?;
                let floor = 2.0 * mesh.mean_edge();
                if asked < floor && command.get("strict").and_then(Value::as_bool) == Some(true) {
                    return Err(format!("scale {asked} is under two edges here ({floor:.5}); nothing changed (strict). Subdivide first, or give a scale of at least {floor:.5}"));
                }
                mesh.smooth_selection_to_scale(asked, mode)?;
                if asked < floor {
                    if fade > 0.0 {
                        mesh.fade_to_selection_edge(&before, fade);
                    }
                    let mut reply = with_selection(mesh, &none);
                    if let Value::Object(pairs) = &mut reply {
                        pairs.push(("clamped".into(), Value::Bool(true)));
                        pairs.push(("scale_asked".into(), float(asked)));
                        pairs.push((
                            "warning".into(),
                            string(format!("CLAMPED: scale {asked} is finer than this mesh holds; smoothed at {floor:.5} instead, so the result is rougher-scale than asked")),
                        ));
                        pairs.push(("scale_used".into(), float(floor)));
                        pairs.push((
                            "note".into(),
                            string(format!("scale {asked} is under two edges here ({:.5} each), so it was clamped to {floor:.5}, the finest relief this mesh holds; select_subdivide first to smooth finer", floor / 2.0)),
                        ));
                    }
                    return Ok(Some(reply));
                }
            } else {
                mesh.smooth_selection_as(
                    number(command, "factor", 0.5)?,
                    count(command, "repeat", 1)?,
                    mode,
                )?;
            }
            if fade > 0.0 {
                mesh.fade_to_selection_edge(&before, fade);
            }
            with_selection(mesh, &none)
        }
        "select_subdivide" => {
            only(command, &["command"])?;
            let change = mesh.subdivide_selection()?;
            with_selection(mesh, &change)
        }
        "select_merge" => {
            only(command, &["command"])?;
            let change = mesh.merge_at_centre()?;
            with_selection(mesh, &change)
        }
        "select_dissolve_faces" => {
            only(command, &["command"])?;
            let change = mesh.dissolve_faces()?;
            with_selection(mesh, &change)
        }
        "select_dissolve_edges" => {
            only(command, &["command"])?;
            let change = mesh.dissolve_edges()?;
            with_selection(mesh, &change)
        }
        "recalculate_normals" => {
            only(command, &["command"])?;
            let flipped = mesh.recalculate_normals();
            object([("flipped", array(flipped.into_iter().map(id).collect()))])
        }
        "select_triangulate" => {
            only(command, &["command"])?;
            let change = mesh.triangulate_selection()?;
            with_selection(mesh, &change)
        }
        "select_tris_to_quads" => {
            only(command, &["command", "angle"])?;
            let change = mesh.tris_to_quads(number(command, "angle", 40.0)?)?;
            with_selection(mesh, &change)
        }
        "outline_patch" => outline_patch_command(mesh, command)?,
        "outline_trace" => outline_trace_command(mesh, command)?,
        "outline_fit" => outline_fit_command(mesh, command)?,
        "outline_deviation" => outline_deviation_command(mesh, command)?,
        "outline_extract" => outline_extract_command(mesh, command)?,
        "conform_warp" => conform_warp_command(mesh, command)?,
        "ripple_report" => ripple_report_command(mesh, command)?,
        "outline_snap" => outline_snap_command(mesh, command)?,
        "pole_report" => pole_report_command(mesh, command)?,
        "feature_mark" => {
            only(command, &["command", "edges", "clear"])?;
            if command.get("clear").and_then(Value::as_bool) == Some(true) {
                mesh.feature_lines.clear();
            }
            match command.get("edges") {
                Some(list) => {
                    let edges: Vec<[u64; 2]> = list
                        .as_array()
                        .ok_or("edges is a list of [vertex, vertex]")?
                        .iter()
                        .map(|e| {
                            let ids: Vec<u64> = e.as_array().map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_u64).collect());
                            match ids[..] {
                                [a, b] => Ok([a, b]),
                                _ => Err("edges is a list of [vertex, vertex]".to_owned()),
                            }
                        })
                        .collect::<Result<_, _>>()?;
                    mesh.mark_feature_edges(edges);
                }
                None if command.get("clear").is_none() => {
                    let edges: Vec<[u64; 2]> = mesh.selection.edges.iter().copied().collect();
                    mesh.mark_feature_edges(edges);
                }
                None => {}
            }
            object([("feature_edges", size(mesh.live_feature_edges().len())), ("zone_vertices", size(mesh.feature_zone().len()))])
        }
        "nostril_cut" => {
            only(command, &["command", "center", "facing", "width_mm", "length_mm", "depth_mm"])?;
            let facing = if command.get("facing").is_some() { Some(vec3(command, "facing", [0.0, -1.0, 0.0])?) } else { None };
            let change = mesh.nostril_cut(crate::nostril::Nostril {
                centre: vec3(command, "center", [0.0; 3])?,
                facing,
                across: number(command, "width_mm", 0.0)? * 0.0005,
                along: number(command, "length_mm", 0.0)? * 0.0005,
                depth: number(command, "depth_mm", 0.0)? * 0.001,
            })?;
            with_selection(mesh, &change)
        }
        "layer_along" => {
            only(command, &["command", "points", "height", "width", "soft", "height_mm", "width_mm", "shoulder_mm"])?;
            let millimetres = ["height_mm", "width_mm", "shoulder_mm"].iter().any(|k| command.get(k).is_some());
            let layer = if millimetres {
                if ["height", "width", "soft"].iter().any(|k| command.get(k).is_some()) {
                    return Err("give height_mm, width_mm and shoulder_mm, or the older height, width and soft, not both".into());
                }
                // Millimetres, the whole width: a 4 mm wide strip is flat
                // 2 mm each side of the path, then eases to nothing over
                // the shoulder.
                let width = number(command, "width_mm", 0.0)? * 0.0005;
                let shoulder = number(command, "shoulder_mm", width * 2000.0)? * 0.001;
                crate::Layer { height: number(command, "height_mm", 0.0)? * 0.001, width, soft: shoulder / width.max(1e-12) }
            } else {
                crate::Layer {
                    height: number(command, "height", 0.0)?,
                    width: number(command, "width", 0.0)?,
                    soft: number(command, "soft", 1.0)?,
                }
            };
            let before = mesh.model.vertices.clone();
            let moved = mesh.layer_along(&point_list(command, "points")?, layer)?;
            let peak = mesh
                .model
                .vertices
                .iter()
                .filter_map(|(v, p)| before.get(v).map(|q| crate::vec3::length(crate::vec3::sub(*p, *q))))
                .fold(0.0, f64::max);
            object([
                ("moved", size(moved)),
                ("peak_mm", float(peak * 1000.0)),
                ("reach_mm", float(layer.width * (1.0 + layer.soft.max(0.0)) * 1000.0)),
            ])
        }
        "select_slide" => {
            only(command, &["command", "direction", "amount"])?;
            let moved = mesh.slide_selection(vec3(command, "direction", [0.0, 1.0, 0.0])?, number(command, "amount", 0.5)?)?;
            object([("moved", size(moved))])
        }
        "select_knife" => {
            only(command, &["command", "points", "depth", "width"])?;
            let depth = number(command, "depth", 0.0)?;
            let groove = (depth != 0.0).then(|| crate::Groove { depth, width: number(command, "width", 0.0).unwrap_or(0.0) });
            let change = mesh.knife(&point_list(command, "points")?, groove)?;
            with_selection(mesh, &change)
        }
        "select_knife_project" => {
            only(command, &["command", "region", "outline", "mirror", "yaw", "pitch", "center", "closed", "spacing", "depth", "width"])?;
            let traced = traced_points(mesh, command)?;
            let closed = command.get("closed").and_then(Value::as_bool) == Some(true);
            let spacing = number(command, "spacing", 4.0 * mesh.mean_edge())?;
            let points = mesh.project_outline(&traced.camera, &traced.outline, closed, spacing)?;
            let depth = number(command, "depth", 0.0)?;
            let groove = (depth != 0.0).then(|| crate::Groove { depth, width: number(command, "width", 0.0).unwrap_or(0.0) });
            let change = mesh.knife(&points, groove)?;
            with_selection(mesh, &change)
        }
        "select_bisect" => {
            only(command, &["command", "point", "normal"])?;
            let change = mesh.bisect_selection(
                vec3(command, "point", [0.0; 3])?,
                vec3(command, "normal", [0.0, 1.0, 0.0])?,
            )?;
            with_selection(mesh, &change)
        }
        "select_inset_region" => {
            only(command, &["command", "thickness", "amount", "round_outline"])?;
            let rounds = count(command, "round_outline", 0)?;
            if rounds > 0 {
                mesh.round_outline(rounds)?;
            }
            let thickness = if command.get("thickness").is_some() {
                "thickness"
            } else {
                "amount"
            };
            let change = mesh.inset_region(number(command, thickness, 0.0)?)?;
            with_selection(mesh, &change)
        }
        "select_extrude_individual" => {
            only(command, &["command", "distance"])?;
            let change = mesh.extrude_individual(number(command, "distance", 0.0)?)?;
            with_selection(mesh, &change)
        }
        "select_offset_loop_cut" => {
            only(command, &["command", "offset", "distance"])?;
            let world = command.get("distance").is_some();
            let amount = if world { number(command, "distance", 0.0)? } else { number(command, "offset", 0.2)? };
            let change = mesh.offset_loop_cut(amount, world)?;
            with_selection(mesh, &change)
        }
        "select_loop_cuts" => {
            only(command, &["command", "cuts"])?;
            let change = mesh.loop_cuts(count(command, "cuts", 1)?)?;
            with_selection(mesh, &change)
        }
        "select_shrinkwrap" => {
            only(command, &["command", "target", "offset", "falloff", "direction"])?;
            let (target, offset) = (text(command, "target")?, number(command, "offset", 0.0)?);
            let direction = match command.get("direction") {
                Some(_) => Some(vec3(command, "direction", [0.0; 3])?),
                None => None,
            };
            let moved = match command.get("falloff") {
                Some(_) => {
                    let falloff = number(command, "falloff", 0.0)?;
                    mesh.shrinkwrap_blend(target, offset, falloff, direction)?
                }
                None => mesh.shrinkwrap_along(target, offset, direction)?,
            };
            object([("moved", size(moved))])
        }
        "select_to_sphere" => {
            only(command, &["command", "factor"])?;
            mesh.to_sphere(number(command, "factor", 1.0)?)?;
            with_selection(mesh, &none)
        }
        "select_to_cylinder" => {
            only(command, &["command", "factor", "axis", "radius"])?;
            let radius = match command.get("radius") {
                Some(_) => Some(number(command, "radius", 0.0)?),
                None => None,
            };
            mesh.to_cylinder(
                number(command, "factor", 1.0)?,
                vec3(command, "axis", [0.0, 1.0, 0.0])?,
                radius,
            )?;
            with_selection(mesh, &none)
        }
        "select_shear" => {
            only(command, &["command", "factor", "axis", "along"])?;
            mesh.shear(
                number(command, "factor", 0.0)?,
                vec3(command, "axis", [0.0, 1.0, 0.0])?,
                vec3(command, "along", [1.0, 0.0, 0.0])?,
            )?;
            with_selection(mesh, &none)
        }
        "select_randomize" => {
            only(command, &["command", "amount", "seed"])?;
            mesh.randomize(
                number(command, "amount", 0.0)?,
                command.get("seed").and_then(Value::as_u64).unwrap_or(0),
            )?;
            with_selection(mesh, &none)
        }
        "select_array" => {
            only(command, &["command", "count", "offset"])?;
            let change = mesh.array_selection(
                count(command, "count", 1)?,
                vec3(command, "offset", [0.0; 3])?,
            )?;
            with_selection(mesh, &change)
        }
        "brush" => {
            only(
                command,
                &[
                    "command", "kind", "center", "radius", "strength", "delta", "falloff", "curve",
                    "feather", "lock", "only",
                ],
            )?;
            let lock = Lock::of(mesh, command)?;
            let touched = lock.during(mesh, |mesh| {
                mesh.brush_tip(
                    crate::deform_ops::Brush::parse(text(command, "kind")?)?,
                    vec3(command, "center", [0.0; 3])?,
                    number(command, "radius", 0.0)?,
                    number(command, "strength", 0.0)?,
                    vec3(command, "delta", [0.0; 3])?,
                    &tip_of(command)?,
                )
            })?;
            object([("touched", size(touched))])
        }
        "surface_quality" => surface_quality_command(mesh, command)?,
        "mask_paint" | "mask_selection" | "mask_invert" | "mask_blur" | "mask_clear"
        | "mask_info" => mask_command(mesh, name, command)?,
        "reference_set" => {
            only(
                command,
                &[
                    "command",
                    "name",
                    "view",
                    "path",
                    "crop",
                    "tolerance",
                    "open",
                    "mirror",
                    "source",
                    "licence",
                ],
            )?;
            let defaults = crate::reference::Extract::default();
            let crop = if command.get("crop").is_some() {
                let numbers: Vec<usize> = ids(command, "crop")?
                    .into_iter()
                    .map(|n| usize::try_from(n).unwrap_or(usize::MAX))
                    .collect();
                let [left, top, across, down] = numbers[..] else {
                    return Err("crop is [x, y, width, height]".to_owned());
                };
                Some([left, top, across, down])
            } else {
                None
            };
            let options = crate::reference::Extract {
                crop,
                tolerance: u8::try_from(count(
                    command,
                    "tolerance",
                    u32::from(defaults.tolerance),
                )?)
                .map_err(|_| "tolerance is 0 to 255".to_owned())?,
                open: usize::try_from(count(command, "open", 1)?).unwrap_or(1),
                mirror: command.get("mirror").and_then(Value::as_bool) == Some(true),
            };
            let reference = mesh.set_reference(
                text(command, "name")?,
                crate::reference::View::parse(
                    command
                        .get("view")
                        .and_then(Value::as_str)
                        .unwrap_or("front"),
                )?,
                text(command, "path")?,
                (
                    command
                        .get("source")
                        .and_then(Value::as_str)
                        .unwrap_or("user"),
                    command
                        .get("licence")
                        .and_then(Value::as_str)
                        .unwrap_or("user-supplied"),
                ),
                options,
            )?;
            let filled = reference.cells.iter().filter(|c| **c > 0).count();
            object([
                ("view", string(reference.view.name())),
                ("source", string(&reference.source)),
                ("licence", string(&reference.licence)),
                ("width", size(reference.width)),
                ("height", size(reference.height)),
                ("filled", size(filled)),
            ])
        }
        "reference_check" => {
            only(command, &["command", "tolerance"])?;
            let tolerance = number(command, "tolerance", 0.03)?;
            let marks: Vec<(String, crate::reference::Landmarks)> = mesh
                .references
                .iter()
                .map(|(name, r)| (name.clone(), r.landmarks()))
                .collect();
            let mut problems = Vec::new();
            let all: Vec<(&String, &crate::reference::Reference)> =
                mesh.references.iter().map(|(n, r)| (n, &**r)).collect();
            for (i, (a, ra)) in all.iter().enumerate() {
                for (b, rb) in &all[i + 1..] {
                    // Views cut from one sheet share a scale: the figure is as tall in each.
                    if ra.path == rb.path {
                        let (ha, hb) = (
                            crate::reference::count(ra.height),
                            crate::reference::count(rb.height),
                        );
                        if (ha - hb).abs() > tolerance * ha.max(hb) {
                            problems.push(string(format!(
                                "{a} is {} px tall but {b} is {} px on the same sheet",
                                ra.height, rb.height
                            )));
                        }
                    }
                    let (la, lb) = (ra.landmarks(), rb.landmarks());
                    if (la.neck - lb.neck).abs() > tolerance {
                        problems.push(string(format!(
                            "the neck is at {:.3} in {a} but {:.3} in {b}",
                            la.neck, lb.neck
                        )));
                    }
                }
            }
            let references = mesh
                .references
                .iter()
                .zip(&marks)
                .map(|((name, r), (_, l))| {
                    object([
                        ("name", string(name)),
                        ("view", string(r.view.name())),
                        ("source", string(&r.source)),
                        ("licence", string(&r.licence)),
                        ("height_px", size(r.height)),
                        ("aspect", float(l.aspect)),
                        ("neck", float(l.neck)),
                        ("widest_upper", float(l.widest_upper)),
                        ("widest_lower", float(l.widest_lower)),
                    ])
                })
                .collect::<Vec<_>>();
            object([
                ("consistent", genos_json::bool(problems.is_empty())),
                ("problems", array(problems)),
                ("references", array(references)),
            ])
        }
        "reference_detail" => {
            only(
                command,
                &["command", "name", "part", "window", "rows", "bands", "png"],
            )?;
            let window = window_of(command)?;
            let score = mesh.reference_detail(
                text(command, "name")?,
                command.get("part").and_then(Value::as_str),
                &window,
            )?;
            let bands = score
                .bands
                .iter()
                .map(|b| {
                    object([
                        ("top", float(b.top)),
                        ("bottom", float(b.bottom)),
                        ("pixels", size(b.pixels)),
                        ("gradient_ncc", float(b.gradient_ncc)),
                        ("detail_ratio", float(b.detail_ratio)),
                    ])
                })
                .collect::<Vec<_>>();
            let maybe = |value: Option<f64>| value.map_or(Value::Null, float);
            let landmarks = score
                .landmarks
                .iter()
                .map(|l| {
                    object([
                        ("name", string(l.name)),
                        ("reference", maybe(l.reference)),
                        ("mesh", maybe(l.mesh)),
                        ("delta", maybe(l.delta)),
                        ("delta_world", maybe(l.delta_world)),
                        ("reference_strength", float(l.reference_strength)),
                        ("mesh_strength", float(l.mesh_strength)),
                    ])
                })
                .collect::<Vec<_>>();
            let mut reply = object([
                ("pixels", size(score.pixels)),
                ("luma_ncc", float(score.luma_ncc)),
                ("gradient_ncc", float(score.gradient_ncc)),
                ("detail_ratio", float(score.detail_ratio)),
                ("bands", array(bands)),
                ("landmarks", array(landmarks)),
            ]);
            if let Some(path) = command.get("png").and_then(Value::as_str) {
                std::fs::write(path, score.png())
                    .map_err(|e| format!("could not write {path}: {e}"))?;
                if let Value::Object(pairs) = &mut reply {
                    pairs.push(("png".to_owned(), string(path)));
                }
            }
            reply
        }
        "reference_score" => {
            only(
                command,
                &["command", "name", "part", "window", "rows", "bands", "png"],
            )?;
            let window = window_of(command)?;
            let score = mesh.reference_score(
                text(command, "name")?,
                command.get("part").and_then(Value::as_str),
                &window,
            )?;
            let bands = score
                .bands
                .iter()
                .map(|b| {
                    object([
                        ("top", float(b.top)),
                        ("bottom", float(b.bottom)),
                        ("iou", float(b.iou)),
                        ("reference", size(b.reference)),
                        ("mesh", size(b.mesh)),
                        ("missing", size(b.missing)),
                        ("excess", size(b.excess)),
                    ])
                })
                .collect::<Vec<_>>();
            let mut reply = object([
                ("iou", float(score.iou)),
                ("width", size(score.width)),
                ("height", size(score.height)),
                ("bands", array(bands)),
            ]);
            if let Some(path) = command.get("png").and_then(Value::as_str) {
                std::fs::write(path, score.png())
                    .map_err(|e| format!("could not write {path}: {e}"))?;
                if let Value::Object(pairs) = &mut reply {
                    pairs.push(("png".to_owned(), string(path)));
                }
            }
            reply
        }
        "multires_add" | "multires_level" | "multires_info" | "multires_apply" => {
            let info =
                match name {
                    "multires_add" => {
                        only(command, &["command", "levels"])?;
                        Some(mesh.multires_add(
                            usize::try_from(count(command, "levels", 2)?).unwrap_or(usize::MAX),
                        )?)
                    }
                    "multires_level" => {
                        only(command, &["command", "level"])?;
                        Some(mesh.multires_level(crate::multires::Level::parse(text(
                            command, "level",
                        )?)?)?)
                    }
                    "multires_apply" => {
                        only(command, &["command"])?;
                        mesh.multires_apply()?;
                        None
                    }
                    _ => {
                        only(command, &["command"])?;
                        mesh.multires_info()
                    }
                };
            info.map_or_else(
                || object([("multires", Value::Null)]),
                |i| {
                    object([
                        ("levels", size(i.levels)),
                        ("active", string(i.active.name())),
                        ("low_vertices", size(i.low_vertices)),
                        ("low_faces", size(i.low_faces)),
                        ("high_vertices", size(i.high_vertices)),
                        ("high_faces", size(i.high_faces)),
                        ("max_offset", float(i.max_offset)),
                        ("mean_offset", float(i.mean_offset)),
                    ])
                },
            )
        }
        "brush_stroke" => {
            only(
                command,
                &[
                    "command",
                    "kind",
                    "path",
                    "radius",
                    "strength",
                    "height",
                    "spacing",
                    "jitter",
                    "seed",
                    "on_surface",
                    "delta",
                    "mirror",
                    "project",
                    "falloff",
                    "curve",
                    "feather",
                    "lock",
                    "only",
                ],
            )?;
            let path = point_list(command, "path")?;
            let kind = crate::deform_ops::Brush::parse(text(command, "kind")?)?;
            let spacing = number(command, "spacing", 0.25)?;
            let strength = stroke_strength(command, kind, spacing)?;
            let stroke = crate::multires::Stroke {
                kind,
                path,
                radius: number(command, "radius", 0.0)?,
                strength,
                spacing,
                jitter: number(command, "jitter", 0.0)?,
                seed: command.get("seed").and_then(Value::as_u64).unwrap_or(0),
                on_surface: command.get("on_surface").and_then(Value::as_bool) != Some(false),
                delta: vec3(command, "delta", [0.0; 3])?,
                mirror: match command.get("mirror").and_then(Value::as_str) {
                    None => None,
                    Some("x") => Some(0),
                    Some("y") => Some(1),
                    Some("z") => Some(2),
                    Some(other) => return Err(format!("mirror is x, y or z, not {other}")),
                },
                project: match command.get("project") {
                    None | Some(Value::Null) => None,
                    Some(view @ Value::Object(_)) => {
                        let camera = crate::shade::Camera {
                            yaw: number(view, "yaw", 0.0)?,
                            pitch: number(view, "pitch", 0.0)?,
                            center: [0.0; 3],
                            extent: 1.0,
                        };
                        Some(camera.axes().2)
                    }
                    Some(_) => return Err("project is {yaw, pitch}".into()),
                },
                tip: tip_of(command)?,
            };
            let lock = Lock::of(mesh, command)?;
            let (dabs, touched) = lock.during(mesh, |mesh| mesh.brush_stroke(&stroke))?;
            object([("dabs", size(dabs)), ("touched", size(touched))])
        }
        "save" => {
            only(command, &["command", "path"])?;
            let path = text(command, "path")?;
            let saved = mesh.save_text();
            std::fs::write(path, &saved).map_err(|e| format!("could not write {path}: {e}"))?;
            object([("path", string(path)), ("bytes", size(saved.len()))])
        }
        "load" => {
            only(command, &["command", "path"])?;
            let path = text(command, "path")?;
            let read =
                std::fs::read_to_string(path).map_err(|e| format!("could not read {path}: {e}"))?;
            *mesh = Mesh::load_text(&read)?;
            object([
                ("path", string(path)),
                ("vertices", size(mesh.model.vertices.len())),
                ("faces", size(mesh.model.faces.len())),
                ("multires", genos_json::bool(mesh.multires.is_some())),
            ])
        }
        "probe" => {
            only(command, &["command", "at", "yaw", "pitch", "center"])?;
            let at: Vec<f64> = command
                .get("at")
                .and_then(Value::as_array)
                .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect());
            let [right, up] = at[..] else {
                return Err("at is [right, up] in world units from center".into());
            };
            let hit = mesh.probe(
                [right, up],
                number(command, "yaw", 0.0)?,
                number(command, "pitch", 0.0)?,
                vec3(command, "center", [0.0; 3])?,
            );
            match hit {
                None => object([("hit", genos_json::bool(false))]),
                Some(h) => object([
                    ("hit", genos_json::bool(true)),
                    ("point", array(h.point.iter().map(|x| float(*x)).collect())),
                    (
                        "normal",
                        array(h.normal.iter().map(|x| float(*x)).collect()),
                    ),
                    ("face", size(usize::try_from(h.face).unwrap_or(usize::MAX))),
                    ("part", h.part.map_or(Value::Null, string)),
                    ("distance", float(h.distance)),
                    ("front", genos_json::bool(h.front)),
                ]),
            }
        }
        "render_view" => {
            only(
                command,
                &[
                    "command", "yaw", "pitch", "center", "extent", "frame", "size", "png",
                    "normals", "radius",
                ],
            )?;
            let yaw = number(command, "yaw", 0.0)?;
            let pitch = number(command, "pitch", 0.0)?;
            let framed = match command
                .get("frame")
                .and_then(Value::as_str)
                .unwrap_or("all")
            {
                "all" => mesh.frame(&std::collections::BTreeSet::new(), yaw, pitch),
                "selection" => mesh.frame(&mesh.selection.vertices.clone(), yaw, pitch),
                "feature" => {
                    let at = vec3(command, "center", [0.0; 3])?;
                    let reach = number(command, "radius", 0.0)?;
                    if !(reach > 0.0 && reach.is_finite()) {
                        return Err("frame feature needs center and a radius above 0".into());
                    }
                    let near = mesh
                        .model
                        .vertices
                        .iter()
                        .filter(|(_, p)| crate::vec3::length(crate::vec3::sub(**p, at)) <= reach)
                        .map(|(v, _)| *v)
                        .collect();
                    let mut cam = mesh.frame(&near, yaw, pitch);
                    cam.center = at;
                    cam.extent = reach;
                    cam
                }
                other => return Err(format!("frame is all, selection or feature, not {other}")),
            };
            let camera = crate::shade::Camera {
                center: vec3(command, "center", framed.center)?,
                extent: number(command, "extent", framed.extent)?,
                ..framed
            };
            if !(camera.extent.is_finite() && camera.extent > 0.0) {
                return Err("extent is above zero".into());
            }
            let pixels = usize::try_from(count(command, "size", 768)?)
                .unwrap_or(768)
                .clamp(64, 2048);
            let headlight = match command
                .get("light")
                .and_then(Value::as_str)
                .unwrap_or("studio")
            {
                "studio" => false,
                "headlight" => true,
                other => return Err(format!("light is studio or headlight, not {other}")),
            };
            let shaded = mesh.shade(&camera, pixels, headlight);
            let path = text(command, "png")?;
            let normals = command.get("normals").and_then(Value::as_bool) == Some(true);
            std::fs::write(path, shaded.png(normals))
                .map_err(|e| format!("could not write {path}: {e}"))?;
            let covered = shaded.covered.iter().filter(|c| **c).count();
            object([
                ("png", string(path)),
                ("size", size(pixels)),
                ("yaw", float(camera.yaw)),
                ("pitch", float(camera.pitch)),
                (
                    "center",
                    array(camera.center.iter().map(|c| float(*c)).collect()),
                ),
                ("extent", float(camera.extent)),
                ("covered", size(covered)),
                ("backfacing", size(shaded.backfacing)),
            ])
        }
        "set_slot" => {
            only(
                command,
                &["command", "name", "order", "alternatives", "active"],
            )?;
            let alternatives = command
                .get("alternatives")
                .and_then(Value::as_array)
                .ok_or("alternatives is a list of part names")?
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_owned)
                        .ok_or("alternatives is a list of part names")
                })
                .collect::<Result<Vec<_>, _>>()?;
            mesh.set_slot(crate::layers::Slot {
                name: text(command, "name")?.to_owned(),
                order: count(command, "order", 0)?,
                alternatives,
                active: command
                    .get("active")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })?;
            slots_json(mesh)
        }
        "set_active" => {
            only(command, &["command", "slot", "part"])?;
            mesh.set_active(text(command, "slot")?, text(command, "part")?)?;
            slots_json(mesh)
        }
        "slots" => {
            only(command, &["command"])?;
            slots_json(mesh)
        }
        "layer_check" => {
            only(command, &["command", "reach"])?;
            let reports = mesh.layer_check_posed(number(command, "reach", 0.05)?)?;
            let failing = reports
                .iter()
                .filter(|r| !r.rest.vertices.is_empty() || r.worst_pose.is_some())
                .count();
            object([
                ("ok", Value::Bool(failing == 0)),
                ("pairs", array(reports.iter().map(pair_json).collect())),
            ])
        }
        "push_inside" => {
            only(command, &["command", "inner", "outer", "reach", "gap"])?;
            let moved = mesh.push_inside(
                text(command, "inner")?,
                text(command, "outer")?,
                number(command, "reach", 0.05)?,
                number(command, "gap", 0.002)?,
            )?;
            object([("moved", size(moved))])
        }
        _ => return Ok(None),
    };
    Ok(Some(reply))
}

fn penetration_json(p: &crate::layers::Penetration) -> Value {
    object([
        ("vertices", size(p.vertices.len())),
        ("max_depth", float((p.max_depth * 1e6).round() / 1e6)),
        (
            "sample",
            array(p.vertices.iter().take(16).map(|v| id(*v)).collect()),
        ),
        ("occluded_faces", size(p.occluded_faces.len())),
    ])
}

fn pair_json(r: &crate::layers::PairReport) -> Value {
    let mut pairs = vec![
        ("inner".to_owned(), string(&r.rest.inner)),
        ("outer".to_owned(), string(&r.rest.outer)),
        ("rest".to_owned(), penetration_json(&r.rest)),
        ("poses".to_owned(), size(r.poses)),
    ];
    if let Some((name, worst)) = &r.worst_pose {
        pairs.push(("worst_pose".to_owned(), string(name)));
        pairs.push(("worst".to_owned(), penetration_json(worst)));
    }
    Value::Object(pairs)
}

fn slots_json(mesh: &Mesh) -> Value {
    let mut slots: Vec<&crate::layers::Slot> = mesh.slots.values().collect();
    slots.sort_by(|a, b| (a.order, &a.name).cmp(&(b.order, &b.name)));
    array(
        slots
            .into_iter()
            .map(|s| {
                object([
                    ("name", string(&s.name)),
                    ("order", int(i64::from(s.order))),
                    (
                        "alternatives",
                        array(
                            s.alternatives
                                .iter()
                                .map(String::as_str)
                                .map(string)
                                .collect(),
                        ),
                    ),
                    ("active", s.active.as_deref().map_or(Value::Null, string)),
                ])
            })
            .collect(),
    )
}

/// The scoring window from `window`, `rows` and `bands`.
fn window_of(command: &Value) -> Result<crate::reference::Window, String> {
    let mut window = crate::reference::Window::default();
    if let Some(items) = command.get("window").and_then(Value::as_array) {
        let n: Vec<f64> = items.iter().filter_map(Value::as_f64).collect();
        let [u0, v0, u1, v1] = n[..] else {
            return Err("window is [u0, v0, u1, v1] in figure heights".to_owned());
        };
        if u1 <= u0 || v1 <= v0 {
            return Err("window needs u1 > u0 and v1 > v0".to_owned());
        }
        window.rect = [u0, v0, u1, v1];
    }
    window.rows = usize::try_from(count(command, "rows", 256)?)
        .unwrap_or(256)
        .clamp(8, 2048);
    window.bands = usize::try_from(count(command, "bands", 16)?).unwrap_or(16);
    Ok(window)
}
