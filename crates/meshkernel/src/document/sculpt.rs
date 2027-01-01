//! Document commands: the sculpt-then-retopology tools (inspection against
//! a region's photo, uniform remesh, retopology).

#[allow(clippy::wildcard_imports, reason = "handlers share the parent's helpers")]
use super::*;

fn handle(mesh: &mut Mesh, name: &str, command: &Value, lookup: &super::registry::Lookup<'_>) -> Result<Value, String> {
    run_sculpt(mesh, name, command, lookup)?.ok_or_else(|| format!("{name} is not a native command"))
}

const PROJECT_ALL_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "target_doc", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "target_path", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "target_part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "max_distance", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "pin_boundary", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "keep_rings", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "relax_steps", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "relax_strength", ty: super::registry::ParamType::Number, required: false },
];
const POLISH_FEATURES_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "selection", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "steps", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "strength", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "crease_angle_deg", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "keep_part_borders", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "keep_seams", ty: super::registry::ParamType::Bool, required: false },
];
const REFERENCE_OVERLAY_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "png", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "size", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "mode", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "opacity", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "keep", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "shading", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "curvature_range", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "marks", ty: super::registry::ParamType::Object, required: false },
];
const REFERENCE_COMPARE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "size", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "marks", ty: super::registry::ParamType::Object, required: false },
    super::registry::Param { name: "png", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "unit_scale", ty: super::registry::ParamType::Number, required: false },
];
const IMPORT_PARTS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "path", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "parts", ty: super::registry::ParamType::Any, required: true },
];
const ADD_LANDMARKS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "landmarks", ty: super::registry::ParamType::Any, required: true },
    super::registry::Param { name: "replace", ty: super::registry::ParamType::Bool, required: false },
];
const FEATURE_COMPARE_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "features", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "size", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "png", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "unit_scale", ty: super::registry::ParamType::Number, required: false },
];
const LANDMARK_MARKS_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "region", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "names", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "clear", ty: super::registry::ParamType::Bool, required: false },
];
const VOXEL_REMESH_PARAMS: &[super::registry::Param] = &[
    super::registry::Param { name: "command", ty: super::registry::ParamType::Text, required: true },
    super::registry::Param { name: "edge", ty: super::registry::ParamType::Number, required: false },
    super::registry::Param { name: "parts", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "exclude_parts", ty: super::registry::ParamType::Any, required: false },
    super::registry::Param { name: "selection", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "cap", ty: super::registry::ParamType::Bool, required: false },
    super::registry::Param { name: "relax", ty: super::registry::ParamType::Integer, required: false },
    super::registry::Param { name: "part", ty: super::registry::ParamType::Text, required: false },
    super::registry::Param { name: "union", ty: super::registry::ParamType::Bool, required: false },
];

/// Sculpt commands.
pub(super) static COMMANDS: &[super::registry::Command] = &[
    super::registry::Command { name: "project_all", params: PROJECT_ALL_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Project a part onto a target mesh.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "polish_features", params: POLISH_FEATURES_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Polish feature edges while keeping creases.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "reference_overlay", params: REFERENCE_OVERLAY_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "Write a photo overlay of a region.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "reference_compare", params: REFERENCE_COMPARE_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "Compare a region against its photo.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "import_parts", params: IMPORT_PARTS_PARAMS, kind: super::registry::Kind::Create, lock: super::registry::LockRule::Subject, doc: "Copy named parts from a saved document.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "add_landmarks", params: ADD_LANDMARKS_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Add landmarks on a region.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "feature_compare", params: FEATURE_COMPARE_PARAMS, kind: super::registry::Kind::Read, lock: super::registry::LockRule::Subject, doc: "Compare feature measurements.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "landmark_marks", params: LANDMARK_MARKS_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Cast landmark marks onto the mesh.", light: false, history: super::registry::History::None, handler: handle },
    super::registry::Command { name: "voxel_remesh", params: VOXEL_REMESH_PARAMS, kind: super::registry::Kind::Edit, lock: super::registry::LockRule::Subject, doc: "Remesh a scope onto a voxel grid.", light: false, history: super::registry::History::None, handler: handle },
];


/// `marks`: a map of landmark name to a vertex id or a world point.
fn marks_of(mesh: &Mesh, command: &Value) -> Result<Vec<(String, [f64; 3])>, String> {
    let Some(given) = command.get("marks") else { return Ok(Vec::new()) };
    let Value::Object(pairs) = given else { return Err("marks is a map of name to a vertex id or [x, y, z]".into()) };
    let mut out = Vec::new();
    for (name, v) in pairs {
        let at = if let Some(id) = v.as_u64() {
            *mesh.model.vertices.get(&id).ok_or_else(|| format!("mark {name}: no vertex {id}"))?
        } else {
            let p: Vec<f64> = v.as_array().map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect());
            let [x, y, z] = p[..] else { return Err(format!("mark {name} is a vertex id or [x, y, z]")) };
            [x, y, z]
        };
        out.push((name.clone(), at));
    }
    Ok(out)
}

fn region_of<'a>(mesh: &'a Mesh, command: &Value) -> Result<&'a crate::regions::Region, String> {
    let name = text(command, "region")?;
    mesh.regions.get(name).ok_or_else(|| format!("no region {name}"))
}

fn shading_of(command: &Value) -> Result<crate::views::Shading, String> {
    crate::views::Shading::parse(command.get("shading").and_then(Value::as_str).unwrap_or("studio"), command.get("curvature_range").and_then(Value::as_f64))
}

fn pixels_of(command: &Value, default: u32) -> Result<usize, String> {
    Ok(usize::try_from(count(command, "size", default)?).unwrap_or(768).clamp(64, 2048))
}

/// `import_parts` {path, parts}: copy named parts from a saved document.
fn import_parts_command(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "path", "parts"])?;
    let path = text(command, "path")?;
    let names: Vec<String> = command
        .get("parts")
        .and_then(Value::as_array)
        .ok_or("parts is a list of part names")?
        .iter()
        .filter_map(|n| n.as_str().map(str::to_owned))
        .collect();
    let from = Mesh::load_file(std::path::Path::new(path))?;
    let done = mesh.import_parts(&from, &names)?;
    Ok(array(
        done.into_iter()
            .map(|(n, v, f)| object([("part", string(&n)), ("vertices", size(v)), ("faces", size(f))]))
            .collect(),
    ))
}

/// `add_landmarks` {region, landmarks: {name: [x, y]} in reference pixels,
/// replace?}: store named photo landmarks on the region and report each
/// one's 3D target (where its ray meets the mesh, or null) and view point.
fn add_landmarks_command(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "region", "landmarks", "replace"])?;
    let name = text(command, "region")?.to_owned();
    let Some(Value::Object(given)) = command.get("landmarks") else { return Err("landmarks is a map of name to [x, y] in reference pixels".into()) };
    let mut pairs = Vec::new();
    for (n, v) in given {
        let p: Vec<f64> = v.as_array().map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect());
        let [x, y] = p[..] else { return Err(format!("landmark {n} is [x, y] in reference pixels")) };
        pairs.push((n.clone(), [x, y]));
    }
    let replace = command.get("replace").and_then(Value::as_bool) == Some(true);
    let region = mesh.regions.get_mut(&name).ok_or_else(|| format!("no region {name}"))?;
    if replace {
        region.landmarks.clear();
    }
    region.landmarks.extend(pairs.iter().cloned());
    let region = mesh.regions.get(&name).ok_or("no region")?;
    let dims = crate::trace::image_size(region.reference.as_deref().ok_or("the region has no reference image")?)?;
    let round = |x: f64| float((x * 1e5).round() / 1e5);
    let targets: Vec<(String, Value)> = pairs
        .iter()
        .map(|(n, px)| {
            let at = crate::trace::pixel_to_view(region, dims, *px);
            let hit = mesh.probe(at, region.yaw, region.pitch, region.center);
            let target = hit.map_or(Value::Null, |h| array(h.point.iter().map(|c| round(*c)).collect()));
            (n.clone(), object([("view", array(at.iter().map(|c| round(*c)).collect())), ("target", target)]))
        })
        .collect();
    Ok(object([("count", size(region.landmarks.len())), ("added", Value::Object(targets.into_iter().collect()))]))
}

/// `feature_compare` {features: [{name, region, box: [l, t, r, b]}], size?,
/// png?}: per-feature edge gap and landmark gaps (mm), and a photo | mesh
/// crop sheet.
fn feature_compare_command(mesh: &Mesh, command: &Value) -> Result<Value, String> {
    only(command, &["command", "features", "size", "png", "unit_scale"])?;
    let unit = number(command, "unit_scale", 1000.0)?;
    let list = command.get("features").and_then(Value::as_array).ok_or("features is a list of {name, region, box}")?;
    let mut features = Vec::new();
    for f in list {
        only(f, &["name", "region", "box"])?;
        let b: Vec<f64> = f.get("box").and_then(Value::as_array).map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect());
        let [l, t, r, bt] = b[..] else { return Err("box is [left, top, right, bottom] in reference pixels".into()) };
        features.push(crate::feature_compare::Feature { name: text(f, "name")?.to_owned(), region: text(f, "region")?.to_owned(), bbox: [l, t, r, bt] });
    }
    let scores = mesh.feature_compare(&features, pixels_of(command, 1024)?)?;
    if let Some(path) = command.get("png").and_then(Value::as_str) {
        let (w, h, rgb) = crate::feature_compare::stack(&scores.iter().map(|s| &s.sheet).collect::<Vec<_>>());
        std::fs::write(path, crate::raster::png(&rgb, w, h)).map_err(|e| format!("could not write {path}: {e}"))?;
    }
    let round = |x: f64| float((x * unit * 10.0).round() / 10.0);
    Ok(array(
        scores
            .iter()
            .map(|s| {
                let gaps: Vec<f64> = s.landmarks.values().copied().collect();
                let mean = if gaps.is_empty() { Value::Null } else { round(gaps.iter().sum::<f64>() / f64::from(u32::try_from(gaps.len()).unwrap_or(1))) };
                let most = gaps.iter().copied().reduce(f64::max).map_or(Value::Null, round);
                object([
                    ("name", string(&s.name)),
                    ("edge_mm", round(s.edge_gap)),
                    ("shape_mm", round(s.recess.score())),
                    ("recess_iou", float((s.recess.iou * 100.0).round() / 100.0)),
                    ("recess_shift_mm", round(s.recess.shift)),
                    ("recess_chamfer_mm", round(s.recess.chamfer)),
                    ("recess_photo_mm", array(s.recess.photo_size.iter().map(|x| round(*x)).collect())),
                    ("recess_mesh_mm", array(s.recess.mesh_size.iter().map(|x| round(*x)).collect())),
                    ("landmark_mean_mm", mean),
                    ("landmark_max_mm", most),
                    ("landmarks", Value::Object(s.landmarks.iter().map(|(n, g)| (n.clone(), round(*g))).collect())),
                ])
            })
            .collect(),
    ))
}

fn opt_bool(command: &Value, key: &str) -> Result<Option<bool>, String> {
    match command.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(other) => Err(format!("{key} must be true or false, not {}", genos_json::encode(other))),
    }
}

fn opt_text(command: &Value, key: &str) -> Result<Option<String>, String> {
    match command.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(other) => Err(format!("{key} must be text, not {}", genos_json::encode(other))),
    }
}

/// `project_all`: re-project a cage (whole mesh or `part`) onto `target_doc`,
/// `target_path`, or `target_part` using a deterministic triangle BVH.
fn project_all_command<'a>(
    mesh: &mut Mesh,
    command: &Value,
    lookup: &(dyn Fn(&str) -> Option<&'a Mesh> + 'a),
) -> Result<Value, String> {
    only(
        command,
        &[
            "command",
            "part",
            "target_doc",
            "target_path",
            "target_part",
            "max_distance",
            "pin_boundary",
            "keep_rings",
            "relax_steps",
            "relax_strength",
        ],
    )?;
    let part = opt_text(command, "part")?;
    let target_doc = opt_text(command, "target_doc")?;
    let target_path = opt_text(command, "target_path")?;
    let target_part = opt_text(command, "target_part")?;
    if target_doc.is_some() && target_path.is_some() {
        return Err("give target_doc or target_path, not both".into());
    }
    if target_doc.is_none() && target_path.is_none() && target_part.is_none() {
        return Err("project_all needs target_doc, target_path, or target_part".into());
    }
    let max_distance = match command.get("max_distance") {
        None | Some(Value::Null) => None,
        Some(_) => Some(number(command, "max_distance", 0.0)?),
    };
    let pin_boundary = opt_bool(command, "pin_boundary")?.unwrap_or(true);
    let keep_rings: Vec<String> = match command.get("keep_rings") {
        None | Some(Value::Null) => Vec::new(),
        Some(v) => v
            .as_array()
            .ok_or("keep_rings is a list of seam names")?
            .iter()
            .map(|n| n.as_str().map(str::to_owned).ok_or_else(|| "keep_rings is a list of seam names".to_owned()))
            .collect::<Result<Vec<_>, _>>()?,
    };
    let relax_steps = usize::try_from(count(command, "relax_steps", 2)?).unwrap_or(2);
    let relax_strength = number(command, "relax_strength", 0.45)?;
    let ask = crate::project_all::ProjectAsk {
        part,
        target_part,
        max_distance,
        pin_boundary,
        keep_rings,
        relax_steps,
        relax_strength,
    };
    let report = if let Some(doc_name) = target_doc {
        let target = lookup(&doc_name)
            .ok_or_else(|| format!("target_doc {doc_name} is not an open native document"))?;
        mesh.project_all(target, &ask)?
    } else if let Some(path) = target_path {
        let read = std::fs::read_to_string(&path).map_err(|e| format!("could not read {path}: {e}"))?;
        let target = Mesh::load_text(&read)?;
        mesh.project_all(&target, &ask)?
    } else {
        mesh.project_all_self(&ask)?
    };
    Ok(object([
        ("projected", size(report.projected)),
        ("skipped_masked", size(report.skipped_masked)),
        ("skipped_pinned", size(report.skipped_pinned)),
        ("mean_distance", float(report.mean_distance)),
        ("p95_distance", float(report.p95_distance)),
        ("max_distance", float(report.max_distance)),
        ("before_mean_distance", float(report.before_mean_distance)),
        ("before_p95_distance", float(report.before_p95_distance)),
        ("after_mean_distance", float(report.after_mean_distance)),
        ("after_p95_distance", float(report.after_p95_distance)),
        ("folds", size(report.folds)),
        ("boundary_loops", size(report.boundary_loops)),
    ]))
}

/// `polish_features`: bilateral feature-preserving Taubin polish.
fn polish_features_command(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    only(
        command,
        &[
            "command",
            "part",
            "selection",
            "steps",
            "strength",
            "crease_angle_deg",
            "keep_part_borders",
            "keep_seams",
        ],
    )?;
    let ask = crate::polish_features::PolishAsk {
        part: opt_text(command, "part")?,
        selection: opt_bool(command, "selection")?,
        steps: usize::try_from(count(command, "steps", 5)?).unwrap_or(5),
        strength: number(command, "strength", 0.5)?,
        crease_angle_deg: number(command, "crease_angle_deg", 28.0)?,
        keep_part_borders: opt_bool(command, "keep_part_borders")?.unwrap_or(true),
        keep_seams: opt_bool(command, "keep_seams")?.unwrap_or(true),
    };
    let report = mesh.polish_features(&ask)?;
    Ok(object([
        ("moved", size(report.moved)),
        ("feature_edges", size(report.feature_edges)),
        ("feature_vertices", size(report.feature_vertices)),
        ("before_roughness_p95", float(report.before_roughness_p95)),
        ("after_roughness_p95", float(report.after_roughness_p95)),
    ]))
}

/// The sculpt and retopology commands. `None` when `name` is not one of them.
pub(super) fn run_sculpt<'a>(
    mesh: &mut Mesh,
    name: &str,
    command: &Value,
    lookup: &(dyn Fn(&str) -> Option<&'a Mesh> + 'a),
) -> Result<Option<Value>, String> {
    Ok(Some(match name {
        "project_all" => project_all_command(mesh, command, lookup)?,
        "polish_features" => polish_features_command(mesh, command)?,
        "reference_overlay" => {
            only(command, &["command", "region", "png", "size", "mode", "opacity", "keep", "shading", "curvature_range", "marks"])?;
            let region = region_of(mesh, command)?;
            let pixels = pixels_of(command, 768)?;
            let overlay = match command.get("mode").and_then(Value::as_str).unwrap_or("blend") {
                "blend" => crate::views::Overlay::Blend(number(command, "opacity", 0.5)?),
                "edges" => crate::views::Overlay::Edges { keep: number(command, "keep", 0.9)? },
                other => return Err(format!("mode is blend or edges, not {other}")),
            };
            let marks = marks_of(mesh, command)?;
            let rgb = mesh.overlay_rgb(region, pixels, shading_of(command)?, overlay, &marks)?;
            let path = text(command, "png")?;
            std::fs::write(path, crate::raster::png(&rgb, pixels, pixels)).map_err(|e| format!("could not write {path}: {e}"))?;
            object([("png", string(path)), ("size", size(pixels))])
        }
        "reference_compare" => {
            only(command, &["command", "region", "size", "marks", "png", "unit_scale"])?;
            let region = region_of(mesh, command)?;
            let pixels = pixels_of(command, 512)?;
            let marks = marks_of(mesh, command)?;
            let unit = number(command, "unit_scale", 1000.0)?;
            let c = mesh.reference_compare(region, pixels, &marks)?;
            if let Some(path) = command.get("png").and_then(Value::as_str) {
                std::fs::write(path, crate::raster::png(&c.rgb(), pixels, pixels)).map_err(|e| format!("could not write {path}: {e}"))?;
            }
            let round = |x: f64| float((x * 10.0).round() / 10.0);
            let gaps: Vec<f64> = c.landmarks.iter().map(|g| { let o = g.offset(); o[0].hypot(o[1]) * unit }).collect();
            let mean = if gaps.is_empty() { 0.0 } else { gaps.iter().sum::<f64>() / crate::reference::count(gaps.len()) };
            object([
                ("iou", float((c.iou * 1000.0).round() / 1000.0)),
                ("mesh_only", round(c.mesh_only * unit * unit)),
                ("photo_only", round(c.photo_only * unit * unit)),
                ("pixel", float(c.pixel * unit)),
                (
                    "landmarks",
                    Value::Object(c.landmarks.iter().map(|g| {
                        let o = g.offset();
                        (g.name.clone(), array(vec![round(o[0] * unit), round(o[1] * unit)]))
                    }).collect()),
                ),
                ("landmark_mean", round(mean)),
                ("landmark_max", round(gaps.iter().copied().fold(0.0, f64::max))),
                ("unmatched", array(c.unmatched.iter().map(|n| string(n.as_str())).collect())),
            ])
        }
        "import_parts" => import_parts_command(mesh, command)?,
        "add_landmarks" => add_landmarks_command(mesh, command)?,
        "feature_compare" => feature_compare_command(mesh, command)?,
        "landmark_marks" => {
            only(command, &["command", "region", "names", "clear"])?;
            let name = text(command, "region")?.to_owned();
            let names: Option<Vec<String>> = match command.get("names") {
                None => None,
                Some(v) => Some(v.as_array().ok_or("names is a list of landmark names")?.iter().filter_map(|n| n.as_str().map(str::to_owned)).collect()),
            };
            let clear = command.get("clear").and_then(Value::as_bool) == Some(true);
            let cast = mesh.landmark_marks(&name, names.as_deref(), clear)?;
            object([
                ("placed", Value::Object(cast.placed.into_iter().map(|(n, v)| (n, size(usize::try_from(v).unwrap_or(usize::MAX)))).collect())),
                ("snapped", array(cast.snapped.into_iter().map(string).collect())),
                ("missed", array(cast.missed.into_iter().map(string).collect())),
            ])
        }
        "voxel_remesh" => {
            only(command, &["command", "edge", "parts", "exclude_parts", "selection", "cap", "relax", "part", "union"])?;
            let faces = scope_faces(mesh, command)?;
            if faces.is_empty() {
                return Err("no faces in scope".into());
            }
            let ask = crate::voxel_remesh::VoxelAsk {
                edge: number(command, "edge", 0.0)?,
                faces,
                cap: command.get("cap").and_then(Value::as_bool) != Some(false),
                relax: usize::try_from(count(command, "relax", 3)?).unwrap_or(3),
                part: command.get("part").and_then(Value::as_str).map(str::to_owned),
                union: command.get("union").and_then(Value::as_bool) == Some(true),
            };
            let d = mesh.voxel_remesh(&ask)?;
            object([
                ("vertices", size(d.vertices)),
                ("faces", size(d.faces)),
                ("capped_loops", size(d.capped_loops)),
                ("grid", array(d.grid.iter().map(|n| size(*n)).collect())),
                ("non_manifold_edges", size(d.non_manifold_edges)),
                ("mean_gap", float(d.mean_gap)),
                ("max_gap", float(d.max_gap)),
                ("mean_edge", float(d.mean_edge)),
            ])
        }
        _ => return Ok(None),
    }))
}

/// The faces a remesh or retopology works on: those with every corner in
/// `parts`, every face but those touching `exclude_parts`, the selected
/// faces with `selection`, or every face.
pub(super) fn scope_faces(mesh: &Mesh, command: &Value) -> Result<std::collections::BTreeSet<u64>, String> {
    let names = |key: &str| -> Result<Vec<String>, String> {
        command.get(key).map_or(Ok(Vec::new()), |v| {
            v.as_array().ok_or_else(|| format!("{key} is a list of part names"))?.iter().map(|n| n.as_str().map(str::to_owned).ok_or_else(|| format!("{key} is a list of part names"))).collect()
        })
    };
    let union = |list: &[String]| -> Result<std::collections::BTreeSet<u64>, String> {
        let mut all = std::collections::BTreeSet::new();
        for n in list {
            all.extend(mesh.part_vertices(n, true)?);
        }
        Ok(all)
    };
    let (keep, drop) = (names("parts")?, names("exclude_parts")?);
    let (keep, drop) = (union(&keep)?, union(&drop)?);
    let selected = command.get("selection").and_then(Value::as_bool) == Some(true);
    Ok(mesh
        .model
        .faces
        .iter()
        .filter(|(id, f)| {
            (keep.is_empty() || f.iter().all(|v| keep.contains(v)))
                && !f.iter().any(|v| drop.contains(v))
                && (!selected || mesh.selection.faces.contains(*id))
        })
        .map(|(id, _)| *id)
        .collect())
}
