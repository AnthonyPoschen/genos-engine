//! Document command: `group`, the vertex groups and the lock.

#[allow(clippy::wildcard_imports, reason = "handlers share the parent's helpers")]
use super::*;
use super::registry::{Command, History, Kind, LockRule, Lookup, Param, ParamType};
use std::collections::{BTreeMap, BTreeSet};

const PARAMS: &[Param] = &[
    Param { name: "command", ty: ParamType::Text, required: true },
    Param { name: "op", ty: ParamType::Text, required: true },
    Param { name: "name", ty: ParamType::Text, required: false },
    Param { name: "from", ty: ParamType::Object, required: false },
    Param { name: "weight", ty: ParamType::Number, required: false },
    Param { name: "rings", ty: ParamType::Integer, required: false },
    Param { name: "outward", ty: ParamType::Bool, required: false },
    Param { name: "min_vertices", ty: ParamType::Integer, required: false },
    Param { name: "to", ty: ParamType::Text, required: false },
    Param { name: "names", ty: ParamType::Any, required: false },
    Param { name: "axis", ty: ParamType::Text, required: false },
    Param { name: "tolerance", ty: ParamType::Number, required: false },
    Param { name: "keep", ty: ParamType::Text, required: false },
    Param { name: "weld", ty: ParamType::Number, required: false },
    Param { name: "vertices", ty: ParamType::Ids, required: false },
    Param { name: "factor", ty: ParamType::Number, required: false },
    Param { name: "repeat", ty: ParamType::Integer, required: false },
];

fn handle(mesh: &mut Mesh, _name: &str, command: &Value, _lookup: &Lookup<'_>) -> Result<Value, String> {
    run_group(mesh, command)
}

/// `group`: vertex groups and the lock. Only `stitch` is lock-subject.
pub(super) const COMMAND: Command = Command {
    name: "group",
    params: PARAMS,
    kind: Kind::Edit,
    lock: LockRule::SubjectWhenOp(&["stitch"]),
    doc: "Define, combine, grow, lock and stitch named vertex groups.",
    light: false, history: History::None, handler: handle,
};

fn names_of(command: &Value, key: &str) -> Result<Vec<String>, String> {
    match command.get(key) {
        Some(Value::String(s)) => Ok(vec![s.clone()]),
        Some(Value::Array(a)) => a.iter().map(|v| v.as_str().map(str::to_owned).ok_or_else(|| format!("{key} is group names"))).collect(),
        _ => Err(format!("give {key}: a group name or a list of names")),
    }
}


/// A group-scope `within`: a name or a list of names. Objects, booleans and
/// numbers belong to other commands (notably `unwrap_uvs` limits) and are
/// not a scope.
pub(super) fn group_scope(command: &Value) -> Result<Option<Vec<String>>, String> {
    Ok(match command.get("within") {
        Some(Value::String(name)) => Some(vec![name.clone()]),
        Some(Value::Array(names)) => {
            let mut out = Vec::new();
            for name in names {
                out.push(name.as_str().map(str::to_owned).ok_or("within is a group name or a list of names")?);
            }
            if out.is_empty() {
                return Err("within needs at least one group name".into());
            }
            Some(out)
        }
        Some(Value::Object(_) | Value::Bool(_) | Value::Number(_) | Value::Null) | None => None,
    })
}

/// The vertices a `from` spec names: selection, part, group, geodesic seed
/// and distance, inside a loop, sphere, box or ids.
fn from_spec(mesh: &Mesh, command: &Value) -> Result<BTreeSet<u64>, String> {
    let Some(spec) = command.get("from") else {
        return Ok(mesh.selection.vertices.clone());
    };
    let keys = ["selection", "part", "group", "geodesic", "inside_loop", "sphere", "box", "ids"];
    let given: Vec<&str> = keys.iter().copied().filter(|k| spec.get(k).is_some()).collect();
    let [key] = given[..] else {
        return Err("from takes exactly one of: selection, part, group, geodesic, inside_loop, sphere, box, ids".into());
    };
    let inner = &spec.get(key).cloned().unwrap_or(Value::Null);
    let seed_of = |v: &Value| -> Result<u64, String> {
        if let Some(id) = v.get("seed").and_then(Value::as_u64) {
            return Ok(id);
        }
        let at = vec3(v, "point", [0.0; 3])?;
        mesh.model
            .vertices
            .iter()
            .min_by(|a, b| crate::vec3::length(crate::vec3::sub(*a.1, at)).total_cmp(&crate::vec3::length(crate::vec3::sub(*b.1, at))))
            .map(|(id, _)| *id)
            .ok_or_else(|| "the mesh has no vertices".to_owned())
    };
    Ok(match key {
        "selection" => mesh.selection.vertices.clone(),
        "part" => mesh.part_vertices(inner.as_str().ok_or("part is a part name")?, true)?,
        "group" => mesh.group_members(inner.as_str().ok_or("group is a group name")?)?,
        "geodesic" => mesh.geodesic_ball(seed_of(inner)?, number(inner, "distance", 0.0)?),
        "inside_loop" => mesh.inside_loop(&mesh.selection.vertices, seed_of(inner)?)?,
        "sphere" => {
            let (c, r) = (vec3(inner, "center", [0.0; 3])?, number(inner, "radius", 0.0)?);
            mesh.model.vertices.iter().filter(|(_, p)| crate::vec3::length(crate::vec3::sub(**p, c)) <= r).map(|(v, _)| *v).collect()
        }
        "box" => {
            let (lo, hi) = (vec3(inner, "min", [0.0; 3])?, vec3(inner, "max", [0.0; 3])?);
            mesh.model.vertices.iter().filter(|(_, p)| (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k])).map(|(v, _)| *v).collect()
        }
        _ => ids(spec, "ids")?.into_iter().filter(|v| mesh.model.vertices.contains_key(v)).collect(),
    })
}

/// `group {op, name, ...}`: define, combine, grow, soften, clean, inspect,
/// lock and unlock. Groups are ad hoc: make what the current edit needs.
#[expect(clippy::too_many_lines, reason = "each arm is one op in a dispatch table")]
pub(super) fn run_group(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    let op = text(command, "op")?;
    let name = command.get("name").and_then(Value::as_str).unwrap_or("");
    let need = || if name.is_empty() { Err(format!("group {op} needs name")) } else { Ok(()) };
    Ok(match op {
        "set" | "add" | "subtract" | "intersect" => {
            only(command, &["command", "op", "name", "from", "weight"])?;
            need()?;
            let picked = from_spec(mesh, command)?;
            let weight = number(command, "weight", 1.0)?.clamp(0.0, 1.0);
            let old: BTreeMap<u64, f64> = mesh.groups.get(name).cloned().unwrap_or_default();
            let new: BTreeMap<u64, f64> = match op {
                "set" => picked.iter().map(|v| (*v, weight)).collect(),
                "add" => {
                    let mut g = old;
                    g.extend(picked.iter().map(|v| (*v, weight)));
                    g
                }
                "subtract" => old.into_iter().filter(|(v, _)| !picked.contains(v)).collect(),
                _ => old.into_iter().filter(|(v, _)| picked.contains(v)).collect(),
            };
            mesh.groups.insert(name.to_owned(), new);
            mesh.group_summary(name)?
        }
        "grow" | "shrink" => {
            only(command, &["command", "op", "name", "rings"])?;
            need()?;
            let rings = i32::try_from(count(command, "rings", 1)?).unwrap_or(1);
            let set = mesh.group_members(name)?;
            let rings = if op == "grow" { rings } else { -rings };
            let grown = mesh.grow_set(&set, rings);
            mesh.groups.insert(name.to_owned(), grown.into_iter().map(|v| (v, 1.0)).collect());
            mesh.group_summary(name)?
        }
        "soften" => {
            only(command, &["command", "op", "name", "rings", "outward"])?;
            need()?;
            let rings = count(command, "rings", 2)?;
            mesh.group_soften(name, rings, command.get("outward").and_then(Value::as_bool) == Some(true))?;
            mesh.group_summary(name)?
        }
        "cleanup" => {
            only(command, &["command", "op", "name", "min_vertices"])?;
            need()?;
            let dropped = mesh.group_drop_islands(name, usize::try_from(count(command, "min_vertices", 4)?).unwrap_or(4))?;
            let mut summary = mesh.group_summary(name)?;
            if let Value::Object(pairs) = &mut summary {
                pairs.push(("dropped".into(), size(dropped)));
            }
            summary
        }
        "info" => {
            only(command, &["command", "op", "name"])?;
            need()?;
            mesh.group_summary(name)?
        }
        "list" => {
            only(command, &["command", "op"])?;
            let rows: Vec<Value> = mesh
                .groups
                .iter()
                .map(|(n, g)| {
                    object([
                        ("name", string(n.clone())),
                        ("vertices", size(g.values().filter(|w| **w > 0.0).count())),
                        ("components", size(mesh.vertex_components(&g.iter().filter(|(_, w)| **w > 0.0).map(|(v, _)| *v).collect()).len())),
                        ("active", genos_json::bool(mesh.active_groups.contains(n))),
                    ])
                })
                .collect();
            object([("groups", array(rows)), ("active", array(mesh.active_groups.iter().map(|n| string(n.clone())).collect()))])
        }
        "rename" => {
            only(command, &["command", "op", "name", "to"])?;
            need()?;
            let to = text(command, "to")?;
            if mesh.groups.contains_key(to) {
                return Err(format!("{to} is already a group"));
            }
            let g = mesh.groups.remove(name).ok_or_else(|| format!("{name} is not a group"))?;
            mesh.groups.insert(to.to_owned(), g);
            for a in &mut mesh.active_groups {
                if a == name {
                    to.clone_into(a);
                }
            }
            object([("renamed", string(to))])
        }
        "delete" => {
            only(command, &["command", "op", "name"])?;
            need()?;
            mesh.groups.remove(name).ok_or_else(|| format!("{name} is not a group"))?;
            mesh.active_groups.retain(|a| a != name);
            object([("groups", size(mesh.groups.len()))])
        }
        "lock" => {
            only(command, &["command", "op", "names"])?;
            let names = names_of(command, "names")?;
            mesh.group_union(&names)?;
            mesh.active_groups = names;
            object([("active", array(mesh.active_groups.iter().map(|n| string(n.clone())).collect()))])
        }
        "unlock" => {
            only(command, &["command", "op"])?;
            mesh.active_groups.clear();
            object([("active", array(vec![]))])
        }
        "mirror" => {
            only(command, &["command", "op", "name", "axis", "tolerance"])?;
            need()?;
            mesh.group_members(name)?;
            if command.get("axis").and_then(Value::as_str) == Some("off") {
                mesh.group_mirror.remove(name);
            } else {
                let axis = match command.get("axis").and_then(Value::as_str) {
                    Some("x") => 0,
                    Some("y") => 1,
                    Some("z") => 2,
                    _ => return Err("mirror axis is x, y, z or off".into()),
                };
                mesh.group_mirror.insert(name.to_owned(), crate::group_mirror::Mirror { axis, tolerance: number(command, "tolerance", 1e-4)? });
            }
            mesh.group_summary(name)?
        }
        "live_mirror" => {
            only(command, &["command", "op", "axis", "keep", "weld"])?;
            if command.get("axis").and_then(Value::as_str) == Some("off") {
                mesh.live_mirror = None;
                return Ok(object([("live_mirror", Value::Null)]));
            }
            let axis = match command.get("axis").and_then(Value::as_str) {
                Some("x") => 0,
                Some("y") => 1,
                Some("z") => 2,
                _ => return Err("live_mirror axis is x, y, z or off".into()),
            };
            let live = crate::group_mirror::LiveMirror {
                axis,
                keep_positive: command.get("keep").and_then(Value::as_str).unwrap_or("+") != "-",
                weld: number(command, "weld", 1e-4)?,
            };
            mesh.rebuild_live_mirror(live)?;
            mesh.live_mirror = Some(live);
            mesh.prune_selection();
            mesh.prune_groups();
            object([("live_mirror", string("on")), ("vertices", size(mesh.model.vertices.len()))])
        }
        "apply" => {
            only(command, &["command", "op"])?;
            mesh.live_mirror.take().ok_or("there is no live mirror to apply")?;
            object([("live_mirror", Value::Null), ("note", string("both halves are now ordinary geometry; edit them freely"))])
        }
        "of" => {
            only(command, &["command", "op", "vertices"])?;
            let rows: Vec<Value> = ids(command, "vertices")?
                .into_iter()
                .map(|v| {
                    let inside: Vec<Value> = mesh
                        .groups
                        .iter()
                        .filter_map(|(n, g)| g.get(&v).map(|w| object([("group", string(n.clone())), ("weight", float(*w))])))
                        .collect();
                    object([("vertex", id(v)), ("groups", array(inside))])
                })
                .collect();
            object([("vertices", array(rows))])
        }
        "stitch" => {
            only(command, &["command", "op", "name", "rings", "factor", "repeat"])?;
            need()?;
            let set = mesh.group_members(name)?;
            let rings = i32::try_from(count(command, "rings", 1)?).unwrap_or(1);
            let strip: BTreeSet<u64> = mesh.grow_set(&set, rings).difference(&mesh.grow_set(&set, -rings)).copied().collect();
            let before = mesh.model.vertices.clone();
            mesh.tangential_relax(&strip, number(command, "factor", 0.5)?, count(command, "repeat", 10)?);
            let moved = strip.iter().filter(|v| before.get(v) != mesh.model.vertices.get(v)).count();
            object([("strip", size(strip.len())), ("moved", size(moved))])
        }
        other => return Err(format!("group op is set, add, subtract, intersect, grow, shrink, soften, cleanup, info, list, rename, delete, lock, unlock, of, stitch, mirror, live_mirror or apply, not {other}")),
    })
}
