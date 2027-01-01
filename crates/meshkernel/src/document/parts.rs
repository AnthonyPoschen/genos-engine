//! Document commands: parts.

#[allow(clippy::wildcard_imports, reason = "handlers share the parent's helpers")]
use super::*;

fn handle(mesh: &mut Mesh, name: &str, command: &Value, _lookup: &super::registry::Lookup<'_>) -> Result<Value, String> {
    run_parts(mesh, name, command)?.ok_or_else(|| format!("{name} is not a native command"))
}

const ADD_PART_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "parent", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "vertices", ty: super::registry::ParamType::Ids, required: false },
    super::registry::Param { name: "faces", ty: super::registry::ParamType::Ids, required: false },
];
const PART_ADD_VERTS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "vertices", ty: super::registry::ParamType::Ids, required: false },
];
const SEAM_ADD_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "a", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "b", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "ring", ty: super::registry::ParamType::Text, required: false },
];
const SEAM_REMOVE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
];
const SEAM_CHECK_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const SEAM_SELECT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
];
const RENAME_PART_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "to", ty: super::registry::ParamType::Text, required: false },
];
const SET_PART_PARENT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "parent", ty: super::registry::ParamType::Text, required: false },
];
const SET_PART_RELATION_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "relation", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "of", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "axis", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "w", ty: super::registry::ParamType::Number, required: false },
];
const SET_PART_COLOR_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "color", ty: super::registry::ParamType::Any, required: false },
];
const SET_PART_MATERIAL_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "material", ty: super::registry::ParamType::Any, required: false },
];
const REMOVE_PART_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
];
const PARTS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const PART_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "descendants", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "vertices", ty: super::registry::ParamType::Bool, required: false },
];
const INFLATE_PART_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "amount", ty: super::registry::ParamType::Number, required: false },
];

/// Part commands.
pub(super) static COMMANDS: &[super::registry::Command] = &[
    super::registry::Command { name: "add_part", params: ADD_PART_PARAMS, kind: super::registry::Kind::Create, lock: super::registry::LockRule::Subject, doc: "Add a named part from vertices, faces, or the selection.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "part_add_verts", params: PART_ADD_VERTS_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Add vertices to a named part.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "seam_add", params: SEAM_ADD_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Record a seam between two parts.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "seam_remove", params: SEAM_REMOVE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Remove a recorded part seam.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "seam_check", params: SEAM_CHECK_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "Check recorded part seams.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "seam_select", params: SEAM_SELECT_PARAMS, kind: super::registry::Kind::Select, lock: super::registry::LockRule::Subject, doc: "Select the vertices of a recorded part seam.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "rename_part", params: RENAME_PART_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Rename a part.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "set_part_parent", params: SET_PART_PARENT_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Set a part's parent.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "set_part_relation", params: SET_PART_RELATION_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Set a part relation: unique, mirror, or instance.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "set_part_color", params: SET_PART_COLOR_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Set a part colour, or null to take the parent.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "set_part_material", params: SET_PART_MATERIAL_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Set a part material recipe, or null to take the parent.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "remove_part", params: REMOVE_PART_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Remove a named part.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "parts", params: PARTS_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "List part names.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "part", params: PART_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "Summarise one part.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "inflate_part", params: INFLATE_PART_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Inflate a named part along its normals.", light: false, history: super::registry::History::None, handler: handle },
];


#[expect(
    clippy::too_many_lines,
    reason = "each arm is one command in a dispatch table"
)]
pub(super) fn run_parts(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Option<Value>, String> {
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
        "part_add_verts" => {
            only(command, &["command", "name", "vertices"])?;
            let vertices = if command.get("vertices").is_some() {
                ids(command, "vertices")?
            } else {
                mesh.selection.vertices.iter().copied().collect()
            };
            let added = mesh.part_add_vertices(text(command, "name")?, &vertices)?;
            object([("added", size(added))])
        }
        "seam_add" => {
            only(command, &["command", "name", "a", "b", "ring"])?;
            let ring = if command.get("ring").is_some() {
                ids(command, "ring")?
            } else {
                mesh.selection.vertices.iter().copied().collect()
            };
            let seam = mesh.add_part_seam(
                text(command, "name")?,
                text(command, "a")?,
                command.get("b").and_then(Value::as_str).unwrap_or(crate::part_seams::ROOT),
                &ring,
            )?;
            seam_json(seam)
        }
        "seam_remove" => {
            only(command, &["command", "name"])?;
            seam_json(&mesh.remove_part_seam(text(command, "name")?)?)
        }
        "seam_check" => {
            only(command, &["command"])?;
            seam_report(mesh)
        }
        "seam_select" => {
            only(command, &["command", "name"])?;
            let name = text(command, "name")?;
            let ring = mesh.part_seams.get(name).ok_or_else(|| format!("{name} is not a seam"))?.ring.clone();
            mesh.set_select_mode(crate::select::Mode::Vertex);
            mesh.selection.vertices = ring.into_iter().collect();
            mesh.selection.edges.clear();
            mesh.selection.faces.clear();
            selection_json(mesh, false)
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
        "set_part_color" => {
            only(command, &["command", "name", "color"])?;
            let part = text(command, "name")?;
            let color = match command.get("color") {
                None | Some(Value::Null) => None,
                Some(value) => {
                    let list = value.as_array().filter(|l| l.len() == 3).ok_or("color is [r, g, b], each 0 to 1, or null")?;
                    let mut c = [0.0; 3];
                    for (slot, v) in c.iter_mut().zip(list) {
                        *slot = v.as_f64().ok_or("color is [r, g, b], each 0 to 1, or null")?;
                    }
                    Some(c)
                }
            };
            mesh.set_part_color(part, color)?;
            object([("name", string(part.to_owned())), ("color", color.map_or(Value::Null, |c| array(c.iter().map(|v| float(*v)).collect())))])
        }
        "set_part_material" => {
            only(command, &["command", "name", "material"])?;
            let part = text(command, "name")?;
            let material = command.get("material").filter(|v| !v.is_null()).map(crate::parts::MaterialRef::from_json).transpose()?;
            mesh.set_part_material(part, material.clone())?;
            let faces = mesh.face_materials().values().filter(|m| Some(*m) == material.as_ref()).count();
            object([
                ("name", string(part.to_owned())),
                ("material", material.as_ref().map_or(Value::Null, crate::parts::MaterialRef::to_json)),
                ("faces", size(faces)),
            ])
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
        "inflate_part" => {
            only(command, &["command", "name", "amount"])?;
            let part = command
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{name} needs name"))?;
            changed(&mesh.inflate_part(part, number(command, "amount", 0.1)?)?)
        }
        _ => return Ok(None),
    }))
}

pub(super) fn relation_of(command: &Value) -> Result<crate::Relation, String> {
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

pub(super) fn part_json(summary: crate::PartSummary) -> Value {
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
        ("color", summary.color.map_or(Value::Null, |c| array(c.iter().map(|v| float(*v)).collect()))),
        ("material", summary.material.as_ref().map_or(Value::Null, crate::parts::MaterialRef::to_json)),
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

pub(super) type Picked = (
    std::collections::BTreeSet<u64>,
    std::collections::BTreeSet<[u64; 2]>,
    std::collections::BTreeSet<u64>,
);

pub(super) fn text<'a>(command: &'a Value, key: &str) -> Result<&'a str, String> {
    command
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{key} is text"))
}

pub(super) fn axis_of(command: &Value) -> Result<usize, String> {
    match command.get("axis").and_then(Value::as_str).unwrap_or("x") {
        "x" => Ok(0),
        "y" => Ok(1),
        "z" => Ok(2),
        other => Err(format!("axis is x, y or z, not {other}")),
    }
}

pub(super) fn pivot_of(command: &Value) -> Result<crate::select::Pivot, String> {
    match command.get("pivot") {
        None => Ok(crate::select::Pivot::Median),
        Some(Value::String(s)) if s == "median" => Ok(crate::select::Pivot::Median),
        Some(Value::String(s)) if s == "bounds" => Ok(crate::select::Pivot::Bounds),
        Some(Value::String(s)) if s == "origin" || s == "world_origin" => Ok(crate::select::Pivot::Point([0.0; 3])),
        Some(Value::Array(_)) => Ok(crate::select::Pivot::Point(vec3(
            command, "pivot", [0.0; 3],
        )?)),
        Some(other) => Err(format!(
            "pivot is median, bounds, origin (the world origin) or a point [x, y, z], not {}",
            genos_json::encode(other)
        )),
    }
}

/// Read `follow`: a strength (0 to 1, or `true` for 1), or an object with
/// `strength`, `min_dot`, `rings` and `exclude` (a saved selection or part
/// name whose vertices neither snap nor serve as targets).
pub(super) fn follow_of(mesh: &Mesh, command: &Value) -> Result<Option<crate::deform_ops::Follow>, String> {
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
pub(super) fn followed(mesh: &mut Mesh, command: &Value, op: impl FnOnce(&mut Mesh) -> Result<(), String>) -> Result<(), String> {
    let follow = follow_of(mesh, command)?;
    let before = follow.as_ref().map(|_| mesh.model.vertices.clone());
    op(mesh)?;
    if let (Some(follow), Some(before)) = (follow, before) {
        mesh.follow_surface(&before.into_iter().collect(), &follow)?;
    }
    Ok(())
}

pub(super) fn proportional_of(command: &Value) -> Result<Option<crate::select::Proportional>, String> {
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
pub(super) fn loop_edge(mesh: &Mesh, command: &Value) -> Result<[u64; 2], String> {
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
pub(super) fn select_path(mesh: &Mesh, command: &Value) -> Result<Picked, String> {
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

/// `select by group` (a group's vertices) and `by hidden_by` (skin faces a
/// closed part covers or sits in front of within `reach`).
fn pick_by_group(mesh: &Mesh, command: &Value, by: &str) -> Result<Option<Picked>, String> {
    use std::collections::BTreeSet;
    Ok(match by {
        "group" => Some(mesh.by_vertex({
            let members = mesh.group_members(text(command, "name")?)?;
            move |id, _| members.contains(&id)
        }, false)),
        "hidden_by" => {
            let faces = mesh.faces_hidden_by(text(command, "name")?, number(command, "reach", 0.0)?)?;
            let vertices = faces.iter().filter_map(|f| mesh.model.faces.get(f)).flatten().copied().collect();
            Some((vertices, BTreeSet::new(), faces))
        }
        _ => None,
    })
}

pub(super) fn select_set(mesh: &Mesh, command: &Value) -> Result<Picked, String> {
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
    if let Some(picked) = pick_by_group(mesh, command, by)? { return Ok(picked); }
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

pub(super) fn checkpoint_json(mesh: &Mesh) -> Value {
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

/// The reply to `checkpoint`: the one just made and how many there are.
/// `checkpoint_list` gives them all; a long session has dozens, and every
/// checkpoint replying with all of them filled an agent's context.
pub(super) fn checkpoint_made_json(mesh: &Mesh) -> Value {
    let full = checkpoint_json(mesh);
    let all = full.get("checkpoints").and_then(Value::as_array).map_or(&[][..], |a| a);
    let current = mesh.current_checkpoint.as_deref();
    let made = all
        .iter()
        .find(|e| e.get("name").and_then(Value::as_str) == current)
        .cloned()
        .unwrap_or(Value::Null);
    object([
        ("current", full.get("current").cloned().unwrap_or(Value::Null)),
        ("checkpoint", made),
        ("count", size(all.len())),
    ])
}

pub(super) fn selection_json(mesh: &Mesh, with_ids: bool) -> Value {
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

pub(super) fn with_selection(mesh: &Mesh, change: &Change) -> Value {
    let mut reply = changed(change);
    if let Value::Object(pairs) = &mut reply {
        pairs.push(("selection".to_owned(), selection_json(mesh, false)));
    }
    reply
}

pub(super) fn seam_json(seam: &crate::part_seams::PartSeam) -> Value {
    object([
        ("name", string(seam.name.clone())),
        ("sides", array(seam.sides.iter().map(|s| string(s.clone())).collect())),
        ("ring", size(seam.ring.len())),
    ])
}

/// Every seam with its faults; `ok` is false when a seam is broken or
/// mismatched. An `open` seam (one side not built yet) is listed but passes.
pub(super) fn seam_report(mesh: &Mesh) -> Value {
    let faults = mesh.seam_faults();
    let seams = mesh
        .part_seams
        .values()
        .map(|seam| {
            let mine: Vec<Value> = faults
                .iter()
                .filter(|f| f.seam == seam.name)
                .map(|f| object([("kind", string(f.kind)), ("detail", string(f.detail.clone()))]))
                .collect();
            let mut v = seam_json(seam);
            if let Value::Object(pairs) = &mut v {
                pairs.push(("faults".to_owned(), array(mine)));
            }
            v
        })
        .collect();
    let ok = faults.iter().all(|f| f.kind == "open");
    object([("ok", Value::Bool(ok)), ("seams", array(seams))])
}
