//! Document commands: select.

#[allow(clippy::wildcard_imports, reason = "handlers share the parent's helpers")]
use super::*;

/// The selection commands. `None` when `name` is not one of them.
#[expect(
    clippy::too_many_lines,
    reason = "each arm is one command in a dispatch table"
)]
pub(super) fn run_select(mesh: &mut Mesh, name: &str, command: &Value) -> Result<Option<Value>, String> {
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
        "select_grid_fill" => {
            only(command, &["command", "span", "offset", "smooth"])?;
            let opt = |key: &str| -> Result<Option<usize>, String> {
                match command.get(key) {
                    None => Ok(None),
                    Some(_) => Ok(Some(usize::try_from(count(command, key, 0)?).map_err(|e| e.to_string())?)),
                }
            };
            let change = mesh.grid_fill_selection(crate::grid_fill::GridFill {
                span: opt("span")?,
                offset: opt("offset")?,
                smooth: count(command, "smooth", 0)?,
            })?;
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
        _ => return run_select_more(mesh, name, command),
    };
    Ok(Some(reply))
}
