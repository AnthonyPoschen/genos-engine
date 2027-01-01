//! Document commands for rigging, skin weights, twist bones, and corrective shapes.

use std::collections::BTreeMap;

use genos_meshcheck::model::{BoneDriver, CorrectiveShape, Driver};

use crate::skin::WeightMethod;

#[allow(clippy::wildcard_imports, reason = "handlers share the parent's helpers")]
use super::*;

fn handle(mesh: &mut Mesh, name: &str, command: &Value, _lookup: &super::registry::Lookup<'_>) -> Result<Value, String> {
    run(mesh, name, command)?.ok_or_else(|| format!("{name} is not a native command"))
}

const ADD_BONE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "parent", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "position", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "tail", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "dqs_blend", ty: super::registry::ParamType::Number, required: false },
];
const SET_BONE_PARENT_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "parent", ty: super::registry::ParamType::Text, required: false },
];
const MOVE_BONE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "position", ty: super::registry::ParamType::Vec3, required: false },
    super::registry::Param { name: "tail", ty: super::registry::ParamType::Vec3, required: false },
];
const RENAME_BONE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "to", ty: super::registry::ParamType::Text, required: false },
];
const SET_WEIGHTS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "vertices", ty: super::registry::ParamType::Ids, required: false },
    super::registry::Param { name: "weights", ty: super::registry::ParamType::Any, required: false },
];
const TRANSFER_WEIGHTS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "from", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "to", ty: super::registry::ParamType::Text, required: false },
];
const AUTO_WEIGHTS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "vertices", ty: super::registry::ParamType::Ids, required: false },
    super::registry::Param { name: "count", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "method", ty: super::registry::ParamType::Text, required: false },
];
const SMOOTH_WEIGHTS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "vertices", ty: super::registry::ParamType::Ids, required: false },
    super::registry::Param { name: "steps", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "strength", ty: super::registry::ParamType::Number, required: false },
];
const LOCK_PART_BONE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "bone", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "descendants", ty: super::registry::ParamType::Bool, required: false },
];
const ADD_TWIST_BONES_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];
const ADD_CORRECTIVE_SHAPE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "driver", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "bone", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "axis", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "axis_index", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "trigger_deg", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "falloff_deg", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "deltas", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "base", ty: super::registry::ParamType::Text, required: false },
];
const RECORD_SLOT_SHAPE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "name", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "base", ty: super::registry::ParamType::Text, required: false },
];
const CORRECTIVES_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
];

/// Rig commands.
pub(super) static COMMANDS: &[super::registry::Command] = &[
    super::registry::Command { name: "add_bone", params: ADD_BONE_PARAMS, kind: super::registry::Kind::Create, lock: super::registry::LockRule::Subject, doc: "Add a bone at rest.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "set_bone_parent", params: SET_BONE_PARENT_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Give a bone a new parent.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "move_bone", params: MOVE_BONE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Move a bone's rest position or tail.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "rename_bone", params: RENAME_BONE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Rename a bone and keep its weights.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "set_weights", params: SET_WEIGHTS_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Set explicit skin weights.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "transfer_weights", params: TRANSFER_WEIGHTS_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Transfer weights from one part to another.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "auto_weights", params: AUTO_WEIGHTS_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Compute automatic skin weights.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "smooth_weights", params: SMOOTH_WEIGHTS_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Smooth skin weights.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "lock_part_bone", params: LOCK_PART_BONE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Lock a part to one bone.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "add_twist_bones", params: ADD_TWIST_BONES_PARAMS, kind: super::registry::Kind::Create, lock: super::registry::LockRule::Subject, doc: "Add humanoid twist bones.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "add_corrective_shape", params: ADD_CORRECTIVE_SHAPE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Add a corrective shape.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "record_slot_shape", params: RECORD_SLOT_SHAPE_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Record a slot shape from a sculpt.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "correctives", params: CORRECTIVES_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "List corrective shapes and their drivers.", light: false, history: super::registry::History::None, handler: handle },
];


pub(super) fn run(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Option<Value>, String> {
    Ok(Some(match name {
        "add_bone" => add_bone_cmd(mesh, command)?,
        "set_bone_parent" => set_bone_parent_cmd(mesh, command)?,
        "move_bone" => move_bone_cmd(mesh, command)?,
        "rename_bone" => {
            only(command, &["command", "name", "to"])?;
            let weights = mesh.rename_bone(text(command, "name")?, text(command, "to")?)?;
            object([("name", string(text(command, "to")?.to_owned())), ("weights", size(weights))])
        }
        "set_weights" => set_weights_cmd(mesh, command)?,
        "transfer_weights" => {
            only(command, &["command", "from", "to"])?;
            let given = mesh.transfer_weights(text(command, "from")?, text(command, "to")?)?;
            object([("weighted", size(given))])
        }
        "auto_weights" => auto_weights_cmd(mesh, command)?,
        "smooth_weights" => smooth_weights_cmd(mesh, command)?,
        "lock_part_bone" => lock_part_bone_cmd(mesh, command)?,
        "add_twist_bones" => {
            only(command, &["command"])?;
            let added = mesh.humanoid_twist_bones()?;
            object([
                ("added", array(added.into_iter().map(string).collect())),
                ("bones", size(mesh.model.bones.len())),
            ])
        }
        "add_corrective_shape" => add_corrective_shape_cmd(mesh, command)?,
        "record_slot_shape" => record_slot_shape_cmd(mesh, command)?,
        "correctives" => {
            only(command, &["command"])?;
            object([("correctives", correctives_json(mesh))])
        }
        _ => return Ok(None),
    }))
}

fn add_bone_cmd(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(
        command,
        &["command", "name", "parent", "position", "tail", "dqs_blend"],
    )?;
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
    if command.get("dqs_blend").is_some() {
        let blend = number(command, "dqs_blend", 1.0)?;
        mesh.set_bone_dqs_blend(name, blend)?;
    }
    Ok(object([("bones", size(mesh.model.bones.len()))]))
}

fn set_bone_parent_cmd(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "name", "parent"])?;
    let name = text(command, "name")?;
    let parent = match command.get("parent") {
        None | Some(Value::Null) => None,
        Some(p) => Some(p.as_str().ok_or("parent is a bone name, or null for a root")?),
    };
    mesh.set_bone_parent(name, parent)?;
    Ok(object([
        ("name", string(name.to_owned())),
        ("parent", parent.map_or(Value::Null, |p| string(p.to_owned()))),
    ]))
}

fn move_bone_cmd(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "name", "position", "tail"])?;
    let name = text(command, "name")?;
    let position = vec3(command, "position", [0.0; 3])?;
    let tail = if command.get("tail").is_some() {
        Some(vec3(command, "tail", [0.0; 3])?)
    } else {
        None
    };
    mesh.move_bone(name, position, tail)?;
    Ok(object([("name", string(name.to_owned()))]))
}

fn set_weights_cmd(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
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
    let vertices = if command.get("vertices").is_some() {
        ids(command, "vertices")?
    } else {
        mesh.selection.vertices.iter().copied().collect()
    };
    if vertices.is_empty() {
        return Err("set_weights needs vertices, or a selection".into());
    }
    mesh.set_weights(&vertices, &list)?;
    Ok(object([("vertices", size(vertices.len()))]))
}

fn auto_weights_cmd(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "vertices", "count", "method"])?;
    let vertices = if command.get("vertices").is_some() {
        ids(command, "vertices")?
    } else {
        Vec::new()
    };
    let (method, method_name) = match command.get("method") {
        None | Some(Value::Null) => (WeightMethod::Heat, "heat"),
        Some(v) => match v.as_str() {
            Some("heat") => (WeightMethod::Heat, "heat"),
            Some("distance") => (WeightMethod::Distance, "distance"),
            _ => return Err("auto_weights method must be \"heat\" or \"distance\"".into()),
        },
    };
    let done = mesh.auto_weights_with(
        &vertices,
        usize::try_from(count(command, "count", 2)?).unwrap_or(0),
        method,
    )?;
    Ok(object([
        ("weighted", size(done)),
        ("method", string(method_name)),
    ]))
}

fn smooth_weights_cmd(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "vertices", "steps", "strength"])?;
    let vertices = if command.get("vertices").is_some() {
        ids(command, "vertices")?
    } else if !mesh.selection.vertices.is_empty() {
        mesh.selection.vertices.iter().copied().collect()
    } else {
        Vec::new()
    };
    let steps = usize::try_from(count(command, "steps", 1)?).unwrap_or(1);
    let strength = number(command, "strength", 0.5)?;
    let done = mesh.smooth_weights(&vertices, steps, strength)?;
    Ok(object([("smoothed", size(done))]))
}

fn lock_part_bone_cmd(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "part", "bone", "descendants"])?;
    let part = text(command, "part")?;
    let bone = text(command, "bone")?;
    let descendants = command
        .get("descendants")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let locked = mesh.lock_part_bone(part, bone, descendants)?;
    Ok(object([
        ("part", string(part)),
        ("bone", string(bone)),
        ("locked", size(locked)),
    ]))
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
    let list = value
        .as_array()
        .ok_or("axis is [x, y, z], 0..2, or \"x\"/\"y\"/\"z\"")?;
    match list
        .iter()
        .map(Value::as_f64)
        .collect::<Option<Vec<f64>>>()
        .as_deref()
    {
        Some(&[x, y, z]) => Ok([x, y, z]),
        _ => Err("axis is [x, y, z], 0..2, or \"x\"/\"y\"/\"z\"".into()),
    }
}

fn parse_deltas(value: &Value) -> Result<BTreeMap<u64, [f64; 3]>, String> {
    let mut deltas = BTreeMap::new();
    match value {
        Value::Array(items) => {
            for item in items {
                let row = item
                    .as_array()
                    .filter(|r| r.len() == 4)
                    .ok_or("each delta entry is [vertex, dx, dy, dz]")?;
                let vid = row[0].as_u64().ok_or("delta vertex id is a whole number")?;
                let d = [
                    row[1].as_f64().ok_or("delta dx is a number")?,
                    row[2].as_f64().ok_or("delta dy is a number")?,
                    row[3].as_f64().ok_or("delta dz is a number")?,
                ];
                deltas.insert(vid, d);
            }
        }
        Value::Object(pairs) => {
            for (k, v) in pairs {
                let vid: u64 = k
                    .parse()
                    .map_err(|_| format!("delta vertex id {k:?} is not a whole number"))?;
                let arr = v
                    .as_array()
                    .filter(|r| r.len() == 3)
                    .ok_or("each delta value is [dx, dy, dz]")?;
                let d = [
                    arr[0].as_f64().ok_or("delta dx is a number")?,
                    arr[1].as_f64().ok_or("delta dy is a number")?,
                    arr[2].as_f64().ok_or("delta dz is a number")?,
                ];
                deltas.insert(vid, d);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            return Err(
                "deltas is an object {\"id\": [dx, dy, dz]} or list [[id, dx, dy, dz]]".into(),
            );
        }
    }
    Ok(deltas)
}

fn add_corrective_shape_cmd(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(
        command,
        &[
            "command",
            "name",
            "driver",
            "bone",
            "axis",
            "axis_index",
            "trigger_deg",
            "falloff_deg",
            "deltas",
            "base",
        ],
    )?;
    let name = text(command, "name")?.to_owned();
    let driver = match command.get("driver").and_then(Value::as_str) {
        Some("slots") => {
            if let Some(extra) = ["bone", "axis", "axis_index", "trigger_deg", "falloff_deg"].into_iter().find(|k| command.get(k).is_some()) {
                return Err(format!("a slot shape is driven by slot options; it takes no {extra}"));
            }
            Driver::Slots
        }
        None | Some("bone") => {
            let bone = text(command, "bone")?.to_owned();
            let axis_val = command
                .get("axis")
                .or_else(|| command.get("axis_index"))
                .ok_or("add_corrective_shape needs axis or axis_index")?;
            let axis = parse_axis(axis_val)?;
            let trigger_deg = command
                .get("trigger_deg")
                .and_then(Value::as_f64)
                .ok_or("add_corrective_shape needs trigger_deg")?;
            let falloff_deg = command
                .get("falloff_deg")
                .and_then(Value::as_f64)
                .unwrap_or_else(|| trigger_deg.abs() * 0.5);
            Driver::Bone(BoneDriver { bone, axis, trigger_deg, falloff_deg })
        }
        Some(other) => return Err(format!("driver is bone or slots, not {other}")),
    };
    // `base`: record the offsets from a sculpt since that checkpoint, as
    // record_slot_shape does; the rest pose goes back to the checkpoint.
    if let Some(base) = command.get("base") {
        if command.get("deltas").is_some() {
            return Err("give deltas or base, not both".into());
        }
        let base = base.as_str().ok_or("base names a checkpoint")?;
        let recorded = mesh.record_corrective(&name, base, driver)?;
        return Ok(object([
            ("name", string(name)),
            ("vertices", size(recorded.vertices)),
            ("max_offset", float(recorded.max_offset)),
            ("correctives", size(mesh.model.correctives.len())),
        ]));
    }
    let deltas = parse_deltas(
        command
            .get("deltas")
            .ok_or("add_corrective_shape needs deltas, or base (a checkpoint to record from)")?,
    )?;
    let vert_count = deltas.len();
    mesh.add_corrective_shape(CorrectiveShape { name: name.clone(), driver, deltas })?;
    Ok(object([
        ("name", string(name)),
        ("vertices", size(vert_count)),
        ("correctives", size(mesh.model.correctives.len())),
    ]))
}

fn record_slot_shape_cmd(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "name", "base"])?;
    let name = text(command, "name")?.to_owned();
    let recorded = mesh.record_slot_shape(&name, text(command, "base")?)?;
    Ok(object([
        ("name", string(name)),
        ("vertices", size(recorded.vertices)),
        ("max_offset", float(recorded.max_offset)),
        ("correctives", size(mesh.model.correctives.len())),
    ]))
}

/// Every corrective shape: its name, driver and vertex count.
fn correctives_json(mesh: &Mesh) -> Value {
    array(
        mesh.model
            .correctives
            .iter()
            .map(|c| {
                let driver = match &c.driver {
                    Driver::Bone(d) => object([("kind", string("bone")), ("bone", string(d.bone.clone())), ("trigger_deg", float(d.trigger_deg))]),
                    Driver::Slots => object([("kind", string("slots"))]),
                };
                object([("name", string(c.name.clone())), ("driver", driver), ("vertices", size(c.deltas.len()))])
            })
            .collect(),
    )
}
