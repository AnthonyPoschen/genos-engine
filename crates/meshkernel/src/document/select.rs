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
                    "reach",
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
                landmarks: old.as_ref().map_or_else(std::collections::BTreeMap::new, |r| r.landmarks.clone()),
                marks: old.as_ref().map_or_else(std::collections::BTreeMap::new, |r| r.marks.clone()),
                outline: old.and_then(|r| r.outline),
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
            only(command, &["command", "factor", "repeat", "boundary", "carry"])?;
            let repeat = count(command, "repeat", 10)?;
            let boundary = command.get("boundary").and_then(Value::as_bool) == Some(true);
            let on = mesh.smooth_curve_along(number(command, "factor", 0.5)?, repeat, boundary, number(command, "carry", 0.0)?)?;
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
            checkpoint_made_json(mesh)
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
            // Only the current mode's component is applied (see apply_selection).
            let for_mode_empty = match mesh.selection.mode {
                crate::select::Mode::Vertex => verts.is_empty(),
                crate::select::Mode::Edge => edges.is_empty(),
                crate::select::Mode::Face => faces.is_empty(),
            };
            let loaded_any = !verts.is_empty() || !edges.is_empty() || !faces.is_empty();
            let saved_any = !saved.vertices.is_empty()
                || !saved.edges.is_empty()
                || !saved.faces.is_empty();
            let saved_mode = saved.mode.name();
            let saved_counts = (
                saved.vertices.len(),
                saved.edges.len(),
                saved.faces.len(),
            );
            mesh.apply_selection(op, verts, edges, faces);
            let mut reply = selection_json(mesh, false);
            if for_mode_empty {
                if let Value::Object(pairs) = &mut reply {
                    let current = mesh.selection.mode.name();
                    let warning = if loaded_any {
                        format!(
                            "nothing selected in {current} mode; {name} was saved in {saved_mode} mode ({} vertices, {} edges, {} faces). selection_load only restores the current mode's component: switch to {saved_mode} and load again",
                            saved_counts.0, saved_counts.1, saved_counts.2
                        )
                    } else if saved_any {
                        format!("nothing selected: the ids in {name} are no longer on the mesh")
                    } else {
                        format!("{name} was empty when it was saved")
                    };
                    pairs.push(("warning".into(), string(warning)));
                    pairs.push(("saved_mode".into(), string(saved_mode)));
                }
            }
            reply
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
            only(command, &["command", "factor", "pivot", "proportional", "follow", "axes"])?;
            let factor = match command.get("factor") {
                Some(Value::Array(_)) => vec3(command, "factor", [1.0; 3])?,
                _ => [number(command, "factor", 1.0)?; 3],
            };
            match command.get("axes") {
                Some(_) => {
                    let frame = crate::frame_ops::frame_of(&axes_of(command)?)?;
                    followed(mesh, command, |m| m.scale_selection_in(frame, factor, pivot_of(command)?, proportional_of(command)?))?;
                }
                None => followed(mesh, command, |m| m.scale_selection(factor, pivot_of(command)?, proportional_of(command)?))?,
            }
            with_selection(mesh, &none)
        }
        "select_taper" => {
            only(command, &["command", "axis", "from", "to", "pivot"])?;
            let axis = vec3(command, "axis", [0.0; 3])?;
            mesh.taper_selection(axis, number(command, "from", 1.0)?, number(command, "to", 1.0)?, pivot_of(command)?)?;
            with_selection(mesh, &none)
        }
        "select_mirror" => {
            only(command, &["command", "axis", "normal", "point", "copy"])?;
            let normal = match (command.get("axis").and_then(Value::as_str), command.get("normal")) {
                (Some("x"), None) => [1.0, 0.0, 0.0],
                (Some("y"), None) => [0.0, 1.0, 0.0],
                (Some("z"), None) => [0.0, 0.0, 1.0],
                (None, Some(_)) => vec3(command, "normal", [0.0; 3])?,
                _ => return Err("give axis (x, y or z) or normal [x, y, z] for the mirror plane, not both".into()),
            };
            let copy = command.get("copy").and_then(Value::as_bool) != Some(false);
            let change = mesh.mirror_selection(vec3(command, "point", [0.0; 3])?, normal, copy)?;
            with_selection(mesh, &change)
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
            only(
                command,
                &["command", "distance", "direction", "round_outline", "segments", "taper", "individual"],
            )?;
            let flag = |key: &str| command.get(key).and_then(Value::as_bool) == Some(true);
            if flag("individual") {
                for other in ["direction", "round_outline", "segments", "taper"] {
                    if command.get(other).is_some() {
                        return Err(format!("individual extrudes each face along its own normal by distance; {other} does not apply"));
                    }
                }
                let change = mesh.extrude_individual(number(command, "distance", 0.0)?)?;
                return Ok(Some(with_selection(mesh, &change)));
            }
            let rounds = count(command, "round_outline", 0)?;
            if rounds > 0 {
                mesh.round_outline(rounds)?;
            }
            // With a `distance`, `direction` only says which way: the move is
            // `distance` long. Without one, `direction` is the whole move.
            let distance = number(command, "distance", 0.0)?;
            let direction = if command.get("direction").is_some() {
                let wanted = vec3(command, "direction", [0.0; 3])?;
                let len = (wanted[0] * wanted[0] + wanted[1] * wanted[1] + wanted[2] * wanted[2]).sqrt();
                if command.get("distance").is_some() && len > 1e-12 {
                    Some([wanted[0] / len * distance, wanted[1] / len * distance, wanted[2] / len * distance])
                } else {
                    Some(wanted)
                }
            } else {
                None
            };
            let change = if command.get("segments").is_some() || command.get("taper").is_some() {
                let direction = direction.ok_or("segments and taper extrude a run along a direction; give direction (the whole run, or its way with distance)")?;
                mesh.extrude_steps(direction, count(command, "segments", 1)?, number(command, "taper", 1.0)?)?
            } else {
                mesh.extrude_selection(distance, direction)?
            };
            with_selection(mesh, &change)
        }
        "select_inset" => {
            only(command, &["command", "thickness", "amount", "region", "round_outline"])?;
            let region = command.get("region").and_then(Value::as_bool) == Some(true);
            let rounds = count(command, "round_outline", 0)?;
            if rounds > 0 && !region {
                return Err("round_outline rounds a region's outline; give region: true".into());
            }
            if rounds > 0 {
                mesh.round_outline(rounds)?;
            }
            let thickness = if command.get("thickness").is_some() {
                "thickness"
            } else {
                "amount"
            };
            let depth = number(command, thickness, 0.0)?;
            let change = if region { mesh.inset_region(depth)? } else { mesh.inset_selection(depth)? };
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
            only(command, &["command", "position", "cuts", "offset", "distance"])?;
            let given = |key: &str| command.get(key).is_some();
            let change = if given("offset") || given("distance") {
                if given("position") || given("cuts") {
                    return Err("offset and distance put a support loop each side of the edge; position and cuts do not apply".into());
                }
                let world = given("distance");
                let amount = if world { number(command, "distance", 0.0)? } else { number(command, "offset", 0.2)? };
                mesh.offset_loop_cut(amount, world)?
            } else if given("cuts") {
                if given("position") {
                    return Err("cuts spaces the new loops evenly; position places the one cut".into());
                }
                mesh.loop_cuts(count(command, "cuts", 1)?)?
            } else {
                mesh.loop_cut_selection(number(command, "position", 0.5)?)?
            };
            with_selection(mesh, &change)
        }
        "select_fill" => {
            only(command, &["command", "part", "grid", "span", "offset", "smooth"])?;
            let grid = command.get("grid").and_then(Value::as_bool) == Some(true);
            let change = if grid {
                let opt = |key: &str| -> Result<Option<usize>, String> {
                    match command.get(key) {
                        None => Ok(None),
                        Some(_) => Ok(Some(usize::try_from(count(command, key, 0)?).map_err(|e| e.to_string())?)),
                    }
                };
                mesh.grid_fill_selection(crate::grid_fill::GridFill {
                    span: opt("span")?,
                    offset: opt("offset")?,
                    smooth: count(command, "smooth", 0)?,
                })?
            } else {
                for other in ["span", "offset", "smooth"] {
                    if command.get(other).is_some() {
                        return Err(format!("{other} is a grid fill option; give grid: true"));
                    }
                }
                mesh.fill_selection()?
            };
            into_part(mesh, command, &change)?;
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
            only(
                command,
                &["command", "factor", "repeat", "mode", "scale", "fade", "strict", "low", "high", "strength", "keep", "tangential"],
            )?;
            let fade = number(command, "fade", 0.0)?;
            if !(fade >= 0.0 && fade.is_finite()) {
                return Err("fade is 0 or more, in world units".into());
            }
            let before: std::collections::BTreeMap<u64, [f64; 3]> = if fade > 0.0 {
                mesh.selection.vertices.iter().filter_map(|v| mesh.model.vertices.get(v).map(|p| (*v, *p))).collect()
            } else {
                std::collections::BTreeMap::new()
            };
            if command.get("tangential").and_then(Value::as_bool) == Some(true) {
                if command.get("mode").is_some() || command.get("scale").is_some() || command.get("low").is_some() {
                    return Err("tangential slides vertices along the surface by factor and repeat; it takes no mode, scale or band options".into());
                }
                let set = mesh.selection.vertices.clone();
                mesh.tangential_relax(&set, number(command, "factor", 0.5)?, count(command, "repeat", 1)?);
                return Ok(Some(with_selection(mesh, &none)));
            }
            let band = command.get("mode").and_then(Value::as_str) == Some("band");
            for other in ["low", "high", "strength", "keep"] {
                if !band && command.get(other).is_some() {
                    return Err(format!("{other} is a band option; give mode: band"));
                }
            }
            if band {
                for other in ["factor", "scale", "strict"] {
                    if command.get(other).is_some() {
                        return Err(format!("mode band takes low, high, repeat, strength and keep; {other} does not apply"));
                    }
                }
                let (Some(low), Some(high)) = (command.get("low").and_then(Value::as_f64), command.get("high").and_then(Value::as_f64)) else {
                    return Err("mode band needs low and high: the shortest and longest wavelength to remove, in world units".into());
                };
                let done = mesh.band_smooth_selection(&crate::band_smooth::Band {
                    low,
                    high,
                    repeat: count(command, "repeat", 4)?,
                    strength: number(command, "strength", 1.0)?,
                    keep: number(command, "keep", 0.5)?,
                })?;
                if fade > 0.0 {
                    mesh.fade_to_selection_edge(&before, fade);
                }
                let mut reply = with_selection(mesh, &none);
                if let Value::Object(pairs) = &mut reply {
                    pairs.push(("moved".into(), size(done.moved)));
                    pairs.push(("held".into(), size(done.held)));
                    pairs.push(("max_shift".into(), float(done.max_shift)));
                }
                return Ok(Some(reply));
            }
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
        "lid_open" => {
            only(command, &["command", "ball", "width", "height", "offset", "falloff", "corner", "center", "facing"])?;
            let ball = command.get("ball").and_then(Value::as_str).ok_or("lid_open needs ball, the eyeball part")?;
            let (Some(width), Some(height)) = (command.get("width").and_then(Value::as_f64), command.get("height").and_then(Value::as_f64)) else {
                return Err("lid_open needs width and height: the opening seen along the gaze, in world units".into());
            };
            let ask = crate::lid::LidOpen {
                ball: ball.to_owned(),
                width,
                height,
                offset: number(command, "offset", 0.0008)?,
                falloff: number(command, "falloff", 0.008)?,
                corner: number(command, "corner", 0.3)?,
                center: if command.get("center").is_some() { Some(vec3(command, "center", [0.0; 3])?) } else { None },
                facing: if command.get("facing").is_some() { Some(vec3(command, "facing", [0.0; 3])?) } else { None },
            };
            let done = mesh.open_lid(&ask)?;
            let mut reply = with_selection(mesh, &none);
            if let Value::Object(pairs) = &mut reply {
                pairs.push(("rim".into(), size(done.rim)));
                pairs.push(("skin_moved".into(), size(done.skin_moved)));
                pairs.push(("width".into(), float(done.width)));
                pairs.push(("height".into(), float(done.height)));
                pairs.push(("off_ball".into(), float(done.off_ball)));
                pairs.push(("corners_off_ball".into(), size(done.corners_off_ball)));
                pairs.push(("deepest_inside".into(), float(done.deepest_inside)));
            }
            reply
        }
        "select_push_toward" => {
            only(command, &["command", "target", "distance", "offset", "proportional"])?;
            let goal = command.get("target").ok_or("select_push_toward needs target: {point}, {center, radius} or {part}")?;
            let target = if let Some(name) = goal.get("part").and_then(Value::as_str) {
                crate::push_toward::PushTarget::Part(name.to_owned())
            } else if goal.get("center").is_some() {
                crate::push_toward::PushTarget::Sphere {
                    center: vec3(goal, "center", [0.0; 3])?,
                    radius: number(goal, "radius", 0.0)?,
                }
            } else if goal.get("point").is_some() {
                crate::push_toward::PushTarget::Point(vec3(goal, "point", [0.0; 3])?)
            } else {
                return Err("target is {point: [x, y, z]}, {center: [x, y, z], radius} or {part: name}".into());
            };
            let distance = command.get("distance").and_then(Value::as_f64).ok_or("select_push_toward needs distance: the most each vertex moves, in world units")?;
            let done = mesh.push_toward(&target, distance, number(command, "offset", 0.0)?, proportional_of(command)?)?;
            let mut reply = with_selection(mesh, &none);
            if let Value::Object(pairs) = &mut reply {
                pairs.push(("moved".into(), size(done.moved)));
                pairs.push(("reached".into(), size(done.reached)));
                pairs.push(("max_move".into(), float(done.max_move)));
                pairs.push(("mean_move".into(), float(done.mean_move)));
            }
            reply
        }
        "rim_rings" => {
            only(command, &["command", "rings", "width", "margin"])?;
            let width = command.get("width").and_then(Value::as_f64).ok_or("rim_rings needs width: how far the rings spread from the rim, in world units")?;
            let done = mesh.rim_rings(count(command, "rings", 3)?, width, number(command, "margin", 2.0 * width)?)?;
            let mut reply = with_selection(mesh, &none);
            if let Value::Object(pairs) = &mut reply {
                pairs.push(("rim".into(), size(done.rim)));
                pairs.push(("added_vertices".into(), size(done.added_vertices)));
                pairs.push(("added_faces".into(), size(done.added_faces)));
                pairs.push(("skin_moved".into(), size(done.skin_moved)));
            }
            reply
        }
        "loop_bridge" => {
            only(command, &["command", "segments"])?;
            let done = mesh.loop_bridge(usize::try_from(count(command, "segments", 1)?).unwrap_or(1))?;
            let mut reply = with_selection(mesh, &none);
            if let Value::Object(pairs) = &mut reply {
                pairs.push(("chains".into(), Value::Array(done.counts.iter().map(|c| size(*c)).collect())));
                pairs.push(("closed".into(), Value::Bool(done.closed)));
                pairs.push(("resampled".into(), size(done.resampled)));
                pairs.push(("inner_vertices".into(), size(done.inner)));
                pairs.push(("bridge_faces".into(), size(done.faces)));
                pairs.push(("mean_gap".into(), float(done.mean_gap)));
                pairs.push(("max_gap".into(), float(done.max_gap)));
            }
            reply
        }
        "region_remesh" => {
            only(command, &["command", "length", "iterations", "project", "protect"])?;
            let mut protect = std::collections::BTreeSet::new();
            if let Some(names) = command.get("protect").and_then(Value::as_array) {
                for name in names {
                    let name = name.as_str().ok_or("protect is a list of saved selection names")?;
                    let saved = mesh.saved_selections.get(name).ok_or_else(|| format!("no saved selection {name}"))?;
                    protect.extend(saved.vertices.iter().copied());
                }
            }
            let ask = crate::region_remesh::RemeshAsk {
                length: number(command, "length", 0.0)?,
                iterations: usize::try_from(count(command, "iterations", 5)?).unwrap_or(5).min(50),
                project: command.get("project").and_then(Value::as_bool) != Some(false),
                protect,
            };
            let done = mesh.region_remesh(&ask)?;
            let mut reply = with_selection(mesh, &none);
            if let Value::Object(pairs) = &mut reply {
                for (k, v) in [("faces_before", done.faces_before), ("faces_after", done.faces_after), ("protected_faces", done.protected_faces), ("held_vertices", done.held_vertices), ("splits", done.splits), ("collapses", done.collapses), ("flips", done.flips)] {
                    pairs.push((k.into(), size(v)));
                }
                pairs.push(("length".into(), float(done.length)));
            }
            reply
        }
        "loop_report" => {
            only(command, &["command", "rings", "exclude_parts", "jag_limit", "band_limit", "top"])?;
            let mut exclude = std::collections::BTreeSet::new();
            if let Some(names) = command.get("exclude_parts").and_then(Value::as_array) {
                for name in names {
                    exclude.extend(mesh.part_vertices(name.as_str().ok_or("exclude_parts is a list of part names")?, true)?);
                }
            }
            let ask = crate::loop_report::LoopAsk {
                rings: usize::try_from(count(command, "rings", 2)?).unwrap_or(2).min(8),
                exclude,
                jag_limit: number(command, "jag_limit", 20.0)?,
                band_limit: number(command, "band_limit", 25.0)?,
                top: usize::try_from(count(command, "top", 5)?).unwrap_or(5),
            };
            let found = mesh.loop_report(&ask)?;
            let rings: Vec<Value> = found
                .rings
                .iter()
                .map(|(n, p, m)| object([("vertices", size(*n)), ("p95_deg", float(*p)), ("max_deg", float(*m))]))
                .collect();
            let worst: Vec<Value> = found
                .worst
                .iter()
                .map(|(v, at, d)| object([("vertex", size(usize::try_from(*v).unwrap_or(0))), ("at", Value::Array(at.iter().map(|c| float(*c)).collect())), ("jag_deg", float(*d))]))
                .collect();
            object([
                ("smooth", Value::Bool(found.smooth)),
                ("vertices", size(found.vertices)),
                ("closed", Value::Bool(found.closed)),
                ("turn_mean_deg", float(found.turn_mean)),
                ("turn_max_deg", float(found.turn_max)),
                ("jag_p95_deg", float(found.jag_p95)),
                ("jag_max_deg", float(found.jag_max)),
                ("rings", Value::Array(rings)),
                ("worst", Value::Array(worst)),
            ])
        }
        "junk_report" => {
            only(command, &["command", "all", "part", "sliver_deg", "fold_deg", "top", "skip_intended"])?;
            let scope: std::collections::BTreeSet<u64> = if command.get("all").and_then(Value::as_bool) == Some(true) {
                std::collections::BTreeSet::new()
            } else if let Some(name) = command.get("part").and_then(Value::as_str) {
                mesh.part_vertices(name, true)?
            } else if mesh.selection.vertices.is_empty() {
                return Err("junk_report needs a scope: select vertices, name a part, or all: true".into());
            } else {
                mesh.selection.vertices.clone()
            };
            let top = usize::try_from(count(command, "top", 12)?).unwrap_or(12);
            let found = mesh.junk_report(&scope, number(command, "sliver_deg", 10.0)?, number(command, "fold_deg", 100.0)?, top, command.get("skip_intended").and_then(Value::as_bool) == Some(true))?;
            let worst: Vec<Value> = found
                .worst
                .iter()
                .map(|j| {
                    object([
                        ("kind", string(j.kind)),
                        ("face", size(usize::try_from(j.face).unwrap_or(usize::MAX))),
                        ("at", array(j.at.iter().map(|x| float(*x)).collect())),
                        ("deg", float(j.deg)),
                    ])
                })
                .collect();
            object([
                ("clean", Value::Bool(found.clean())),
                ("faces", size(found.faces)),
                ("degenerate", size(found.degenerate)),
                ("slivers", size(found.slivers)),
                ("folds", size(found.folds)),
                ("intended_skipped", size(found.intended)),
                ("worst", array(worst)),
            ])
        }
        "select_subdivide" => {
            only(command, &["command"])?;
            let change = mesh.subdivide_selection()?;
            with_selection(mesh, &change)
        }
        "select_weld" => {
            only(command, &["command", "distance", "at"])?;
            let change = match command.get("at").and_then(Value::as_str) {
                None => mesh.weld_selection(number(command, "distance", 1e-4)?)?,
                Some("center" | "centre") => {
                    if command.get("distance").is_some() {
                        return Err("at: center merges the selected vertices to one point; distance does not apply".into());
                    }
                    mesh.merge_at_centre()?
                }
                Some(other) => return Err(format!("at is center, not {other}; leave it out to weld by distance")),
            };
            with_selection(mesh, &change)
        }
        "select_dissolve" => {
            only(command, &["command", "what"])?;
            let what = match command.get("what").and_then(Value::as_str) {
                Some(what) => what,
                None => match mesh.selection.mode {
                    crate::select::Mode::Face => "faces",
                    crate::select::Mode::Edge => "edges",
                    crate::select::Mode::Vertex => {
                        return Err("select_dissolve needs what (faces or edges) in vertex mode".into());
                    }
                },
            };
            let change = match what {
                "faces" => mesh.dissolve_faces()?,
                "edges" => mesh.dissolve_edges()?,
                other => return Err(format!("what is faces or edges, not {other}")),
            };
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
        "loop_to_outline" => loop_to_outline_command(mesh, command)?,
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
        "select_cast" => {
            only(command, &["command", "shape", "factor", "axis", "radius"])?;
            let factor = number(command, "factor", 1.0)?;
            match text(command, "shape")? {
                "sphere" => {
                    for other in ["axis", "radius"] {
                        if command.get(other).is_some() {
                            return Err(format!("{other} is for a cylinder; a sphere is centred on the selection"));
                        }
                    }
                    mesh.to_sphere(factor)?;
                }
                "cylinder" => {
                    let radius = match command.get("radius") {
                        Some(_) => Some(number(command, "radius", 0.0)?),
                        None => None,
                    };
                    mesh.to_cylinder(factor, vec3(command, "axis", [0.0, 1.0, 0.0])?, radius)?;
                }
                other => return Err(format!("shape is sphere or cylinder, not {other}")),
            }
            with_selection(mesh, &none)
        }
        "select_solidify" => {
            only(command, &["command", "thickness"])?;
            changed(&mesh.solidify_selection(number(command, "thickness", 0.0)?)?)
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
        "surface_quality" => surface_quality_command(mesh, command)?,
        "mask_selection" | "mask_invert" | "mask_blur" | "mask_clear"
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
                    "refine",
                    "value",
                ],
            )?;
            let path = point_list(command, "path")?;
            let kind = crate::deform_ops::Brush::parse(text(command, "kind")?)?;
            let spacing = number(command, "spacing", 0.25)?;
            let value = if command.get("value").is_some() {
                if kind != crate::deform_ops::Brush::Mask {
                    return Err("value is a mask target; it applies only to kind mask".into());
                }
                let v = number(command, "value", 0.0)?;
                if !(0.0..=1.0).contains(&v) {
                    return Err("value is 0 to 1".into());
                }
                Some(v)
            } else {
                None
            };
            let strength = if kind == crate::deform_ops::Brush::Mask
                && command.get("strength").is_none()
                && command.get("height").is_none()
            {
                [1.0, 1.0]
            } else {
                stroke_strength(command, kind, spacing)?
            };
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
                mirror: match command.get("mirror") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(axis)) => match axis.as_str() {
                        "x" => Some(0),
                        "y" => Some(1),
                        "z" => Some(2),
                        other => return Err(format!("mirror is \"x\", \"y\" or \"z\", not \"{other}\"")),
                    },
                    Some(other) => {
                        return Err(format!(
                            "mirror must be \"x\", \"y\", \"z\" or null, not {}",
                            genos_json::encode(other)
                        ));
                    }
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
                value,
            };
            let lock = Lock::of(mesh, command)?;
            if kind == crate::deform_ops::Brush::Mask && (command.get("lock").is_some() || command.get("only").is_some()) {
                return Err("a mask stroke paints the mask that lock and only use; leave them out".into());
            }
            let refine = command.get("refine").map(|_| number(command, "refine", 0.0)).transpose()?;
            let (dabs, touched, added) = lock.during(mesh, |mesh| match refine {
                Some(longest) => mesh.brush_stroke_refined(&stroke, longest),
                None => mesh.brush_stroke(&stroke).map(|(d, t)| (d, t, 0)),
            })?;
            object([("dabs", size(dabs)), ("touched", size(touched)), ("added", size(added))])
        }
        "save" => {
            only(command, &["command", "path"])?;
            let path = text(command, "path")?;
            let bytes = mesh.save_file(std::path::Path::new(path))?;
            object([("path", string(path)), ("bytes", size(bytes))])
        }
        "import_document" => {
            only(command, &["command", "path", "part", "parent", "bone", "at", "socket"])?;
            let path = text(command, "path")?;
            let mut other = Mesh::load_file(std::path::Path::new(path))?;
            // The import's origin goes to `at`, or to this document's socket.
            let origin = match (command.get("at"), command.get("socket")) {
                (Some(_), Some(_)) => return Err("give at or socket, not both".into()),
                (Some(_), None) => vec3(command, "at", [0.0; 3])?,
                (None, Some(_)) => {
                    let name = text(command, "socket")?;
                    mesh.links.sockets.iter().find(|s| s.name == name).map(|s| s.position).ok_or_else(|| format!("no socket named {name}"))?
                }
                (None, None) => [0.0; 3],
            };
            for p in other.model.vertices.values_mut() {
                *p = [p[0] + origin[0], p[1] + origin[1], p[2] + origin[2]];
            }
            let part = match command.get("part") {
                Some(_) => text(command, "part")?.to_owned(),
                None => std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).ok_or("name the import with part")?,
            };
            let parent = command.get("parent").map(|_| text(command, "parent")).transpose()?;
            let bone = command.get("bone").map(|_| text(command, "bone")).transpose()?;
            let done = mesh.import_document(&other, &part, parent, bone)?;
            let mut reply = with_selection(mesh, &done.change);
            if let Value::Object(pairs) = &mut reply {
                pairs.push(("part".to_owned(), string(part)));
                pairs.push(("parts".to_owned(), array(done.parts.into_iter().map(string).collect())));
                pairs.push(("unweighted".to_owned(), size(done.unweighted)));
            }
            reply
        }
        "load" => {
            only(command, &["command", "path"])?;
            let path = text(command, "path")?;
            let settings = mesh.settings;
            *mesh = Mesh::load_file(std::path::Path::new(path))?;
            mesh.settings = settings;
            let moved = mesh.repair_refs(std::path::Path::new("."));
            object([
                ("moved", array(moved.into_iter().map(string).collect())),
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
                    "normals", "radius", "light", "shading", "curvature_range", "light_dir",
                    "wire", "groups", "clip", "time", "part", "hide_slots", "worn", "hard_edges", "bones",
                ],
            )?;
            // The bones to draw, posed by the clip when one is given.
            let shown: Option<Vec<&str>> = match command.get("bones") {
                None | Some(Value::Bool(false)) => None,
                Some(Value::Bool(true)) => Some(mesh.model.bones.iter().map(|b| b.name.as_str()).collect()),
                Some(Value::Array(list)) => Some(list.iter().map(|v| v.as_str().ok_or("bones is true or a list of bone names")).collect::<Result<_, _>>()?),
                Some(_) => return Err("bones is true or a list of bone names".into()),
            };
            let drawn_bones: Vec<(String, crate::vec3::V3, Option<crate::vec3::V3>)> = match shown {
                None => Vec::new(),
                Some(names) => {
                    if let Some(missing) = names.iter().find(|n| !mesh.model.bones.iter().any(|b| b.name == **n)) {
                        return Err(format!("bones names {missing}, which is not a bone"));
                    }
                    let all: Vec<(String, crate::vec3::V3, Option<crate::vec3::V3>)> = match command.get("clip").and_then(Value::as_str) {
                        Some(clip) => mesh.sample_clip(clip, number(command, "time", 0.0)?, true)?.bones.into_iter().map(|(n, b)| (n, b.position, b.tail)).collect(),
                        None => mesh.model.bones.iter().map(|b| (b.name.clone(), b.position, b.tail)).collect(),
                    };
                    all.into_iter().filter(|(n, _, _)| names.contains(&n.as_str())).collect()
                }
            };
            let view = view_copy(mesh, command)?;
            let mesh: &Mesh = view.as_ref().unwrap_or(mesh);
            let yaw = number(command, "yaw", 0.0)?;
            let pitch = number(command, "pitch", 0.0)?;
            // A radius alone frames a close-up around center: it used to be
            // read only with frame feature and silently ignored otherwise.
            let default_frame = if command.get("radius").is_some() { "feature" } else { "all" };
            let framed = match command
                .get("frame")
                .and_then(Value::as_str)
                .unwrap_or(default_frame)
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
            if command.get("radius").is_some() && command.get("frame").and_then(Value::as_str).is_some_and(|f| f != "feature") {
                return Err("radius frames a close-up (frame feature); with frame all or selection give extent instead".into());
            }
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
            let normals = command.get("normals").and_then(Value::as_bool) == Some(true);
            let shading = match command.get("shading").and_then(Value::as_str) {
                Some(given) => crate::views::Shading::parse(given, command.get("curvature_range").and_then(Value::as_f64))?,
                None if normals => crate::views::Shading::Normals,
                None if headlight => crate::views::Shading::Headlight,
                None => crate::views::Shading::Studio,
            };
            // Hard edges split the drawn copy where faces turn more than this many degrees.
            let hard = match command.get("hard_edges") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_f64().filter(|d| (0.0..=180.0).contains(d)).ok_or("hard_edges is an angle in degrees, 0 to 180")?),
            };
            let split = hard.map(|d| mesh.split_hard_edges(d));
            let mut rendered = split.as_ref().unwrap_or(mesh).render_shaded(&camera, pixels, shading);
            if command.get("light_dir").is_some() {
                // One key light from a world direction (toward the light), to
                // match a reference photo's lighting.
                rendered.rgb = Mesh::key_lit(&rendered.shaded, &camera, vec3(command, "light_dir", [0.0, 0.0, 1.0])?);
            }
            if command.get("wire").and_then(Value::as_bool) == Some(true) {
                let shaded = rendered.shaded.clone();
                mesh.draw_wire(&camera, pixels, &shaded, &mut rendered.rgb);
            }
            if !drawn_bones.is_empty() {
                let shaded = rendered.shaded.clone();
                Mesh::draw_bones(&camera, pixels, &shaded, &drawn_bones, &mut rendered.rgb);
            }
            let mut legend: Vec<Value> = Vec::new();
            if let Some(shown) = command.get("groups") {
                let names: Vec<String> = match shown {
                    Value::Bool(true) => mesh.groups.keys().cloned().collect(),
                    Value::Array(a) => a.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
                    Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_) => {
                        return Err("groups is true (all) or a list of group names".into())
                    }
                };
                let clay = rendered.shaded.clone();
                let colours = mesh.groups_overlay(&camera, pixels, &names, &clay, &mut rendered.rgb)?;
                legend = colours.into_iter().map(|(name, colour)| object([("group", string(name)), ("colour", string(colour))])).collect();
            }
            let shaded = &rendered.shaded;
            let path = text(command, "png")?;
            std::fs::write(path, crate::raster::png(&rendered.rgb, pixels, pixels))
                .map_err(|e| format!("could not write {path}: {e}"))?;
            let covered = shaded.covered.iter().filter(|c| **c).count();
            let mut reply = object([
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
                ("curvature_range", rendered.range.map_or(Value::Null, float)),
                ("bones", size(drawn_bones.len())),
            ]);
            if !legend.is_empty() {
                if let Value::Object(pairs) = &mut reply {
                    pairs.push(("legend".into(), array(legend)));
                }
            }
            reply
        }
        "set_slot" => {
            only(command, &["command", "name", "order", "optional", "default", "options", "alternatives", "active", "none"])?;
            mesh.set_slot(crate::layers::Slot::from_json(command)?)?;
            slots_json(mesh)
        }
        "remove_slot" => {
            only(command, &["command", "name"])?;
            mesh.remove_slot(text(command, "name")?)?;
            slots_json(mesh)
        }
        "set_active" => {
            only(command, &["command", "slot", "option", "part"])?;
            let option = if command.get("option").is_some() { text(command, "option")? } else { text(command, "part")? };
            mesh.set_active(text(command, "slot")?, option)?;
            slots_json(mesh)
        }
        "links" | "set_skeleton" | "set_anim" | "set_clip_sets" | "set_action" | "remove_action" | "set_socket" | "remove_socket" => crate::links::command(mesh, command)?,
        "sockets" => {
            only(command, &["command", "wear", "clip", "time"])?;
            let worn = wear_choices(command)?;
            let placed = match command.get("clip") {
                None | Some(Value::Null) => crate::layers::resolved_sockets(mesh, &worn),
                Some(_) => {
                    let pose = mesh.sample_clip_worn(text(command, "clip")?, number(command, "time", 0.0)?, false, &worn)?;
                    let resolved = crate::layers::resolved_sockets(mesh, &worn);
                    resolved.iter().map(|s| crate::surface_socket::place(mesh, s, &pose.vertices).unwrap_or_else(|| s.clone())).collect()
                }
            };
            object([("sockets", array(placed.iter().map(crate::links::Socket::to_json).collect())), ("worn", worn_json(mesh, &worn))])
        }
        "slots" => {
            only(command, &["command"])?;
            slots_json(mesh)
        }
        "set_option_effects" => {
            only(command, &["command", "slot", "option", "hides", "shapes", "sockets"])?;
            let hides = command.get("hides").map(|h| crate::layers::hides_from(Some(h))).transpose()?;
            let shapes = command.get("shapes").map(|s| crate::layers::shapes_from(Some(s))).transpose()?;
            let sockets = command.get("sockets").map(|s| crate::links::sockets_on(Some(mesh), Some(s))).transpose()?;
            if hides.is_none() && shapes.is_none() && sockets.is_none() {
                return Err("set_option_effects needs hides, shapes, sockets or some of them".into());
            }
            mesh.set_option_effects_with(text(command, "slot")?, text(command, "option")?, hides, shapes, sockets)?;
            slots_json(mesh)
        }
        "worn" => {
            only(command, &["command", "wear"])?;
            worn_json(mesh, &wear_choices(command)?)
        }
        "layer_check" => {
            only(command, &["command", "reach", "poses", "summary"])?;
            let poses = match command.get("poses").and_then(Value::as_str).unwrap_or("all") {
                "all" => crate::layers::Poses::All,
                "clips" => crate::layers::Poses::Clips,
                "rest" => crate::layers::Poses::Rest,
                other => return Err(format!("poses is all (stress poses and clip keys), clips or rest, not {other}")),
            };
            // A character's clips are mostly in its clip sets: check by those too.
            let (sets, problems, held) = if poses == crate::layers::Poses::Rest { (0, Vec::new(), None) } else {
                let (copy, sets, problems) = with_clip_sets(mesh);
                (sets, problems, Some(copy))
            };
            let checked = held.as_ref().unwrap_or(mesh);
            let reports = checked.layer_check_posed(number(command, "reach", 0.05)?, poses)?;
            let fails = |r: &&crate::layers::PairReport| !r.rest.vertices.is_empty() || r.worst_pose.is_some();
            let failing = reports.iter().filter(fails).count();
            // A summary names only the failing pairs, each by its worst frame:
            // on a dressed character the full reply was ~3.5 KB a call.
            let listed: Vec<Value> = if command.get("summary").and_then(Value::as_bool) == Some(true) {
                reports.iter().filter(fails).map(pair_summary_json).collect()
            } else {
                reports.iter().map(pair_json).collect()
            };
            object([
                ("ok", Value::Bool(failing == 0)),
                ("checked", size(reports.len())),
                ("failing", size(failing)),
                ("poses", size(reports.first().map_or(0, |r| r.poses))),
                ("clip_sets", size(sets)),
                ("problems", array(problems.into_iter().map(string).collect())),
                ("worn", worn_json(mesh, &std::collections::BTreeMap::new())),
                ("pairs", array(listed)),
            ])
        }
        "fit_to_layer" => {
            only(command, &["command", "parts", "under", "option", "wear", "name", "thickness", "gap", "reach", "smooth", "rigid", "attach"])?;
            let option = command.get("option").ok_or("fit_to_layer needs option: {slot, option} (option none for nothing on)")?;
            let params = crate::fit::FitParams {
                parts: names_of(command, "parts")?,
                under: names_of(command, "under")?,
                slot: text(option, "slot")?.to_owned(),
                option: text(option, "option")?.to_owned(),
                wear: wear_choices(command)?,
                name: command.get("name").and_then(Value::as_str).map(str::to_owned),
                thickness: command.get("thickness").filter(|v| !v.is_null()).map(|v| v.as_f64().ok_or("thickness is metres")).transpose()?,
                gap: number(command, "gap", 0.003)?,
                reach: number(command, "reach", 0.1)?,
                smooth: smooth_passes(command)?,
                rigid: if command.get("rigid").is_some() { names_of(command, "rigid")? } else { Vec::new() },
                attach: number(command, "attach", 0.03)?,
            };
            let r = mesh.fit_to_layer(&params)?;
            object([
                ("name", string(r.name)),
                ("inner", size(r.inner)),
                ("outer", size(r.outer)),
                ("moved", size(r.moved)),
                ("max_offset", float(r.max_offset)),
                ("max_gap", float(r.max_gap)),
                ("min_height", float(r.min_height)),
                ("rigid", Value::Object(r.rigid.into_iter().map(|(p, n)| (p, size(n))).collect())),
            ])
        }
        "contact_check" => {
            only(command, &["command", "parts", "except", "under", "wear", "reach"])?;
            let except = if command.get("except").is_some() { names_of(command, "except")? } else { Vec::new() };
            let found = mesh.contact(&names_of(command, "parts")?, &except, &names_of(command, "under")?, &wear_choices(command)?, number(command, "reach", 0.05)?)?;
            object([(
                "parts",
                array(
                    found
                        .into_iter()
                        .map(|c| {
                            object([
                                ("part", string(c.part)),
                                ("judged", size(c.judged)),
                                ("inside", size(c.inside)),
                                ("max_depth", float(c.max_depth)),
                                ("max_gap", float(c.max_gap)),
                                ("mean_gap", float(c.mean_gap)),
                                ("p95_gap", float(c.p95_gap)),
                            ])
                        })
                        .collect(),
                ),
            )])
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

/// A list of part names in `field`.
fn names_of(command: &Value, field: &str) -> Result<Vec<String>, String> {
    command
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{field} is a list of part names"))?
        .iter()
        .map(|v| v.as_str().map(str::to_owned).ok_or_else(|| format!("{field} is a list of part names")))
        .collect()
}

/// `smooth`: smoothing passes, 0 to 100 (default 4).
fn smooth_passes(command: &Value) -> Result<usize, String> {
    match command.get("smooth") {
        None | Some(Value::Null) => Ok(4),
        Some(v) => v.as_u64().filter(|n| *n <= 100).and_then(|n| usize::try_from(n).ok()).ok_or_else(|| "smooth is a count of passes, 0 to 100".to_owned()),
    }
}

/// `wear`: slot name to option name (`none` for no option), over the active options.
fn wear_choices(command: &Value) -> Result<std::collections::BTreeMap<String, String>, String> {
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
fn worn_json(mesh: &Mesh, choices: &std::collections::BTreeMap<String, String>) -> Value {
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
fn view_copy(mesh: &Mesh, command: &Value) -> Result<Option<Mesh>, String> {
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
fn posed_copy(mesh: &Mesh, command: &Value) -> Result<Option<Mesh>, String> {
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
fn axes_of(command: &Value) -> Result<Vec<[f64; 3]>, String> {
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
fn into_part(mesh: &mut Mesh, command: &Value, change: &Change) -> Result<(), String> {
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
