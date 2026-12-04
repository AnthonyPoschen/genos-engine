//! Document commands: select more.

#[allow(clippy::wildcard_imports, reason = "handlers share the parent's helpers")]
use super::*;

/// The rest of the selection commands, split from `run_select` to keep files small.
#[expect(clippy::too_many_lines, reason = "one arm per command")]
pub(super) fn run_select_more(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Option<Value>, String> {
    let none = Change::default();
    let reply = match name {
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
