//! Document commands: the view helpers for `select`. A posed or filtered
//! copy for a render, the worn options, clip sets and limit lines.

#[allow(clippy::wildcard_imports, reason = "handlers share the parent's helpers")]
use super::*;

/// `wear`: slot name to option name (`none` for no option), over the active options.
pub(super) fn wear_choices(command: &Value) -> Result<std::collections::BTreeMap<String, String>, String> {
    match command.get("wear") {
        None | Some(Value::Null) => Ok(std::collections::BTreeMap::new()),
        Some(Value::Object(pairs)) => pairs
            .iter()
            .map(|(slot, option)| option.as_str().map(|o| (slot.clone(), o.to_owned())).ok_or_else(|| format!("wear: {slot} names an option")))
            .collect(),
        Some(_) => Err("wear is an object of slot name to option name".into()),
    }
}

/// What the equipped options do: per region its hidden face count, the
/// weight of each slot shape, and the slot shapes no option drives.
pub(super) fn worn_json(mesh: &Mesh, choices: &std::collections::BTreeMap<String, String>) -> Value {
    let regions = mesh.hidden_regions(choices);
    let weights = mesh.shape_weights(choices);
    let hidden: usize = regions.values().map(Vec::len).sum();
    object([
        ("hidden_faces", size(hidden)),
        ("regions", Value::Object(regions.into_iter().map(|(r, f)| (r, size(f.len()))).collect())),
        ("shapes", Value::Object(weights.into_iter().map(|(s, w)| (s, float(w))).collect())),
        ("slot_shapes", array(mesh.slot_shape_names().into_iter().map(string).collect())),
    ])
}

/// Copy posed by `clip`/`time` and filtered by `part` and/or `hide_slots`, so
/// a render can inspect the bare body or one layer without editing the mesh.
pub(super) fn view_copy(mesh: &Mesh, command: &Value) -> Result<Option<Mesh>, String> {
    let posed = posed_copy(mesh, command)?;
    let has_part = command.get("part").is_some();
    let has_hide = command.get("hide_slots").is_some();
    let worn = match command.get("worn") {
        None | Some(Value::Bool(false)) => false,
        Some(Value::Bool(true)) => true,
        Some(_) => return Err("worn is true or false".into()),
    };
    if !has_part && !has_hide && !worn {
        return Ok(posed);
    }
    let mut copy = posed.unwrap_or_else(|| mesh.clone());
    let keep: Option<std::collections::BTreeSet<u64>> = match command.get("part") {
        None => None,
        Some(Value::String(name)) => Some(copy.part_vertices(name, true)?),
        Some(Value::Array(items)) => {
            let mut set = std::collections::BTreeSet::new();
            for item in items {
                let name = item.as_str().ok_or("part is a part name or a list of part names")?;
                set.extend(copy.part_vertices(name, true)?);
            }
            Some(set)
        }
        Some(_) => return Err("part is a part name or a list of part names".into()),
    };
    let mut hide = std::collections::BTreeSet::new();
    if let Some(slots) = command.get("hide_slots") {
        let items = slots
            .as_array()
            .ok_or("hide_slots is a list of slot names")?;
        for item in items {
            let slot_name = item.as_str().ok_or("each hide_slots entry is a slot name")?;
            let slot = copy
                .slots
                .get(slot_name)
                .ok_or_else(|| format!("no slot {slot_name}"))?
                .clone();
            for part in slot.all_parts() {
                if let Ok(verts) = copy.part_vertices(&part, true) {
                    hide.extend(verts);
                }
            }
        }
    }
    // Worn: the faces the equipped options hide are not drawn; a slot in
    // hide_slots equips nothing, so its hides do not apply.
    let mut unworn: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    if let Some(Value::Array(items)) = command.get("hide_slots") {
        unworn.extend(items.iter().filter_map(Value::as_str).map(|s| (s.to_owned(), "none".to_owned())));
    }
    let covered = if worn { copy.hidden_faces(&unworn) } else { std::collections::BTreeSet::new() };
    copy.model.faces.retain(|id, _| !covered.contains(id));
    if worn {
        // Only the active options' parts are drawn, and at rest their slot
        // shapes are on (a posed copy has them from the clip sampling).
        let mut layered = std::collections::BTreeSet::new();
        for (_, part) in copy.active_layers() {
            layered.extend(copy.part_faces(&part).unwrap_or_default());
        }
        copy.model.faces.retain(|id, _| layered.contains(id));
        if command.get("clip").is_none() {
            let none = std::collections::BTreeMap::new();
            let rest = copy.worn_rest(&copy.shape_weights(&none)).into_owned();
            copy.model.vertices = rest;
        }
    }
    copy.model.faces.retain(|_, corners| {
        let in_keep = keep
            .as_ref()
            .is_none_or(|set| corners.iter().all(|v| set.contains(v)));
        let in_hide = !hide.is_empty() && corners.iter().all(|v| hide.contains(v));
        in_keep && !in_hide
    });
    if copy.model.faces.is_empty() {
        return Err("nothing visible after part / hide_slots filter".into());
    }
    let used: std::collections::BTreeSet<u64> = copy
        .model
        .faces
        .values()
        .flat_map(|corners| corners.iter().copied())
        .collect();
    copy.model.vertices.retain(|v, _| used.contains(v));
    Ok(Some(copy))
}

/// With `clip` (and `time` in seconds, looping), a copy of the mesh posed
/// by that clip, so a view shows the frame a player would see.
pub(super) fn posed_copy(mesh: &Mesh, command: &Value) -> Result<Option<Mesh>, String> {
    let Some(clip) = command.get("clip") else {
        if command.get("time").is_some() {
            return Err("time needs a clip".into());
        }
        return Ok(None);
    };
    let clip = clip.as_str().ok_or("clip is a clip name")?;
    let pose = mesh.sample_clip(clip, number(command, "time", 0.0)?, true)?;
    let mut posed = mesh.clone();
    for (id, at) in pose.vertices {
        if let Some(p) = posed.model.vertices.get_mut(&id) {
            *p = at;
        }
    }
    Ok(Some(posed))
}

/// `axes`: one to three directions, each three numbers.
pub(super) fn axes_of(command: &Value) -> Result<Vec<[f64; 3]>, String> {
    let list = command.get("axes").and_then(Value::as_array).ok_or("axes is a list of one to three [x, y, z] directions")?;
    list.iter()
        .map(|axis| {
            let n: Vec<f64> = axis.as_array().map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect());
            match n[..] {
                [x, y, z] => Ok([x, y, z]),
                _ => Err("each axis is [x, y, z]".to_owned()),
            }
        })
        .collect()
}

/// With `part` set, put every corner of the faces a fill made into that part.
pub(super) fn into_part(mesh: &mut Mesh, command: &Value, change: &Change) -> Result<(), String> {
    let Some(part) = command.get("part").and_then(Value::as_str) else {
        return Ok(());
    };
    let mut corners: Vec<u64> = change.added_vertices.clone();
    for f in &change.added_faces {
        corners.extend(mesh.model.faces.get(f).into_iter().flatten().copied());
    }
    mesh.part_add_vertices(part, &corners).map(|_| ())
}

/// A copy of `mesh` that also holds the clips of the clip sets it opts in to,
/// then those of each slot's active option (ADR 0047), read from the working
/// directory. A check by clip then sees the clips the character plays. The
/// document's own clip wins a name. Returns the copy, how many sets were read,
/// and what could not be read.
pub(crate) fn with_clip_sets(mesh: &Mesh) -> (Mesh, usize, Vec<String>) {
    let mut paths: Vec<String> = mesh.links.clip_sets.iter().map(|r| r.path.clone()).collect();
    let mut slots: Vec<&crate::layers::Slot> = mesh.slots.values().collect();
    slots.sort_by(|a, b| (a.order, &a.name).cmp(&(b.order, &b.name)));
    for slot in slots {
        if let Some(option) = slot.active.as_deref().and_then(|a| slot.option(a)) {
            paths.extend(option.clip_sets.iter().map(|r| r.path.clone()));
        }
    }
    let mut copy = mesh.clone();
    let mut problems = Vec::new();
    let mut read = 0;
    for path in &paths {
        let doc = match std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|t| genos_json::parse(&t)) {
            Ok(doc) => doc,
            Err(e) => {
                problems.push(format!("{path}: {e}"));
                continue;
            }
        };
        read += 1;
        for clip in doc.get("clips").and_then(Value::as_array).map_or(&[][..], |l| l) {
            let Some(name) = clip.get("name").and_then(Value::as_str) else {
                problems.push(format!("{path}: a clip has no name"));
                continue;
            };
            if copy.clips.contains_key(name) {
                continue;
            }
            let duration = clip.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
            if let Err(e) = parse_tracks(clip).and_then(|tracks| copy.set_clip(name, duration, tracks)) {
                problems.push(format!("{path}: {name}: {e}"));
            }
        }
    }
    (copy, read, problems)
}

/// The `limits` of a `render_view` command (bone names, or `all` for every
/// limited bone), posed by its `clip` and `time`. The skeleton is the
/// `skeleton` path, else the document's linked skeleton.
pub(super) fn limit_lines(mesh: &Mesh, command: &Value) -> Result<Vec<crate::limit_draw::LimitDraw>, String> {
    let names: Vec<String> = match command.get("limits") {
        None | Some(Value::Null | Value::Bool(false)) => return Ok(Vec::new()),
        Some(Value::Bool(true)) => vec!["all".to_owned()],
        Some(Value::String(one)) => vec![one.clone()],
        Some(Value::Array(list)) => list.iter().map(|v| v.as_str().map(str::to_owned).ok_or("limits is a list of bone names, or all")).collect::<Result<_, _>>()?,
        Some(_) => return Err("limits is a list of bone names, or all".into()),
    };
    let path = match command.get("skeleton").and_then(Value::as_str) {
        Some(path) => path.to_owned(),
        None => mesh.links.skeleton.as_ref().map(|s| s.path.clone()).ok_or("limits needs a skeleton: the document links none (give skeleton, a path)")?,
    };
    let skeleton = crate::limit_draw::read_skeleton(&path)?;
    let chosen = crate::limit_draw::chosen(&skeleton, &names)?;
    if let Some(missing) = chosen.iter().find(|n| !mesh.model.bones.iter().any(|b| &b.name == *n)) {
        return Err(format!("limits names {missing}, which is not a bone of the document"));
    }
    let (turns, heads) = match command.get("clip").and_then(Value::as_str) {
        Some(clip) => {
            let time = number(command, "time", 0.0)?;
            let heads = mesh.sample_clip(clip, time, true)?.bones.into_iter().map(|(n, b)| (n, b.position)).collect();
            (mesh.clip_turns(clip, time, true)?, heads)
        }
        None => (std::collections::BTreeMap::new(), std::collections::BTreeMap::new()),
    };
    let joints = crate::limit_draw::mesh_joints(mesh, &turns, &heads);
    Ok(crate::limit_draw::draws(&skeleton, &joints, &chosen))
}

pub(super) fn limit_json(d: &crate::limit_draw::LimitDraw) -> Value {
    object([
        ("bone", string(d.bone.clone())),
        ("flex", float(f64::from(d.turn.flex))),
        ("side", float(f64::from(d.turn.side))),
        ("twist", float(f64::from(d.turn.twist))),
        ("excess", float(f64::from(d.excess))),
        ("past", genos_json::bool(d.past())),
    ])
}
