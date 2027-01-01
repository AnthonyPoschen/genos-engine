//! Document commands: `retopo` and `retopo_strip`.

#[allow(clippy::wildcard_imports, reason = "handlers share the parent's helpers")]
use super::*;

fn handle(mesh: &mut Mesh, name: &str, command: &Value, _lookup: &super::registry::Lookup<'_>) -> Result<Value, String> {
    run(mesh, name, command)?.ok_or_else(|| format!("{name} is not a native command"))
}

const RETOPO_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "faces", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "target_faces", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "edge", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "guides", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "guide_vertices", ty: super::registry::ParamType::Ids, required: false },
    super::registry::Param { name: "keep_rings", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "boundary", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "save", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "source", ty: super::registry::ParamType::Any, required: false },
];

const RETOPO_STRIP_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "guide", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "vertices", ty: super::registry::ParamType::Ids, required: false },
    super::registry::Param { name: "segments", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "width", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "rows", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "closed", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "save", ty: super::registry::ParamType::Any, required: false },
];

/// Retopo commands.
pub(super) static COMMANDS: &[super::registry::Command] = &[
    super::registry::Command { name: "retopo", params: RETOPO_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Retopologise the mesh or a part toward a face or edge target.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "retopo_strip", params: RETOPO_STRIP_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Retopologise a strip of quads along a guide.", light: false, history: super::registry::History::None, handler: handle },
];


pub(super) fn run(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Option<Value>, String> {
    Ok(Some(match name {
        "retopo" => retopo_command(mesh, command)?,
        "retopo_strip" => strip_command(mesh, command)?,
        _ => return Ok(None),
    }))
}

fn retopo_command(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &[
        "command", "faces", "target_faces", "edge", "guides", "guide_vertices", "keep_rings", "boundary", "part", "save", "source",
    ])?;
    let faces = if command.get("faces").is_some() {
        Some(count(command, "faces", 0)?)
    } else if command.get("target_faces").is_some() {
        Some(count(command, "target_faces", 0)?)
    } else {
        None
    };
    let edge = if command.get("edge").is_some() { Some(number(command, "edge", 0.0)?) } else { None };
    let mut guides = guides_of(command)?;
    guides.extend(guide_vertex_polylines(mesh, command)?);
    let keep_rings = keep_of(mesh, command)?;
    let boundary = command.get("boundary").and_then(Value::as_bool) != Some(false);
    let ask = crate::retopo::RetopoAsk { target_faces: faces, edge, guides, keep_rings, boundary };
    let done = mesh.retopo(&ask)?;
    deliver(mesh, command, &done)
}

fn strip_command(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "guide", "vertices", "segments", "width", "rows", "closed", "part", "save"])?;
    let mut guide = if command.get("guide").is_some() { point_list(command, "guide")? } else { Vec::new() };
    if command.get("vertices").is_some() {
        for id in ids(command, "vertices")? {
            guide.push(mesh.position(id)?);
        }
    }
    let ask = crate::retopo::StripAsk {
        guide,
        segments: usize::try_from(count(command, "segments", 8)?).unwrap_or(8).clamp(1, 10_000),
        width: number(command, "width", 0.0)?,
        rows: usize::try_from(count(command, "rows", 1)?).unwrap_or(1).clamp(1, 64),
        closed: command.get("closed").and_then(Value::as_bool) == Some(true),
    };
    if ask.width <= 0.0 {
        return Err("width is above zero".into());
    }
    let built = crate::retopo::strip(mesh, &ask)?;
    let faces = built.model.faces.len();
    let part = write_result(mesh, command, &built)?;
    let mut reply = object([("faces", size(faces)), ("part", part.clone().map_or(Value::Null, string))]);
    if let Value::Object(pairs) = &mut reply {
        if let Some(path) = command.get("save").and_then(Value::as_str) {
            pairs.push(("save".into(), string(path)));
        }
    }
    Ok(reply)
}

fn deliver(mesh: &mut Mesh, command: &Value, done: &crate::retopo::RetopoDone) -> Result<Value, String> {
    let stamped = stamp(mesh, command, done.mesh.clone());
    let part = write_result(mesh, command, &stamped)?;
    let mut poles: Vec<(String, Value)> = done.poles.iter().map(|(k, v)| (k.to_string(), size(*v))).collect();
    poles.sort_by(|a, b| a.0.cmp(&b.0));
    let kept: Vec<Value> = done.kept.iter().map(|k| {
        object([
            ("name", string(&k.name)),
            ("requested", size(k.requested)),
            ("vertices", size(k.vertices)),
        ])
    }).collect();
    let fit: Vec<Value> = done.guide_fit.iter().copied().map(rounded).collect();
    Ok(Value::Object(vec![
        ("faces".into(), size(done.faces)),
        ("quad_fraction".into(), rounded(done.quad_fraction)),
        ("poles".into(), Value::Object(poles)),
        ("max_distance".into(), rounded(done.max_distance)),
        ("mean_edge".into(), rounded(done.mean_edge)),
        ("singularities".into(), size(done.singularities)),
        ("boundary_loops".into(), size(done.boundary_loops)),
        ("manifold".into(), genos_json::bool(done.manifold)),
        ("consistent".into(), genos_json::bool(done.consistent)),
        ("kept_rings".into(), array(kept)),
        ("guide_fit".into(), array(fit)),
        ("part".into(), part.map_or(Value::Null, string)),
    ]))
}

fn stamp(mesh: &Mesh, command: &Value, mut built: Mesh) -> Mesh {
    built.regions.clone_from(&mesh.regions);
    built.references.clone_from(&mesh.references);
    built.subject.clone_from(&mesh.subject);
    if let Some(name) = command.get("source").and_then(Value::as_str) {
        let subject = built.subject.get_or_insert_with(crate::subject::Subject::default);
        if subject.source.is_empty() {
            name.clone_into(&mut subject.source);
        }
        let note = format!("retopo of {name}");
        if !subject.notes.contains(&note) {
            if !subject.notes.is_empty() {
                subject.notes.push_str("; ");
            }
            subject.notes.push_str(&note);
        }
    }
    built
}

/// Append into `part` when asked (or by default when nothing is saved) and
/// write a new document when `save` is set. The sculpt's vertices are not moved.
fn write_result(mesh: &mut Mesh, command: &Value, built: &Mesh) -> Result<Option<String>, String> {
    let save = command.get("save").and_then(Value::as_str);
    let part_name = command.get("part").and_then(Value::as_str).map(str::to_owned);
    if let Some(path) = save {
        let mut doc = built.clone();
        let label = part_name.clone().unwrap_or_else(|| "retopo".to_owned());
        let vids: Vec<u64> = doc.model.vertices.keys().copied().collect();
        doc.add_part(&label, None, &vids, &[])?;
        doc.save_file(std::path::Path::new(path))?;
    }
    let attach = part_name.clone().or_else(|| save.is_none().then(|| "retopo".to_owned()));
    if let Some(name) = attach {
        let change = mesh.append(built);
        mesh.add_part(&name, None, &change.added_vertices, &[])?;
        return Ok(Some(name));
    }
    Ok(None)
}

fn rounded(x: f64) -> Value {
    float((x * 1e6).round() / 1e6)
}

fn guides_of(command: &Value) -> Result<Vec<Vec<[f64; 3]>>, String> {
    let Some(list) = command.get("guides") else { return Ok(Vec::new()) };
    let lines = list.as_array().ok_or("guides is a list of polylines")?;
    let mut out = Vec::new();
    for line in lines {
        let pts = line.as_array().ok_or("a guide is a list of [x, y, z] points")?;
        let mut poly = Vec::new();
        for p in pts {
            match p.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).as_deref() {
                Some(&[x, y, z]) => poly.push([x, y, z]),
                _ => return Err("each guide point is [x, y, z]".into()),
            }
        }
        if poly.len() >= 2 {
            out.push(poly);
        }
    }
    Ok(out)
}

fn guide_vertex_polylines(mesh: &Mesh, command: &Value) -> Result<Vec<Vec<[f64; 3]>>, String> {
    let Some(list) = command.get("guide_vertices") else { return Ok(Vec::new()) };
    let lines = list.as_array().ok_or("guide_vertices is a list of vertex-id polylines")?;
    let mut out = Vec::new();
    for line in lines {
        let ids = line.as_array().ok_or("a guide polyline is a list of vertex ids")?;
        let mut poly = Vec::new();
        for id in ids {
            let id = id.as_u64().ok_or("a guide polyline is a list of vertex ids")?;
            poly.push(mesh.position(id)?);
        }
        if poly.len() >= 2 {
            out.push(poly);
        }
    }
    Ok(out)
}

fn keep_of(mesh: &Mesh, command: &Value) -> Result<Vec<(String, Vec<u64>)>, String> {
    let Some(list) = command.get("keep_rings") else { return Ok(Vec::new()) };
    let names = list.as_array().ok_or("keep_rings is a list of seam names")?;
    let mut out = Vec::new();
    for name in names {
        let name = name.as_str().ok_or("keep_rings is a list of seam names")?;
        let seam = mesh.part_seams.get(name).ok_or_else(|| format!("{name} is not a seam"))?;
        out.push((name.to_owned(), seam.ring.clone()));
    }
    Ok(out)
}
