#![expect(
    clippy::must_use_candidate,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]

//! The command catalogue the MCP port lists. Each command takes one JSON object.

use genos_mcp::command::CommandSpec;
use genos_mcp::json;

fn spec(name: &str, description: &str) -> CommandSpec {
    CommandSpec {
        name: name.into(),
        description: description.into(),
        schema: json::object([
            ("type", json::string("object")),
            ("additionalProperties", json::bool(true)),
        ]),
    }
}

/// The sections of the catalogue, in the order `list_commands` gives them.
pub const SECTIONS: [&str; 6] = ["scene", "lighting", "render", "capture", "editor", "mesh"];

/// The section a command belongs to, by its name. `lighting` is lights, GI and
/// the lighting settings. `render` is reflections, HDR, fog, particles and
/// materials. `scene` is what is loaded and how time runs. `capture` reads the
/// picture. `editor` is the program's own knobs and windows. `mesh` is the
/// mesh viewer and mesh-workbench.
pub fn section_of(name: &str) -> &'static str {
    if matches!(name, "set_transform" | "set_material" | "spawn" | "delete" | "undo") {
        return "scene";
    }
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    if name.starts_with("mesh_") {
        "mesh"
    } else if has(&["reflection", "hdr", "fog", "particle", "material"]) || name.starts_with("fx") {
        "render"
    } else if has(&["lighting", "preset", "gi_metrics", "level0", "cone"]) || name == "lights" || name == "light" {
        "lighting"
    } else if has(&["capture", "luminance", "flicker", "reference", "compare"]) || ["view", "diff", "timing"].contains(&name) {
        "capture"
    } else if name.starts_with("editor_gizmo")
        || name.starts_with("editor_asset")
        || name == "editor_viewer"
        || has(&["debug_settings", "fps_counter", "event_loop", "menu_settings", "list_commands"])
        || name == "knobs"
    {
        "editor"
    } else {
        "scene"
    }
}

/// The name a client sees: the section, a dot, and the command's name without
/// the section's own word (`lighting.get_settings` for `get_lighting_settings`,
/// `mesh.view` for `mesh_view`). A name that already has a dot is kept
/// (`fx.spawn`). The registered name stays as a deprecated alias, and is the
/// name a script uses: a Rhai name has no dot.
pub fn public_name(name: &str) -> String {
    if name.contains('.') {
        return name.to_string();
    }
    let section = section_of(name);
    let rest = name
        .strip_prefix(&format!("{section}_"))
        .map(str::to_string)
        .or_else(|| {
            // The section as a whole word inside the name: `load_scene`, not `list_scenes`.
            let word = format!("_{section}");
            let at = name.find(&word)?;
            let after = &name[at + word.len()..];
            (after.is_empty() || after.starts_with('_')).then(|| format!("{}{after}", &name[..at]))
        })
        .filter(|rest| !rest.is_empty())
        .unwrap_or_else(|| name.to_string());
    format!("{section}.{rest}")
}

/// (public name, registered name) for every command: [`genos_mcp::command::publish`].
pub fn public_names() -> Vec<(String, String)> {
    specs().into_iter().map(|spec| (public_name(&spec.name), spec.name)).collect()
}

/// Every command [`crate::Tools`] runs. Shared by MCP, `POST /cmd/<name>` and
/// scripts. Each description starts with its section in brackets, so a flat
/// tool list still reads in groups.
pub fn specs() -> Vec<CommandSpec> {
    let mut specs = plain_specs();
    specs.extend(genos_mcp::inspect::command_specs());
    specs.extend(asset_specs());
    specs.extend(mesh_document_specs());
    specs.push(spec(
        "list_commands",
        "The command catalogue grouped by section (scene, lighting, render, capture, editor, mesh): each command's name and description. section (optional) gives one section only.",
    ));
    for spec in &mut specs {
        spec.description = format!("[{}] {}", section_of(&spec.name), spec.description);
        if let Some(schema) = tool_schema(&spec.name) {
            spec.schema = schema;
        }
    }
    specs
}

/// The JSON schema of a tool's arguments, for the tools that declare one
/// (the mesh tools and `camera`). The viewer's own tools name
/// every field and refuse another. A family tool takes one mesh-workbench
/// command object: its `command` name is required and its other fields are
/// mesh-workbench's, which publishes no schema for them (`mesh_help` reads
/// them).
pub fn tool_schema(name: &str) -> Option<json::Value> {
    let text = match name {
        "editor_asset_list" => r#"{"type":"object","additionalProperties":false,"properties":{"kind":{"type":"string","enum":["model","mesh","source","texture","material","sound","scene","script"],"description":"Only this kind."},"query":{"type":"string","description":"Only paths containing this text, any case."},"scene":{"type":"string","description":"Only what this scene uses: a scene name, or current for the open scene."},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":1000,"description":"Default 100."}}}"#,
        "editor_asset_panel" => r#"{"type":"object","additionalProperties":false,"properties":{"open":{"type":"boolean","description":"Show or hide the asset window."},"kind":{"type":"string","enum":["all","model","mesh","source","texture","material","sound","scene","script"]},"search":{"type":"string","description":"The search text; empty clears it."},"used_in_scene":{"type":"boolean","description":"Only what the open scene uses."},"choose":{"type":"string","description":"An asset path to select and preview; empty clears it."}}}"#,
        "editor_asset_thumbnail" => r#"{"type":"object","additionalProperties":false,"properties":{"path":{"type":"string","description":"A png or jpg texture path from editor_asset_list."},"edge":{"type":"integer","minimum":1,"maximum":256,"description":"The longer side in pixels. Default 64."}},"required":["path"]}"#,
        // No declared fields left a client to guess, and one sent the vectors as strings.
        "camera" => r#"{"type":"object","properties":{"position":{"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3,"description":"Where the eye is, metres."},"yaw":{"type":"number","description":"Degrees."},"pitch":{"type":"number","description":"Degrees."},"look_at":{"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3,"description":"A point to face; sets yaw and pitch."},"path":{"type":"array","items":{"type":"array","items":{"type":"number"},"minItems":5,"maxItems":5},"description":"[[x, y, z, yaw, pitch], ...] flown over frames."},"frames":{"type":"integer","minimum":1,"description":"Frames the path takes. Default 60."}}}"#,
        "mesh_docs" => r#"{"type":"object","additionalProperties":false,"properties":{}}"#,
        "mesh_doc_open" => r#"{"type":"object","additionalProperties":false,"properties":{"name":{"type":"string","minLength":1,"description":"The name the document is held under."},"workspace":{"type":"string","description":"The mesh-workbench workspace directory to open."},"native":{"type":"object","additionalProperties":false,"description":"Open a native mesh instead: {} is empty, primitive is {kind: cuboid|cylinder|uv_sphere|grid, and its sizes}, import is a project directory or project.json to read.","properties":{"primitive":{"type":"object","properties":{"kind":{"type":"string","enum":["cuboid","cylinder","uv_sphere","grid"]}},"required":["kind"],"additionalProperties":true},"import":{"type":"string"}}},"asset":{"type":"object","additionalProperties":false,"description":"Open a bundled mesh asset instead: {} is an empty one."}},"required":["name"]}"#,
        "mesh_doc_close" | "mesh_doc_journal" => r#"{"type":"object","additionalProperties":false,"properties":{"name":{"type":"string","description":"The open document."}},"required":["name"]}"#,
        "mesh_doc_command" => r#"{"type":"object","additionalProperties":false,"properties":{"name":{"type":"string","description":"The open document the command goes to."},"command":{"description":"One mesh-workbench command object, or a list of up to 1024.","oneOf":[{"type":"object","properties":{"command":{"type":"string"}},"required":["command"],"additionalProperties":true},{"type":"array","items":{"type":"object","properties":{"command":{"type":"string"}},"required":["command"],"additionalProperties":true},"minItems":1,"maxItems":1024}]},"author":{"type":"string","description":"Who the journal names. Default agent."},"expect_revision":{"type":"integer","minimum":0,"description":"Run only if the document is still at this revision."},"timeout_s":{"type":"number","exclusiveMinimum":0,"description":"Seconds to wait for the reply (default 120). A command still running then replies {job, status: running}; job_status collects its reply."}},"required":["name","command"]}"#,
        "mesh_doc_place" => r#"{"type":"object","additionalProperties":false,"properties":{"name":{"type":"string","description":"The open native mesh or mesh asset to draw."},"scene":{"type":"string","description":"The scene it goes in. Only the open one can be named; omit it for that."},"translation":{"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3,"description":"World position x y z. Default 0 0 0."},"rotation":{"type":"array","items":{"type":"number"},"minItems":4,"maxItems":4,"description":"A quaternion x y z w. Default none."},"scale":{"description":"One number, or x y z, above 0. Default 1.","oneOf":[{"type":"number","exclusiveMinimum":0},{"type":"array","items":{"type":"number","exclusiveMinimum":0},"minItems":3,"maxItems":3}]}},"required":["name"]}"#,
        "mesh_doc_undo" => r#"{"type":"object","additionalProperties":false,"properties":{"name":{"type":"string","description":"The open document to undo."},"author":{"type":"string","description":"Who the journal names. Default agent."},"steps":{"type":"integer","minimum":1,"description":"How many edits to step. Default 1."},"redo":{"type":"boolean","description":"Step forward through undone edits instead. A new edit clears them."}},"required":["name"]}"#,
        "mesh_context" => r#"{"type":"object","additionalProperties":false,"properties":{"screenshot":{"type":"boolean","description":"false leaves the picture out. Default true: the reply's screenshot gives the saved file's path."},"edits":{"type":"integer","minimum":0,"maximum":32,"description":"How many of the latest edits to list. Default 8."}}}"#,
        "mesh_preview" => r#"{"type":"object","additionalProperties":false,"properties":{"commands":{"type":"array","items":{"type":"object","properties":{"command":{"type":"string","description":"The mesh-workbench command name."}},"required":["command"],"additionalProperties":true},"minItems":1,"maxItems":128,"description":"The edits to prepare as one transaction and show."},"guards":{"type":"object","description":"mesh-workbench transaction guards, for example {\"no_new_defects\": true}."},"commit":{"type":"boolean","description":"true commits the transaction that is shown."},"discard":{"type":"boolean","description":"true drops the preview and shows the live mesh."}}}"#,
        "mesh_commands" => r#"{"type":"object","additionalProperties":false,"properties":{"command":{"type":"string","description":"One mesh-workbench command name: reply with its fields, its reference text and a schema."},"family":{"type":"string","enum":["mesh_object","mesh_select","mesh_material","mesh_rig","mesh_animation","mesh_query","mesh_document","mesh_edit"],"description":"List only that tool's commands."}}}"#,
        "mesh_view" => r#"{"type":"object","properties":{"pick":{"type":"string","enum":["face","object","vertex"],"description":"What a click selects."},"hide":{"type":"array","items":{"type":"integer","minimum":0},"description":"Object ids to hide in the viewer."},"show":{"type":"array","items":{"type":"integer","minimum":0},"description":"Object ids to show again."},"solo":{"type":"array","items":{"type":"integer","minimum":0},"description":"Show only these object ids."},"show_all":{"type":"boolean","description":"true shows every object."},"shade":{"type":"string","enum":["shaded","textured","material","wireframe","uv_checker","vertex_colors","vertex_color_shaded","object_ids","face_ids","collection_ids","face_orientation","tessellation","normals","depth","silhouette"],"description":"orientation and topology (mesh-workbench's names) are also accepted for face_orientation and wireframe."},"look":{"type":"string","enum":["+x","-x","+y","-y","+z","-z","frame"],"description":"The side the camera stands on, or frame the mesh."},"replay":{"description":"A recorded state: next, previous, live, play, stop, or {session, event}.","oneOf":[{"type":"string","enum":["next","previous","live","play","stop"]},{"type":"object","properties":{"session":{"type":"string"},"event":{"type":"integer","minimum":0}},"additionalProperties":false}]},"turntable":{"type":"boolean","description":"Turn the camera about the mesh."},"pose":{"description":"rest, stop, or {clip, time} / {clip, play: true}.","oneOf":[{"type":"string","enum":["rest","stop"]},{"type":"object","properties":{"clip":{"type":"string"},"time":{"type":"number"},"play":{"type":"boolean"}},"required":["clip"],"additionalProperties":false}]},"bones":{"type":"boolean","description":"Draw the rig's joints and bones."},"surfaces":{"type":"boolean","description":"false hides the mesh surfaces (bones only)."},"solo_match":{"type":"string","description":"Show only objects whose name contains this text."},"hide_match":{"type":"string","description":"Hide objects whose name contains this text."},"solo_collection":{"type":"integer","minimum":0,"description":"A collection id."},"hide_collection":{"type":"integer","minimum":0,"description":"A collection id."},"event":{"type":"integer","minimum":1,"description":"Return what command N of the session sent and its reply."},"grid":{"type":"boolean","description":"false hides the ground grid."},"shadow":{"type":"boolean","description":"false hides the contact shadow."},"panel":{"type":"boolean","description":"false closes the Objects and Replay panel on the picture; true opens it."},"labels":{"type":"boolean","description":"false hides the vertex and face ID labels of the wireframe (topology) shade."},"command_filter":{"type":"string","description":"Text that narrows the Replay panel's commands by name. Empty lists the latest."},"workspace":{"type":"string","description":"Open another mesh-workbench workspace: a directory, absolute or under the current directory. One with no project.json is an empty workspace."},"projection":{"type":"string","enum":["perspective","orthographic"],"description":"orthographic is a parallel projection: no perspective."},"filter":{"type":"string","description":"Text that narrows the window's Objects panel. Empty lists everything."}},"additionalProperties":false}"#,
        "mesh_selection" => r#"{"type":"object","properties":{"objects":{"type":"array","items":{"type":"integer","minimum":0},"description":"Replace the selected objects."},"faces":{"type":"array","items":{"type":"integer","minimum":0},"description":"Replace the selected faces."},"vertices":{"type":"array","items":{"type":"integer","minimum":0},"description":"Replace the selected vertices."},"note":{"type":"string","description":"What the person wants done with the selection."},"clear":{"type":"boolean","description":"true empties the selection first."},"grow":{"type":"string","enum":["connected","loop"],"description":"connected adds everything joined to the selection; loop adds the ring of four-sided faces through two selected neighbouring faces."}},"additionalProperties":false}"#,
        "mesh_pick" => r#"{"type":"object","properties":{"screen":{"type":"array","items":{"type":"number","minimum":0,"maximum":1},"minItems":2,"maxItems":2,"description":"[x, y], origin top left. Default the centre."},"mode":{"type":"string","enum":["face","object","vertex"]},"select":{"type":"string","enum":["set","add","none"]},"box":{"type":"array","items":{"type":"number"},"minItems":4,"maxItems":4,"description":"[x0, y0, x1, y1] in screen coordinates: select everything inside by mode."},"lasso":{"type":"array","items":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2},"minItems":3,"description":"A closed path of [x, y] screen points: select everything inside by mode."},"through":{"type":"boolean","description":"With box or lasso: true also selects what is behind another surface. Default false."}},"additionalProperties":false}"#,
        "mesh_help" => r#"{"type":"object","properties":{"topic":{"type":"string","description":"A help topic, for example command-api."},"all":{"type":"boolean","description":"true lists every topic."},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1}},"additionalProperties":false}"#,
        "mesh_command" => r#"{"type":"object","properties":{"command":{"description":"One mesh-workbench command object, or a list of up to 1024.","oneOf":[{"type":"object","properties":{"command":{"type":"string","description":"The mesh-workbench command name."}},"required":["command"],"additionalProperties":true},{"type":"array","items":{"type":"object","properties":{"command":{"type":"string","description":"The mesh-workbench command name."}},"required":["command"],"additionalProperties":true},"minItems":1,"maxItems":1024}]}},"additionalProperties":false,"required":["command"]}"#,
        "mesh_object" | "mesh_select" | "mesh_material" | "mesh_rig" | "mesh_animation" | "mesh_query" | "mesh_document"
        | "mesh_edit" => r#"{"type":"object","properties":{"command":{"type":"string","description":"The mesh-workbench command name."}},"required":["command"],"additionalProperties":true}"#,
        _ => return None,
    };
    json::parse(text).ok()
}

fn plain_specs() -> Vec<CommandSpec> {
    vec![
        spec("status", "Frame, pause state, view, camera, and whether the lighting has settled (stable, still_frames, picture_settled, cache_rays)."),
        spec("knobs", "List every knob the example publishes, with range and step. With name and value, set one first."),
        spec("lights", "Every light: position, colour, range, distance, in_view, screen_share, impact (colour luminance x screen share), on."),
        spec(
            "light",
            "Edit a light: add (position, color, intensity), or index with on, color, intensity, position, path [[x,y,z],..] + frames (+ loop), remove, reset, solo; solo_off clears a solo and does not need an index.",
        ),
        spec("level0_voxels", "Level-0 cascade voxels within radius (default 0.75 m) of around [x,y,z]: cell, level, axis, position, radiance, filled ring slots, and the four parent cells at twice the size (found, position, weight, radiance). Reply only; writes no file."),
        spec("objects", "Every solid: index, position, yaw, size, colour, edited."),
        spec("object", "Edit solid index: position, yaw, spin (rad/s), freeze (true/false), path [[x,y,z],..] + frames (+ loop), roughness and metallic (0-1, reference trace only until the specular pass lands), reset. Unknown fields are an error."),
        spec("camera", "Set position [x,y,z], yaw, pitch, look_at [x,y,z], or path [[x,y,z,yaw,pitch],..] over frames. Returns the pose."),
        spec("time", "pause (bool), fixed_dt (s; 0 or real_time: true for wall time)."),
        spec("step", "Advance a paused scene by frames (default 1) and reply after them. accepted is the present count when the step was taken. frame is accepted plus frames."),
        spec("wait", "Reply after frames (default 1). Scene time runs unless paused. accepted is the present count when the wait was taken. frame is accepted plus frames. A status read from the previous command is one present behind accepted: that command returned while the next present was already open, and take() had already run."),
        spec(
            "wait_settled",
            "Reply when the lighting has settled and a frame drawn from its held light is on screen, for quiet_frames (default 3), or after timeout_frames (default 600). Reply says settled true/false, frames, wall_ms, still_frames, frame, and settled_frame. frames counts presents until settle and does not include then_frames. then_frames (optional) draws that many presents after the settle present before replying; with path, width, and height it saves the last of those presents. settled_frame is the settle present. frame is the saved present, so the pixels and the id are that same present. A capture command sent after this reply cannot name that present: it has already been drawn.",
        ),
        spec(
            "view",
            "What the picture shows: mode full, direct, bounce, nobounce (direct), albedo, normal, depth, light:I, variance, path, voxels.",
        ),
        spec(
            "capture",
            "Save the picture: path (relative to the shot dir), mode (a view), width/height (resampled), name (keep in memory for diff), region [x,y,w,h] in 0..1 for the luminance in the reply. ui (default false) leaves out the debug menu, the menu tab, the frame-rate plate, and tool overlays. frame (optional) is a present index still to be drawn. The saved pixels are that present and the reply's frame is the same index. A frame already presented is an error. The targeted present with no pixels is an error and is not replaced by a later present.",
        ),
        spec("captures", "Save several views in consecutive frames: modes [..], prefix, width, height. ui (default false) leaves out the debug menu, the menu tab, the frame-rate plate, and tool overlays."),
        spec("luminance", "Mean, min and max linear luminance and black share of region [x,y,w,h] (0..1) in mode."),
        spec(
            "diff",
            "Per-pixel diff: a and b (capture names or PNG paths), or mode_a and mode_b drawn now. threshold (0..255, default 8), gain, out (diff PNG), region.",
        ),
        spec(
            "flicker",
            "Frame-to-frame change over frames (default 60): mean_delta, max_delta, pops (changes over threshold, default 0.03 luminance), popped_share, mean_range. region, mode, heatmap (PNG path), frames_dir (save every frame).",
        ),
        spec(
            "reference",
            "Ground truth: path-trace the scene as drawn this frame from the camera pose on the CPU (unlimited bounce, next-event direct light, no probes), off the frame thread. Traces in passes of spp paths per pixel (default 64) until the mean relative noise of a pixel is at most noise (default 0.03), max_spp (default 16384) or seconds (default 300) run out; bounces (default inf; 0 = direct only), width/height (default the picture, at most 320 wide), name (stored as, default reference), prefix (files <prefix>-reference.png), aov (full, default; or specular: also write <prefix>-reference-spec.png, the GGX lobe of solids given roughness/metallic by object, alone and without fog; such traces skip the cache and gpuref). A glTF scene is traced as its triangles (textured albedo and emission, alpha holes) together with the analytic shapes; the reply's geometry is then shapes+gltf. Pause first: the trace is of one moment. A trace is kept in cache (default target/reference-cache or $GENOS_REFERENCE_CACHE; \"off\" never) and reused for the same scene, pose, size and bounces when it is as converged as asked. measure (bool, default false; scripted/headless): exactly one frame (one lighting update) is drawn after the request, frames is ignored, then the frame thread joins the CPU trace, so window events wait until it ends. Replies with the path, spp done, noise, trace_seconds, coverage.",
        ),
        spec(
            "compare",
            "Trace a reference (as `reference`, or reuse a stored one: reference: name), then capture the live picture (mode, default full; frames: N waits N frames after the trace starts; measure: true takes the frame drawn after the request (after frames) as live, then joins the trace: one lighting update, window events wait; or live: a capture name/PNG) and compare in linear luminance on block x block averages (default 2; the reference's noise falls with the block side). Saves <prefix>-reference.png, -live.png, -heatmap.png (red too bright, blue too dark, full at 50% error). Replies mean_abs, mean_rel (share of the light that is wrong), p95_abs, p95_rel, bias (+ too bright), ref_mean, live_mean and regions (grid, default [3,3], row-major mean_rel and bias). region limits it. ui (default false) leaves out the debug menu, the menu tab, the frame-rate plate, and tool overlays.",
        ),
        spec("timing", "Frame time breakdown over the last frames (default 60): fps, frame, draw CPU, GPU."),
        spec(
            "gi_metrics",
            "GI pass times and work counters since the last reset. Passes: direct, atrous, compose, trace, filter, gather, resolve, and lighting. Counters: rays, cache_entries_refreshed, lamps_shaded. spec_ms is the specular pass and reads 0 until that pass exists (ADR 0024). resolve is gather + filter + compose and is not added again into lighting. reset true clears the window and <out>/gi/frames.csv. write NAME saves <out>/gi/NAME.csv (p50, p99) and NAME-frames.csv. Requires --gi-metrics at launch. GENOS_GI_METRICS applies only when that argument was omitted. One frame behind the draw.",
        ),
        spec(
            "get_lighting_settings",
            "The lighting settings in force (text form) and the last collected GPU pass: name, milliseconds, and dispatch count. One frame behind the draw that just finished.",
        ),
        spec(
            "set_lighting_settings",
            "Partial lighting update. Keys match the settings text (direct, shadows, gi, bounces, probes, …). A text field overlays key=value lines. The scene keeps the result; a renderer override is cleared. Applies on the next draw.",
        ),
        spec("list_presets", "fallback, day-cycle, gi-1bounce, low, medium, and high, each with the settings text that preset writes."),
        spec(
            "apply_preset",
            "Replace the scene lighting with preset name (fallback, day-cycle, gi-1bounce, low, medium, high) and clear a renderer override.",
        ),
        spec(
            "get_debug_settings",
            "The debug output directory in force (text form) whether captures keep the UI, and light_gizmos (wire circles at the lights). --out wins over GENOS_UNFILLED_DIR, which wins over the scene value. The default directory is genos-debug/unfilled under the working directory. ui defaults to false: a capture leaves out the debug menu, the menu tab, the frame-rate plate, and tool overlays.",
        ),
        spec(
            "set_debug_settings",
            "Partial debug-output update. Key out is the unfilled directory. Key ui is on or off (default off) and is the capture default. Key light_gizmos is on or off (default off): a wire circle at every light, in its colour, and a line the way a sun's rays travel; the debug menu's FPS row has the same switch (Lights). A capture command's ui argument overrides it for that shot. A text field overlays key=value lines. Writes the scene. --out and GENOS_UNFILLED_DIR still overlay the directory used for the next save. --ui forces ui on.",
        ),
        spec(
            "get_fps_counter",
            "The frame-rate overlay settings in force (text form): enabled and rate_hz. Off by default, 4 Hz. --fps-counter and --fps-hz win over GENOS_FPS_COUNTER and GENOS_FPS_HZ, which win over the scene value.",
        ),
        spec(
            "set_fps_counter",
            "Partial frame-rate overlay update. Keys are enabled (on/off) and rate_hz (0.25 to 30). A text field overlays key=value lines. Writes the scene. --fps-counter, --fps-hz, and the GENOS_FPS_* mirrors still overlay the value the readout uses.",
        ),
        spec(
            "get_event_loop",
            "The event-loop stall mark in force (text form): longest_stall_ms, the longest gap between window pumps since the last clear. The frame writes it. The budget is 100 ms.",
        ),
        spec(
            "set_event_loop",
            "Partial event-loop update. Key longest_stall_ms (alias stall_ms) is zero or more. Writing 0 clears the high-water mark. A text field overlays key=value lines. Writes the scene. The next frame adopts a lower value.",
        ),
    ]
    .into_iter()
    .chain(gizmo_specs())
    .chain(cone_specs())
    .chain(under_trusted_specs())
    .chain(reflection_specs())
    .chain(hdr_specs())
    .chain(fog_specs())
    .chain(particle_specs())
    .chain(animation_specs())
    .chain(host_specs())
    .chain(material_specs())
    .collect()
}

/// The cone-traced cascades' probes (`debug-standard.md`, "Cone-traced cascades probes").
fn gizmo_specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "editor_gizmo_list",
            "The gizmos on the current selection: mode, hover, each subject's handles and constraint kind, and the undo stack. A picture field replaces the camera picture for this command.",
        ),
        spec(
            "editor_gizmo_select",
            "Replace the selection. subjects is a list of {index, generation, translation, yaw_deg or rotation, scale, components, scalars}. picture is optional and wins over the live camera.",
        ),
        spec(
            "editor_gizmo_mode",
            "Set mode to translate, rotate, scale, or cycle. Cycle is the default. No key is bound to a mode.",
        ),
        spec(
            "editor_gizmo_drive",
            "Drag one handle. index, handle, from [x, y], to [x, y], picture pixels, origin top left. The reply is the pose and the scalar the drag wrote. One drag is one undo step.",
        ),
        spec(
            "editor_viewer",
            "The person's mesh viewer in genos-editor. With do, run one viewer action first: open_viewer (doc, wait), close_viewer, viewer_view (fit, wire, bones, weights, seams, solid, channel (lit, albedo, normal, ao, roughness), names, checks, drawer, hide_slots, show_slots, wear, clip, time, play, checkpoint), open_browser, open_file (path), viewer_step (back). Passing channel directly switches the inspection channel. Replies with what the viewer shows: the document, its revision, channel, maps, overlays, slots, clip and time, and the drawer rows.",
        ),
        spec(
            "editor_gizmo_undo",
            "Undo the last gizmo drag. A stale generation is refused and counted.",
        ),
        spec(
            "editor_gizmo_redo",
            "Redo the last undone gizmo drag.",
        ),
        spec(
            "editor_gizmo_settings",
            "Read or write the gizmo settings: handle_px, pick_px, snap_translation, snap_rotation_deg, snap_scale, snap_scalar, xray. A text field overlays key=value lines.",
        ),
    ]
}

fn cone_specs() -> Vec<CommandSpec> {
    vec![
        spec("cone_stats", "The cone-traced cascades' counts from the last frame, one entry per cascade: probes the hash held, cap (the probe table size), dropped_compact (probes past the cap, never traced), dropped_insert (pixels whose probe found no hash slot), cones_traced, cones_closed, seat_fallbacks (probes whose voxel the field had no surface for, seated at the cell centre); lamp_dropped, the lamp points the per-frame lamp hash had no slot for; specular_pixels, the pixels with metal that were marched a specular cone (cone_cascades.specular; 0 when it is off); and field, the resident voxel field (points, voxels, bricks, MiB, build seconds; its fine levels are clip volumes about the eye, built again when it moves 2 m). Empty when cone mode has not run. Waits for that frame."),
        spec("cone_pick", "What the pixel at x, y read in the cone shade: lo and hi (its probe levels), hi_weight, position, normal, face (the axis way it faces), field_sun (the sun share of the voxels about it), irradiance, and for each level the eight probes about it: in_hash, seated (on its face's surface, not the cell centre), own (the pixel's own cell), surface (the field has a surface that way there), weight (trilinear), passed (the share that passes from the pixel to the seat; -1 when not tested), dark_dirs and lit_dirs (its directions without and with light), mean_luma, outward_luma (the mean luma of the directions that leave its surface), mean_open (the mean share its own cones passed on to the next cascade; 0 when every cone met a surface inside cascade 0's reach), seat. kept is the probes the pixel read. The first call for a pixel replies pending: true; call again after a frame. Reply only; writes no file. The views cone_cascades.view=coverage and =dark show the same over the whole picture."),
        spec("cone_probes", "One cascade's probes from the last frame (cascade, default 0): key, lod, cell, pixels, seat. around [x,y,z] and radius (default 2 m) keep the probes whose seat is that near. Waits for that frame. Reply only; writes no file."),
    ]
}

fn under_trusted_specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "lighting_under_trusted",
            "Displaying picture pixels whose fine world-cache read was under a full set count (gstats.diag[57], LIGHTING_DIAG_UNDER_TRUSTED). A full count of a real zero is dark and is not included. One frame behind the draw.",
        ),
        spec(
            "lighting_cascade_gaps",
            "Visible surfaces last frame whose published bounce sample was empty (gstats.diag[11], LIGHTING_DIAG_CASCADE_GAP). A real zero has weight and is not counted. One frame behind the draw.",
        ),
        spec(
            "lighting_fill_compact_work",
            "Fill scheduler work from the last frame: serial is gstats.pad2 (the one-thread plan's iteration count) and hist_groups is gstats.pad3 (the histogram dispatch's group count). A slot-table scan is hundreds of thousands of serial iterations. One frame behind the draw.",
        ),
    ]
}

fn reflection_specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "get_reflection_settings",
            "The reflection settings in force (text form): enabled, rough_cutoff, mirror_cutoff, mirror_views, rays, shore_cap, caustics, tracer, and water. --reflections, --reflection-rays, --mirror-views, --water, --caustics, and --reflection-tracer win over GENOS_REFLECTIONS, GENOS_REFLECTION_RAYS, GENOS_MIRROR_VIEWS, GENOS_WATER, GENOS_CAUSTICS, and GENOS_REFLECTION_TRACER, which win over the scene value.",
        ),
        spec(
            "set_reflection_settings",
            "Partial reflection update. Keys are enabled, rough_cutoff, mirror_cutoff, mirror_views, rays, shore_cap, caustics (off, image, cache), tracer (off, software, ray_query), and water. A text field overlays key=value lines. Writes the scene. The command-line arguments and GENOS_REFLECTION_* mirrors still overlay the value the picture uses.",
        ),
        spec(
            "get_reflection_stats",
            "The last reflection pass: ran, rays, views, gpu_ns, and vram_bytes. gpu_ns is the timestamp query around that pass. vram_bytes is the reflection images and grade buffers. ms_frac and vram_frac stay NOT-IMPLEMENTED: lavapipe time is not the 4070 or 1060 cap. Settings stay on get_reflection_settings.",
        ),
    ]
}

fn hdr_specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "get_hdr_settings",
            "The HDR settings in force (text form). --exposure-mode, --ev100, --compensation, --iso, --aperture, --shutter, --adapt-down, --adapt-up, --adapt-strength, --highlight-percentile, --highlight-stops, --hdr-display, --bloom, --bloom-intensity, --bloom-levels, --output, and --hdr-transition win over GENOS_HDR_*. --out wins over GENOS_HDR_OUT. A GENOS_HDR_* mirror applies only when that argument was omitted. --display selects the transform only when its value is agx, aces, or legacy; otherwise it is the Wayland display name.",
        ),
        spec(
            "set_hdr_settings",
            "Partial HDR update. Keys match the settings text (exposure_mode, ev100, compensation, iso, aperture, shutter, adapt_down, adapt_up, adapt_strength, adapt_anchor_seconds, adapt_knee_stops, adapt_neutral_ev100, adapt_dark_stops, adapt_bright_stops, highlight_percentile, highlight_stops, histogram_bins, display, bloom, bloom_intensity, bloom_levels, output, transition, legacy_bytes). transition is the seconds a change of ev100, compensation, or the bloom intensity takes to reach the picture; 0 applies it on the next frame. A text field overlays key=value lines. Writes the scene. The arguments and GENOS_HDR_* mirrors still overlay the value the next draw uses.",
        ),
        spec(
            "save_hdr_to_scene",
            "Write the scene's HDR look into the scene file the loaded scene was read from, so the next start of that scene opens with it. Takes no fields. The file's hdr lines are replaced by one `hdr KEY VALUE` line for each of exposure_mode, ev100, compensation, iso, aperture, shutter, adapt_down, adapt_up, display, bloom, bloom_intensity, bloom_levels, and transition. output, histogram_bins and legacy_bytes are not written. Every other line of the file is kept. The value written is the scene's (set_hdr_settings or the Output page), without the arguments and the GENOS_HDR_* mirrors. Replies scene, path, and lines (the lines written). A scene with no file is refused.",
        ),
        spec(
            "get_hdr",
            "HDR probe. ev100, exposure, and scales (the last 8 exposure scales). grade is scene. frame_dt is the seconds the last draw stepped auto exposure and the look transition by. still_pop is the share of subsampled scene luma that moved by more than 0.01. histogram is the last bin counts, also written to <out>/hdr-output/histogram.txt. surfaces lists the swapchain (format, color_space) in use. chosen is the output mode. resolved is the mode `resolve_swapchain` picked. pq_white and scrgb_white are `swapchain_nits` of graphics white. hdr_ms and post_ms_device are bloom plus the display pass, one frame behind, zero when the device has no timestamps. hdr_vram_bytes is the post buffers in bytes. post_vram_device is that sum in MiB. The 1.50 ms ceiling is the 4070 budget and the Deck at 800p. The gate applies it on a hardware device. A software rasterizer prints a finite positive timestamp and is not that score. ADR 0027's per-preset ceilings (High 37.50 MiB) are the table in the HDR pipeline record; the gate checks those bytes at 1440p against ceiling × 1024², for SDR, HDR10, and scRGB. There is no 96 MiB ceiling.",
        ),
    ]
}

fn fog_specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "get_fog_settings",
            "The fog settings in force (text form): enabled, density, height, thickness, albedo, phase_g, gi, history, grid_width, grid_height, grid_slices, samples, and volume lines. Zero on a grid axis keeps the preset axis. Zero samples dispatches that grid whole. view is the debug page (extinction, inscatter, transmittance, history, age, budget, volumes) and is not in the text. --fog and the other fog flags win over GENOS_FOG and the other mirrors, which win over the scene value. History is stored and is not blended.",
        ),
        spec(
            "set_fog_settings",
            "Partial fog update. Keys match the settings text, plus view and clear_volumes. A text field overlays key=value lines. Writes the scene. Launch flags and their mirrors overlay the fields they set on the next frame.",
        ),
        spec(
            "get_fog_stats",
            "Fog counters: dispatches, samples_used, samples_capped, grid_width, grid_height, grid_slices, dispatched_width, dispatched_height, dispatched_slices, history_accepts, history_rejects, vram_bytes, pass_ms, and the open view line. samples_used is the samples setting (0 keeps every cell). The dispatched_* fields are the grid the frame runs. Accepts and rejects stay 0 because history is off. pass_ms is the last frame's lavapipe froxel timestamp, or 0 before that frame. It is not graded against an RTX 4070 ceiling.",
        ),
    ]
}

fn particle_specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "get_particle_settings",
            "Stage-1 particle settings in text form: preset, enabled, max_particles, count, sort, lit, depth_collision, freeze, seed, origin, rate, life, rise, spread, size, albedo, soft_band. --fx-max, --fx-count, --fx-freeze, --fx-preset, and --fx-spawn win over GENOS_FX_MAX, GENOS_FX_COUNT, GENOS_FX_FREEZE, and GENOS_FX_PRESET, which win over the scene value. sort and lit are stored. Stage 1 does not sort or light. half_res is a deprecated alias and the draw is full resolution. max_particles is clamped to 4194240.",
        ),
        spec(
            "set_particle_settings",
            "Partial particle update. Keys match the settings text. A text field overlays key=value lines. Writes the scene. Launch flags and their mirrors overlay the fields they set on the next frame.",
        ),
        spec(
            "get_particle_stats",
            "Last particle step: fx.sim_ms, fx.sim_init_ms, fx.sim_death_ms, fx.sim_emit_ms, fx.sim_compact_ms, fx.sort_ms, fx.draw_ms, fx.alive, fx.spawned, fx.overdraw_px, fx.vram_mb, plus max_particles, count, and draw_instances. sim_ms and draw_ms are timestamps, or 0 before a frame. The four sim_* pieces sit inside sim_ms. sort_ms and overdraw_px stay 0. They are not a desktop-GPU score. vram_mb is decimal megabytes of the stage-1 buffers.",
        ),
        spec(
            "fx.stats",
            "Same counters as get_particle_stats. The design's name for the probe.",
        ),
        spec(
            "fx.set",
            "Set one stage-1 key. param is the settings key, value is the text. emitter may be stage1. A .gfx path is not parsed.",
        ),
        spec(
            "fx.list",
            "The one stage-1 emitter, named stage1. Curve files are a later stage.",
        ),
        spec(
            "fx.spawn",
            "Place the stage-1 emitter at x, y, z and turn it on. count is optional. Omitted, a count of 0 becomes 64 so the step dispatches. A file path is accepted and ignored: stage 1 has no .gfx parser.",
        ),
        spec(
            "fx_stats",
            "Same counters as get_particle_stats. Rhai name for fx.stats.",
        ),
        spec(
            "fx_set",
            "Same as fx.set. Rhai name: param is the settings key, value is the text.",
        ),
        spec(
            "fx_list",
            "Same as fx.list. Rhai name for the stage-1 emitter list.",
        ),
        spec(
            "fx_spawn",
            "Same as fx.spawn. Rhai name. Omitted count on a zero emitter becomes 64.",
        ),
    ]
}

fn animation_specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "get_animation_settings",
            "The animation settings text: max_skinned, update_rate_far_hz, far_distance_m, dqs, ik. Low is 32, 15 Hz, 25 m, dqs off, ik off. The value lives on the character component. genos-animation --settings prints the Low row. Clip bytes are anim.clip_mb and are not in the 64 MB skin budget.",
        ),
        spec(
            "anim.pose",
            "CPU pose probe. genos-animation --pose prints joints, rest_identity, half_child_x, half_child_y, rejected_parent_after_child, grew, and palette_bytes. rest_identity is 1 when the rest palette leaves a bind-space point in place. rejected_parent_after_child is 1 when a parent slot is not before its child. grew is 0 when the sample did not allocate. No device and no skin shader.",
        ),
        spec(
            "set_animation_settings",
            "Partial animation update. Keys are max_skinned, update_rate_far_hz, far_distance_m, dqs, and ik, with or without the animation. prefix. genos-animation --set key=value checks one knob and prints the text. The character keeps the value. Locomotion params are local. This command does not send a pose.",
        ),
    ]
}

fn material_specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "get_material_settings",
            "The material settings in force (text form): texture_quality, mip_bias, anisotropy, occlusion, emissive_promote, emissive_promote_flux, headroom_percent, headroom_floor_mb, dwell_frames. texture_quality does not follow VRAM size.",
        ),
        spec(
            "set_material_settings",
            "Partial material update. Keys match the settings text. A text field overlays key=value lines. residency_mb is a deprecated alias: it warns once and does not set a pool. Applies on the next draw.",
        ),
        spec(
            "get_material_stats",
            "Streamer counters for the frame in force: committed, budget, refused, evictions, thrash, holes, rate, stream_ms. budget is the texture target. rate is the bytes the last step admitted. stream_ms is the base frame time that step saw.",
        ),
    ]
}

/// The asset browser's tools.
fn asset_specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "editor_asset_list",
            "The project's assets as one list: path, kind and size. Kinds are model, mesh (a mesh-workbench workspace), source (an agent-editable source asset), texture, material, sound, scene and script. kind and query narrow it; scene (a name, or current) keeps only what that scene uses, found from the paths its file names and the textures and buffers those models name. total counts every match; offset and limit page it; counts gives each kind's size. Read from disk on each call. Works in genos-mesh.",
        ),
        spec(
            "editor_asset_panel",
            "The asset window, a panel opened on demand (Control, Shift and A in the window). Sets what is given and replies with the panel's state: open, kind (all or one kind), search, used_in_scene, chosen. choose selects an asset by path and previews it if it is a png or jpg texture. The window lists the same assets as editor_asset_list.",
        ),
        spec(
            "editor_asset_thumbnail",
            "A small picture of a texture asset: writes a PNG at most edge pixels on its longer side (default 64, at most 256) and replies with its file, width and height. Only png and jpg textures; another asset is refused by name.",
        ),
    ]
}

/// The tools for several named mesh documents at once.
fn mesh_document_specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "mesh_docs",
            "The mesh documents held open, each with its name, revision and kind (a native mesh, or a mesh asset; mesh-workbench workspaces have no kind). A document is a mesh-workbench workspace an agent holds under a name, with its own revision, journal and undo, so several meshes can be edited at once. Works in any scene of genos-mesh; the viewer shows one workspace at a time, and mesh_view workspace chooses it.",
        ),
        spec(
            "mesh_doc_open",
            "Hold a document open as the name and reply with its revision. workspace is a mesh-workbench workspace directory; native opens a mesh edited by the native kernel (an empty one, a primitive, or an import of a project). asset opens a bundled mesh asset ({} is an empty one): parts, levels of detail, material slots, rig, clips and collision shapes in one document. Give one of the three. Refused when the name or the directory is already open. The first mesh_doc_* call starts the set.",
        ),
        spec(
            "mesh_doc_close",
            "Close the document name. Its journal goes with it; the workspace files stay.",
        ),
        spec(
            "mesh_doc_journal",
            "The changes made to the document name since it opened, oldest first: author, command names, and the revision before and after. A command that changed nothing is not listed.",
        ),
        spec(
            "mesh_doc_command",
            "Run command (one mesh-workbench command object, or a list of up to 1024 that stops at the first refusal; a command with quiet true runs as usual and replies {}) on the document name and reply with the new revision and mesh-workbench's reply. For a native document the command is one of describe, check (every mesh check, as genos-meshcheck reports them), read, add_primitive, add_feature (kind eyeball (poles on the view axis, loops ring the cornea), lid_shell (the front half of a larger sphere with an almond opening, loops round the lid margins), nostril or ear (a flattened block with rim loops); name, center, size (its radius), facing in degrees about the vertical (0 looks down +z, 90 down +x): a low-poly starter added as its own part and selected, to block out a feature before sculpting), flip_faces (faces, or the selected faces), subdivide (Catmull-Clark: levels 1 to 4 and creases, a list of [vertex, vertex, sharpness]; a boundary is always sharp; replies with the mesh check of the result), project_uvs, mark_seams (edges, seam true or false), seams, islands (count, and each island's face ids, as ranges past 64; summary true gives each island's face count and first face), unwrap_uvs (flatten each island between the seams; replies with the UV stretch and texel density ratio; by default an island over the limits (stretch p95 2, texel density ratio 3, or within {stretch, density_ratio}) is cut across its longest direction and flattened again, up to four times, and the reply counts the cuts (count and the first 16; seams lists them all) and the islands still over; within false is a plain unwrap with no cuts), pack_uvs (place the islands in the unit square at one scale, with a gap), import_document (path to a saved document, part (default the file name), parent, bone: the source comes in as that part with its own parts nested under it and its colours, rigid on bone or with its weights where this rig has the bones, and selected), add_bone (name, parent, position, optional tail and dqs_blend), set_bone_parent (name, parent or null for a root; refuses a cycle), move_bone (name, position, optional tail: move a bone's rest pivot without rebuilding weights), add_twist_bones (insert clavicle_l/r, upper_arm_twist_l/r and forearm_twist_l/r into a humanoid rig), set_weights (vertices, or the selection), transfer_weights (from, to: each vertex of part to takes the skin of the nearest point on part from), auto_weights (optional vertices, count, method heat (default) or distance), smooth_weights (vertices or selection, steps, strength: diffuse bone weights along mesh edges), lock_part_bone (part, bone, optional descendants default true: 100% rigid weight on one bone), add_corrective_shape (name, bone, axis or axis_index, trigger_deg, optional falloff_deg, deltas), set_clip, remove_clip, clips and sample_clip (a clip is named keyframes of euler degrees on the bones; sample_clip skins at a time, the same way the pose check does, and replies with posed bones and vertices; loop true wraps time), evaluate (optional inner, outer, face, body (bare-body skin part name: checks 1 continuous skin island, zero degenerate faces, zero folds over 100 deg, and sliver share <= 2%), separate (list of intentionally separate child parts under body such as eyeballs or hair)), set_texture (path: a PNG or JPEG decoded now, or null; a placed document draws it through its UVs when every face has UVs; the reply has width, height and unmapped_faces), the part commands (set_part_color: name, color [r, g, b] each 0 to 1 or null; a placed document draws each face in its deepest coloured part's colour, saved with the document), and the selection: select_mode (vertex, edge or face); select (by all, none, ids, part, object, box, sphere (center, radius a number, or [rx, ry, rz] for an ellipsoid: a lip, a wheel arch, a leaf, a cushion), normal, loop, ring (edge: two vertex ids, or center: the edge nearest a point, so a lip line or a panel seam needs no ids; a loop stops at a vertex without four edges unless max_turn, in degrees, lets it go on along the straightest edge), uv_island, bone, mirror, grow, shrink or linked; op set, add, subtract or intersect); selection_inspect (counts, bounds, centroid, normal, components, boundary edges; png writes front, side and top views with the selection highlighted); and ops on the selection: select_move, select_scale (factor, or with axes, one to three directions made orthonormal in order, factor along each: scale in the selection's own frame), select_taper (axis, from, to: scale across the axis, from at the selection's low end to to at its high end), select_mirror (axis x, y or z or normal, point on the plane, copy default true: the mirrored faces still face out), select_rotate (pivot median, bounds or a point; proportional {radius, falloff, connected}: the falloff reaches only vertices joined to the selection by edges unless connected is false, so a separate part nearby (an eyeball under a socket) stays put, and masked vertices are held), select_extrude (distance along the normal or a direction; on an edge loop the direction defaults to the averaged normal, and a zero-length extrude needs none; a tube ring with a real distance whose normals cancel still asks for a direction; the moved faces stay selected; round_outline n first smooths the patch's border as a curve for n steps, so a patch picked from a coarse or mixed triangle and quad grid extrudes with a round edge, not a stepped, spiky wall; segments and taper make a stepped run along direction; individual: true extrudes each face along its own normal by distance), select_inset (thickness, or the older name amount: each face inset on its own; region: true insets the patch as one, and takes round_outline), select_bevel (width, and optionally segments 1 to 64 and profile 0 up to 1: 0.5 round, 0 flat), select_loop_cut (the one selected edge; the new loop is selected; cuts spaces several loops evenly; offset or distance puts a support loop each side), loop_bridge, select_fill (grid: true fills a rectangular hole as a quad grid, with span, offset and smooth), select_delete, symmetrize (axis, keep + or -), select_duplicate, select_separate (name, parent: the faces move to a new part), select_shrink_fatten (distance along vertex normals) and select_subdivide (split the selected faces once, Catmull-Clark topology with the new points on the old faces; neighbours take the edge midpoints so the surface stays closed; the new faces are selected; refused on a sculpt level), select_smooth (fade: a distance along edges in from the selection's edge over which the smoothing fades in, so the patch leaves no seam or sawtooth where it stops; factor, repeat, mode laplacian (default), relax (along the surface only: evens spacing, removes no relief) or taubin (volume-preserving, but per step it keeps any wave longer than about nine edges); or scale instead of factor and repeat (a scale under two edges is clamped to two edges and the reply gives scale_used and a note; select_subdivide first to go finer): the wavelength in world units below which relief goes, with mode laplacian (shrinks broad forms) or taubin (keeps them: 2S − S², bands under the scale cut to about a tenth); reply has the steps), and clothing layers: set_slot (name, order inside to outside, alternatives as part names, active), set_active (slot, part), remove_slot (name; its parts stay), slots, layer_check (poses all, clips or rest picks the poses judged besides rest; summary true lists only the failing pairs, each with its worst_frame; reach above 0: every active inner and outer pair at rest, in sampled mid-animation poses and at every clip key (clip@time); in a pose only inner vertices the outer covers at rest count; penetrating vertex count, max depth, the worst pose and the worst clip frame, and the inner faces the outer covers) and push_inside (inner, outer, reach, gap; refuses an inner that is the outer or nests in it, either way round); cleanup: select_weld (distance, or at: center to merge at the centre), select_dissolve (what: faces or edges, or from the select mode), recalculate_normals (outside; the selection, or all faces), select_triangulate (shortest diagonal), select_tris_to_quads (angle, default 40), and select by non_manifold or by path (from and to vertex ids, or points: [[x,y,z],..] waypoints on the surface, joined by shortest edge paths: a lip line or a panel seam on any topology; outward: true keeps it on vertices facing like the waypoints; corridor: a distance, keeps it within that of the straight line between waypoints, so it cannot detour through the back of a mouth or the far wall of a slot; a leg with no path inside it widens the corridor, doubling up to sixteen times, and a refusal names the widest tried; snap: the direction toward the viewer, e.g. [0, 0, 1] from the front, moves each waypoint to the outermost surface along that line of sight first, so a point guessed inside a lip lands outside); detail: feature_mark (edges: a list of [vertex, vertex], or the selected edges when edges is left out; clear true empties the set first): mark edges as intended feature lines, saved with the document; outline_patch marks its parting line and a knife groove its cut by themselves; replies feature_edges and zone_vertices; outline_trace (region, outline, parting, mirror, png, size: pick an outline on the region's reference image in that image's own pixels [x, y]; they are carried into the region's view the way focus sets the crop beside the render, and replied as [right, up] with the yaw, pitch and center; mirror true takes one half (the outline from the centre line round one side back to it, the parting from one end to the centre line) and mirrors the other; png draws the traced lines in red over the region render and its reference, to check the trace before cutting); outline_patch (outline: a closed list of [right, up] points traced on a reference in the view of yaw, pitch and center, as probe takes them, or with region, pixels on its reference image as outline_trace takes them, and mirror as there; it cuts that shape into the surface, clears the faces inside it within depth (default half the outline width) of the front, and fills the hole with rings that follow the outline: rings (default 4), bulge (a number or [upper, lower], times the outline height, toward the viewer); with parting (an open list of [right, up] points from one side of the outline to the other) the rings close onto that line sunk by parting_depth, so lips, eyelids or a panel split come out as loops round a slot (the bulge fades to nothing at the line's ends, as lip and lid corners tuck in; taper false keeps the sides full to the ends, for a philtrum or a seam groove); with open (0 up to 1) they leave a hole that far in, else they close on a centre; quads with triangles only where the rings meet the line; the new faces are selected; replies added_faces, removed_faces, added_vertices: block out a lip, an eye, a vent or a panel from its outline before sculpting it); layer_along (points, height, width, soft: a clay strip with a flat top along a path, raised by height along the surface normal over width each side and easing out over soft x width; each vertex moves once by its distance, so it never stacks into ridges; vertices facing away, such as inner walls, stay put: a rolled lip border, a brow ridge, a weld bead), select_slide (direction, amount 0 to 0.9: each selected vertex slides along its edge that points most along direction, by that fraction of the edge; an edge loop gives edge slide, single vertices vertex slide; the form keeps its shape: place a crease, lid line or border exactly), select_knife (points: [[x,y,z],..] waypoints on or near the surface; cuts across whatever faces lie under the path, on any topology, and selects the cut edges: a lip line, lid line, panel seam or hatch outline; depth presses a groove in along the cut, easing to nothing at width from it: a closed mouth's parting line or a panel line; nothing outside about a face of the path is touched), select_bisect (point, normal; the cut edges are selected); deform and sculpt: select_shrinkwrap (target part, offset, direction [x, y, z]: move each vertex along that line, either way, to where it meets the target instead of to the nearest point, so a move made before the wrap is kept (one whose line misses stays); falloff: a radius over which the vertices around the selection follow its move, smoothly fading, so the snap leaves no step), region_set (name, center, radius, yaw, pitch, reference image path, crop [left, top, right, bottom] fractions, details: names to add as todo; saved with the document, kept across checkpoint reverts), region_tick (name, detail, status todo|wrong|reads, note), region_list (name: its checklist; none: all regions), focus (region, or center and radius; yaw, pitch, size, isolate default true: only faces near the region are drawn, so nothing in front hides it; reference and crop override the region's; png: one image, the render left and the reference crop right; reply has the checklist, the region's vertex count and mean_edge: the smallest detail it can hold is about two edges, so subdivide first when a detail is smaller), select_outline_loop (point: of the selected faces' outline, select as edges the one loop nearest point, walking straight on where loops touch: a nostril or window opening inside a patch; then select_loop_profile shapes just that rim), select_loop_profile (shape a rim by a profile that varies around it: an ear helix, a wheel arch lip, a leaf edge. The rim is the selected edge chain, or the outline of the selected faces (of several loops, the one nearest start); t runs 0 to 1 by arc length from the rim vertex nearest start, heading toward the point toward if given (so mirrored rims run mirrored; reverse flips the way round). height [[t, value], ...] moves each rim vertex along the surface normal, width [[t, value], ...] outward from the rim centre in its plane; keys ease smoothly and wrap on a closed rim. falloff: a distance along edges over which the surface follows, fading; relative: true makes height, width and falloff fractions of the rim's span (its mean diameter), so 0.1 is a tenth of the feature at any size; reply has moved and span), select (by: boundary: the open-border edges, a hole's rim), select_smooth_curve (factor default 0.5, repeat default 10: smooths the selected edge chains as curves (a hole's rim, a crease, a panel line); ends and branches stay, open borders are not pinned, and a closed loop keeps its size), checkpoint (name, note: what was tried, score: what it measured; a snapshot to come back to, grown from the current checkpoint; replies with that checkpoint and the count), checkpoint_revert (name: go back; the next checkpoint branches from it), checkpoint_list (each checkpoint's parent, note, score and delta from its parent: try an edit, score it, keep it or revert, and the list is the log of choices against score changes; save writes the checkpoints, snapshots and log with the document, and load brings them back; snapshots leave out the reference images, which stay with the document), checkpoint_prune (keep, default 5: drop the snapshots of all but the newest keep checkpoints, the current one and its ancestors, keeping every log entry; a pruned checkpoint can't be reverted to), select_outline (the border loop of the selected faces, as vertices and edges in vertex mode: round an inset or extruded opening with select_smooth_curve), selection_save (name) and selection_load (name, op: a saved selection back, less anything since deleted), select_cast (shape sphere, factor; or shape cylinder, factor, axis default [0, 1, 0], radius (default the mean distance; give it to pull a flared ring in to a neck): a sphere is centred on the selection; a cylinder rounds a boxy tube such as a neck or limb about the line through its centre; a cap's middle stays), render_view frame feature (center, radius: a close-up of everything within radius of center, for eye, mouth, nose and ear critiques), select_shear (factor, axis, along), select_randomize (amount, seed), select_array (count, offset); reference images: reference_set (name, view front or side, path to a PNG or JPEG, crop [x, y, w, h], tolerance, open, mirror, source, licence) records where it came from and cuts the figure out against the background colour, and reference_score (name, part, window [u0, v0, u1, v1] in figure heights for a zoomed region, rows, bands, png) aligns the mesh by figure height and returns IoU plus per-band missing (grow) and excess (shrink) pixels, with a green and red overlap PNG; render_view (clip and time in seconds draw that clip's frame without editing the document; part (part name or list) and hide_slots (list of slot names) isolate the bare body or a layer without mutating the mesh; yaw and pitch in degrees, 0 is the front; frame all or selection, or center and extent (half the image height) to zoom on a region; size 64 to 2048, default 768; png; normals true writes world normals as colour): an orthographic grey-clay render with smooth normals and a key and fill light, for critique; reference_detail (name, part, window, rows, bands, png): inside both silhouettes, the mesh under a headlight against the reference's brightness: luma_ncc, gradient_ncc (are the creases and edges in the same places) and detail_ratio (below 1 the mesh is smoother), per band, with a three-panel PNG; in a front view it also lists landmarks: the eyes, nose base, mouth and chin heights (v) in the reference and the mesh, with delta (mesh minus reference: above 0 the mesh's feature is too high), delta_world to move it by, and the strength each was found with; render_view light studio or headlight; multires: multires_add (levels 1 to 4: keep this mesh as the low level and sculpt a Catmull-Clark level above it; on a mesh that has one, from the high level, raise it by that many levels, keeping the low mesh and the detail, up to 4 in all), multires_level (low or high: edit the low mesh for proportions and rig, and the sculpted offsets follow it back up; after a topology edit on the low level (a new part, an extrude) the sculpt level is rebuilt and the detail reprojected: every vertex of an unchanged region keeps its sculpt exactly, new faces start unsculpted), multires_info (counts and the largest and mean sculpted offset), multires_apply (keep the high level), and brush_stroke (kind, path of [x, y, z] points (a single point is one dab at that centre; on_surface default true snaps to the nearest surface, so set on_surface false to dab at the given point), radius, strength or [start, end] (per dab: overlapping dabs stack, so at spacing 0.25 a smooth tip raises the centre line about 3.5 × strength), or height or [start, end] instead (draw and inflate only: the world distance the centre line rises, the same at any spacing), spacing as a fraction of the radius (default 0.25; parallel strokes more than about 0.7 × radius apart leave bands between them), jitter, seed, on_surface (default true: each dab snaps to the nearest surface point), delta shared over the dabs for grab, mirror x, y or z to repeat each dab across that axis through the origin, project {yaw, pitch} to land each dab on the first surface seen from that view instead of the nearest one, and falloff, curve and feather for every dab (falloff smooth (default), sphere, sharp, linear, constant or custom with curve, and feather, the faded share of the radius); lock, a list of parts to leave alone, and only, the one part to touch; kind mask also takes value, 0 to 1, the target mask); project_all (re-project the mesh or part onto target_doc, target_path or target_part using a triangle BVH while preserving topology, UVs, seam rings, parts and skin weights; options max_distance, pin_boundary, keep_rings, relax_steps, relax_strength; replies projected, skipped_masked, skipped_pinned, mean_distance, p95_distance, max_distance, before/after distances, folds, boundary_loops); polish_features (feature-aware bilateral Taubin polish over whole mesh, part or selection, keeping dihedral creases above crease_angle_deg (default 28), part borders (keep_part_borders) and seams (keep_seams) crisp while locking boundaries; options steps, strength; replies moved, feature_edges, feature_vertices, before_roughness_p95, after_roughness_p95); the paint mask, 0 (free) to 1 (protected) per vertex, which scales every brush dab and select_smooth step by 1 − mask, kept per multires level and saved: a mask stroke (brush_stroke kind mask, path, radius, value 0 to 1, strength default 1, falloff, curve, feather; value is the target, so 0.7 stays 0.7), mask_selection (value: the selected vertices), mask_invert, mask_blur (repeat), mask_clear and mask_info, each replying with touched, masked and mean; surface_quality, an opt-in evaluator (never part of evaluate; scope it with part, selection: true and/or ball: {center, radius}, so a gate after a local pass sees local regressions): relief per vertex against a copy low-passed at scale (default 4% of the mesh size; filter taubin, or laplacian for slow ripples), as a slope in degrees, with runs of rough vertices sorted into ridges, crescents and bumps, judged by profile organic, stylised or hard_surface (creases and panel lines allowed) or explicit rough_degrees, p95_degrees, max_ridges, max_crescents, max_bumps and lines_allowed; a band check at a larger scale (band_scale, default from the mesh size) finds stroke-row banding: three or more alternating proud and sunk stripes (or rings round a limb or head) side by side, over band_p95_degrees, counted against max_bands and skipped where lines_allowed; heat lumps (default) or bands picks the heat map; scoped by part, exclude (parts), skip_masked and exclude_intended (true leaves the feature lines, and the vertices beside them, out: a parting line or groove laid on purpose is detail, not roughness); png writes a heat map (yaw, pitch, center, extent, size); it replies pass, the readings and up to 12 faults (kind, at, part, vertices, length, peak, severity); save (path: write the whole document, with parts, rig, references and the multires levels, to a file) and load (path: replace the document with a saved one; undo takes it back; the journal isn't saved); probe (at [right, up] in world units from center, yaw, pitch as render_view): the first surface the line of sight meets, with point, normal, face, part, distance and front; reference_check compares figure heights in pixels for views cut from one sheet and the neck landmark across views, and lists disagreements; the selection is journaled and undone with the mesh; a list is one edit that a refusal undoes whole. For a mesh asset the command is one of describe, read, check (with an optional known, or \"open\" (the open native documents as the meshes) or \"project\" (those plus the project's mesh workspaces, materials and textures by path): the lists of meshes, materials, textures and clips that exist, so unknown references are named; what is not listed is reported as not checked), set_part, remove_part, set_lod, remove_lod, set_slot, remove_slot, set_rig, clear_rig, set_clip, remove_clip, set_shape and remove_shape; a set adds the named thing or replaces it, and the checks (not the commands) say whether the references between them hold. It never reaches another document. author names the change in the journal. expect_revision runs it only if the document is still at that revision, so an edit based on a stale read is refused with the current revision.",
||||||| 9cb547bb
            "Run command (one mesh-workbench command object, or a list of up to 1024 that stops at the first refusal; a command with quiet true runs as usual and replies {}) on the document name and reply with the new revision and mesh-workbench's reply. For a native document the command is one of describe, check (every mesh check, as genos-meshcheck reports them), read, add_primitive, add_feature (kind eyeball (poles on the view axis, loops ring the cornea), lid_shell (the front half of a larger sphere with an almond opening, loops round the lid margins), nostril or ear (a flattened block with rim loops); name, center, size (its radius), facing in degrees about the vertical (0 looks down +z, 90 down +x): a low-poly starter added as its own part and selected, to block out a feature before sculpting), flip_faces (faces, or the selected faces), subdivide (Catmull-Clark: levels 1 to 4 and creases, a list of [vertex, vertex, sharpness]; a boundary is always sharp; replies with the mesh check of the result), project_uvs, mark_seams (edges, seam true or false), seams, islands (count, and each island's face ids, as ranges past 64; summary true gives each island's face count and first face), unwrap_uvs (flatten each island between the seams; replies with the UV stretch and texel density ratio; by default an island over the limits (stretch p95 2, texel density ratio 3, or within {stretch, density_ratio}) is cut across its longest direction and flattened again, up to four times, and the reply counts the cuts (count and the first 16; seams lists them all) and the islands still over; within false is a plain unwrap with no cuts), pack_uvs (place the islands in the unit square at one scale, with a gap), import_document (path to a saved document, part (default the file name), parent, bone: the source comes in as that part with its own parts nested under it and its colours, rigid on bone or with its weights where this rig has the bones, and selected), add_bone, set_bone_parent (name, parent or null for a root; refuses a cycle), move_bone (name, position, optional tail: move a bone's rest pivot without rebuilding weights), set_weights (vertices, or the selection), transfer_weights (from, to: each vertex of part to takes the skin of the nearest point on part from) and auto_weights (ids are vertex and face ids; read lists them), set_clip, remove_clip, clips and sample_clip (a clip is named keyframes of euler degrees on the bones; sample_clip skins at a time, the same way the pose check does, and replies with posed bones and vertices; loop true wraps time), evaluate (optional inner, outer, face, body (bare-body skin part name: checks 1 continuous skin island, zero degenerate faces, zero folds over 100 deg, and sliver share <= 2%), separate (list of intentionally separate child parts under body such as eyeballs or hair)), set_texture (path: a PNG or JPEG decoded now, or null; a placed document draws it through its UVs when every face has UVs; the reply has width, height and unmapped_faces), the part commands (set_part_color: name, color [r, g, b] each 0 to 1 or null; a placed document draws each face in its deepest coloured part's colour, saved with the document), and the selection: select_mode (vertex, edge or face); select (by all, none, ids, part, object, box, sphere (center, radius a number, or [rx, ry, rz] for an ellipsoid: a lip, a wheel arch, a leaf, a cushion), normal, loop, ring (edge: two vertex ids, or center: the edge nearest a point, so a lip line or a panel seam needs no ids; a loop stops at a vertex without four edges unless max_turn, in degrees, lets it go on along the straightest edge), uv_island, bone, mirror, grow, shrink or linked; op set, add, subtract or intersect); selection_inspect (counts, bounds, centroid, normal, components, boundary edges; png writes front, side and top views with the selection highlighted); and ops on the selection: select_move, select_scale (factor, or with axes, one to three directions made orthonormal in order, factor along each: scale in the selection's own frame), select_taper (axis, from, to: scale across the axis, from at the selection's low end to to at its high end), select_mirror (axis x, y or z or normal, point on the plane, copy default true: the mirrored faces still face out), select_rotate (pivot median, bounds or a point; proportional {radius, falloff, connected}: the falloff reaches only vertices joined to the selection by edges unless connected is false, so a separate part nearby (an eyeball under a socket) stays put, and masked vertices are held), select_extrude (distance along the normal or a direction; on an edge loop the direction defaults to the averaged normal, and a zero-length extrude needs none; a tube ring with a real distance whose normals cancel still asks for a direction; the moved faces stay selected; round_outline n first smooths the patch's border as a curve for n steps, so a patch picked from a coarse or mixed triangle and quad grid extrudes with a round edge, not a stepped, spiky wall; segments and taper make a stepped run along direction; individual: true extrudes each face along its own normal by distance), select_inset (thickness, or the older name amount: each face inset on its own; region: true insets the patch as one, and takes round_outline), select_bevel (width, and optionally segments 1 to 64 and profile 0 up to 1: 0.5 round, 0 flat), select_loop_cut (the one selected edge; the new loop is selected; cuts spaces several loops evenly; offset or distance puts a support loop each side), loop_bridge, select_fill (grid: true fills a rectangular hole as a quad grid, with span, offset and smooth), select_delete, symmetrize (axis, keep + or -), select_duplicate, select_separate (name, parent: the faces move to a new part), select_shrink_fatten (distance along vertex normals) and select_subdivide (split the selected faces once, Catmull-Clark topology with the new points on the old faces; neighbours take the edge midpoints so the surface stays closed; the new faces are selected; refused on a sculpt level), select_smooth (fade: a distance along edges in from the selection's edge over which the smoothing fades in, so the patch leaves no seam or sawtooth where it stops; factor, repeat, mode laplacian (default), relax (along the surface only: evens spacing, removes no relief) or taubin (volume-preserving, but per step it keeps any wave longer than about nine edges); or scale instead of factor and repeat (a scale under two edges is clamped to two edges and the reply gives scale_used and a note; select_subdivide first to go finer): the wavelength in world units below which relief goes, with mode laplacian (shrinks broad forms) or taubin (keeps them: 2S − S², bands under the scale cut to about a tenth); reply has the steps), and clothing layers: set_slot (name, order inside to outside, alternatives as part names, active), set_active (slot, part), remove_slot (name; its parts stay), slots, layer_check (poses all, clips or rest picks the poses judged besides rest; summary true lists only the failing pairs, each with its worst_frame; reach above 0: every active inner and outer pair at rest, in sampled mid-animation poses and at every clip key (clip@time); in a pose only inner vertices the outer covers at rest count; penetrating vertex count, max depth, the worst pose and the worst clip frame, and the inner faces the outer covers) and push_inside (inner, outer, reach, gap; refuses an inner that is the outer or nests in it, either way round); cleanup: select_weld (distance, or at: center to merge at the centre), select_dissolve (what: faces or edges, or from the select mode), recalculate_normals (outside; the selection, or all faces), select_triangulate (shortest diagonal), select_tris_to_quads (angle, default 40), and select by non_manifold or by path (from and to vertex ids, or points: [[x,y,z],..] waypoints on the surface, joined by shortest edge paths: a lip line or a panel seam on any topology; outward: true keeps it on vertices facing like the waypoints; corridor: a distance, keeps it within that of the straight line between waypoints, so it cannot detour through the back of a mouth or the far wall of a slot; a leg with no path inside it widens the corridor, doubling up to sixteen times, and a refusal names the widest tried; snap: the direction toward the viewer, e.g. [0, 0, 1] from the front, moves each waypoint to the outermost surface along that line of sight first, so a point guessed inside a lip lands outside); detail: feature_mark (edges: a list of [vertex, vertex], or the selected edges when edges is left out; clear true empties the set first): mark edges as intended feature lines, saved with the document; outline_patch marks its parting line and a knife groove its cut by themselves; replies feature_edges and zone_vertices; outline_trace (region, outline, parting, mirror, png, size: pick an outline on the region's reference image in that image's own pixels [x, y]; they are carried into the region's view the way focus sets the crop beside the render, and replied as [right, up] with the yaw, pitch and center; mirror true takes one half (the outline from the centre line round one side back to it, the parting from one end to the centre line) and mirrors the other; png draws the traced lines in red over the region render and its reference, to check the trace before cutting); outline_patch (outline: a closed list of [right, up] points traced on a reference in the view of yaw, pitch and center, as probe takes them, or with region, pixels on its reference image as outline_trace takes them, and mirror as there; it cuts that shape into the surface, clears the faces inside it within depth (default half the outline width) of the front, and fills the hole with rings that follow the outline: rings (default 4), bulge (a number or [upper, lower], times the outline height, toward the viewer); with parting (an open list of [right, up] points from one side of the outline to the other) the rings close onto that line sunk by parting_depth, so lips, eyelids or a panel split come out as loops round a slot (the bulge fades to nothing at the line's ends, as lip and lid corners tuck in; taper false keeps the sides full to the ends, for a philtrum or a seam groove); with open (0 up to 1) they leave a hole that far in, else they close on a centre; quads with triangles only where the rings meet the line; the new faces are selected; replies added_faces, removed_faces, added_vertices: block out a lip, an eye, a vent or a panel from its outline before sculpting it); layer_along (points, height, width, soft: a clay strip with a flat top along a path, raised by height along the surface normal over width each side and easing out over soft x width; each vertex moves once by its distance, so it never stacks into ridges; vertices facing away, such as inner walls, stay put: a rolled lip border, a brow ridge, a weld bead), select_slide (direction, amount 0 to 0.9: each selected vertex slides along its edge that points most along direction, by that fraction of the edge; an edge loop gives edge slide, single vertices vertex slide; the form keeps its shape: place a crease, lid line or border exactly), select_knife (points: [[x,y,z],..] waypoints on or near the surface; cuts across whatever faces lie under the path, on any topology, and selects the cut edges: a lip line, lid line, panel seam or hatch outline; depth presses a groove in along the cut, easing to nothing at width from it: a closed mouth's parting line or a panel line; nothing outside about a face of the path is touched), select_bisect (point, normal; the cut edges are selected); deform and sculpt: select_shrinkwrap (target part, offset, direction [x, y, z]: move each vertex along that line, either way, to where it meets the target instead of to the nearest point, so a move made before the wrap is kept (one whose line misses stays); falloff: a radius over which the vertices around the selection follow its move, smoothly fading, so the snap leaves no step), region_set (name, center, radius, yaw, pitch, reference image path, crop [left, top, right, bottom] fractions, details: names to add as todo; saved with the document, kept across checkpoint reverts), region_tick (name, detail, status todo|wrong|reads, note), region_list (name: its checklist; none: all regions), focus (region, or center and radius; yaw, pitch, size, isolate default true: only faces near the region are drawn, so nothing in front hides it; reference and crop override the region's; png: one image, the render left and the reference crop right; reply has the checklist, the region's vertex count and mean_edge: the smallest detail it can hold is about two edges, so subdivide first when a detail is smaller), select_outline_loop (point: of the selected faces' outline, select as edges the one loop nearest point, walking straight on where loops touch: a nostril or window opening inside a patch; then select_loop_profile shapes just that rim), select_loop_profile (shape a rim by a profile that varies around it: an ear helix, a wheel arch lip, a leaf edge. The rim is the selected edge chain, or the outline of the selected faces (of several loops, the one nearest start); t runs 0 to 1 by arc length from the rim vertex nearest start, heading toward the point toward if given (so mirrored rims run mirrored; reverse flips the way round). height [[t, value], ...] moves each rim vertex along the surface normal, width [[t, value], ...] outward from the rim centre in its plane; keys ease smoothly and wrap on a closed rim. falloff: a distance along edges over which the surface follows, fading; relative: true makes height, width and falloff fractions of the rim's span (its mean diameter), so 0.1 is a tenth of the feature at any size; reply has moved and span), select (by: boundary: the open-border edges, a hole's rim), select_smooth_curve (factor default 0.5, repeat default 10: smooths the selected edge chains as curves (a hole's rim, a crease, a panel line); ends and branches stay, open borders are not pinned, and a closed loop keeps its size), checkpoint (name, note: what was tried, score: what it measured; a snapshot to come back to, grown from the current checkpoint; replies with that checkpoint and the count), checkpoint_revert (name: go back; the next checkpoint branches from it), checkpoint_list (each checkpoint's parent, note, score and delta from its parent: try an edit, score it, keep it or revert, and the list is the log of choices against score changes; save writes the checkpoints, snapshots and log with the document, and load brings them back; snapshots leave out the reference images, which stay with the document), checkpoint_prune (keep, default 5: drop the snapshots of all but the newest keep checkpoints, the current one and its ancestors, keeping every log entry; a pruned checkpoint can't be reverted to), select_outline (the border loop of the selected faces, as vertices and edges in vertex mode: round an inset or extruded opening with select_smooth_curve), selection_save (name) and selection_load (name, op: a saved selection back, less anything since deleted), select_cast (shape sphere, factor; or shape cylinder, factor, axis default [0, 1, 0], radius (default the mean distance; give it to pull a flared ring in to a neck): a sphere is centred on the selection; a cylinder rounds a boxy tube such as a neck or limb about the line through its centre; a cap's middle stays), render_view frame feature (center, radius: a close-up of everything within radius of center, for eye, mouth, nose and ear critiques), select_shear (factor, axis, along), select_randomize (amount, seed), select_array (count, offset); reference images: reference_set (name, view front or side, path to a PNG or JPEG, crop [x, y, w, h], tolerance, open, mirror, source, licence) records where it came from and cuts the figure out against the background colour, and reference_score (name, part, window [u0, v0, u1, v1] in figure heights for a zoomed region, rows, bands, png) aligns the mesh by figure height and returns IoU plus per-band missing (grow) and excess (shrink) pixels, with a green and red overlap PNG; render_view (clip and time in seconds draw that clip's frame without editing the document; part (part name or list) and hide_slots (list of slot names) isolate the bare body or a layer without mutating the mesh; yaw and pitch in degrees, 0 is the front; frame all or selection, or center and extent (half the image height) to zoom on a region; size 64 to 2048, default 768; png; normals true writes world normals as colour): an orthographic grey-clay render with smooth normals and a key and fill light, for critique; reference_detail (name, part, window, rows, bands, png): inside both silhouettes, the mesh under a headlight against the reference's brightness: luma_ncc, gradient_ncc (are the creases and edges in the same places) and detail_ratio (below 1 the mesh is smoother), per band, with a three-panel PNG; in a front view it also lists landmarks: the eyes, nose base, mouth and chin heights (v) in the reference and the mesh, with delta (mesh minus reference: above 0 the mesh's feature is too high), delta_world to move it by, and the strength each was found with; render_view light studio or headlight; multires: multires_add (levels 1 to 4: keep this mesh as the low level and sculpt a Catmull-Clark level above it; on a mesh that has one, from the high level, raise it by that many levels, keeping the low mesh and the detail, up to 4 in all), multires_level (low or high: edit the low mesh for proportions and rig, and the sculpted offsets follow it back up; after a topology edit on the low level (a new part, an extrude) the sculpt level is rebuilt and the detail reprojected: every vertex of an unchanged region keeps its sculpt exactly, new faces start unsculpted), multires_info (counts and the largest and mean sculpted offset), multires_apply (keep the high level), and brush_stroke (kind, path of [x, y, z] points (a single point is one dab at that centre; on_surface default true snaps to the nearest surface, so set on_surface false to dab at the given point), radius, strength or [start, end] (per dab: overlapping dabs stack, so at spacing 0.25 a smooth tip raises the centre line about 3.5 × strength), or height or [start, end] instead (draw and inflate only: the world distance the centre line rises, the same at any spacing), spacing as a fraction of the radius (default 0.25; parallel strokes more than about 0.7 × radius apart leave bands between them), jitter, seed, on_surface (default true: each dab snaps to the nearest surface point), delta shared over the dabs for grab, mirror x, y or z to repeat each dab across that axis through the origin, project {yaw, pitch} to land each dab on the first surface seen from that view instead of the nearest one, and falloff, curve and feather for every dab (falloff smooth (default), sphere, sharp, linear, constant or custom with curve, and feather, the faded share of the radius); lock, a list of parts to leave alone, and only, the one part to touch; kind mask also takes value, 0 to 1, the target mask); the paint mask, 0 (free) to 1 (protected) per vertex, which scales every brush dab and select_smooth step by 1 − mask, kept per multires level and saved: a mask stroke (brush_stroke kind mask, path, radius, value 0 to 1, strength default 1, falloff, curve, feather; value is the target, so 0.7 stays 0.7), mask_selection (value: the selected vertices), mask_invert, mask_blur (repeat), mask_clear and mask_info, each replying with touched, masked and mean; surface_quality, an opt-in evaluator (never part of evaluate; scope it with part, selection: true and/or ball: {center, radius}, so a gate after a local pass sees local regressions): relief per vertex against a copy low-passed at scale (default 4% of the mesh size; filter taubin, or laplacian for slow ripples), as a slope in degrees, with runs of rough vertices sorted into ridges, crescents and bumps, judged by profile organic, stylised or hard_surface (creases and panel lines allowed) or explicit rough_degrees, p95_degrees, max_ridges, max_crescents, max_bumps and lines_allowed; a band check at a larger scale (band_scale, default from the mesh size) finds stroke-row banding: three or more alternating proud and sunk stripes (or rings round a limb or head) side by side, over band_p95_degrees, counted against max_bands and skipped where lines_allowed; heat lumps (default) or bands picks the heat map; scoped by part, exclude (parts), skip_masked and exclude_intended (true leaves the feature lines, and the vertices beside them, out: a parting line or groove laid on purpose is detail, not roughness); png writes a heat map (yaw, pitch, center, extent, size); it replies pass, the readings and up to 12 faults (kind, at, part, vertices, length, peak, severity); save (path: write the whole document, with parts, rig, references and the multires levels, to a file) and load (path: replace the document with a saved one; undo takes it back; the journal isn't saved); probe (at [right, up] in world units from center, yaw, pitch as render_view): the first surface the line of sight meets, with point, normal, face, part, distance and front; reference_check compares figure heights in pixels for views cut from one sheet and the neck landmark across views, and lists disagreements; the selection is journaled and undone with the mesh; a list is one edit that a refusal undoes whole. For a mesh asset the command is one of describe, read, check (with an optional known, or \"open\" (the open native documents as the meshes) or \"project\" (those plus the project's mesh workspaces, materials and textures by path): the lists of meshes, materials, textures and clips that exist, so unknown references are named; what is not listed is reported as not checked), set_part, remove_part, set_lod, remove_lod, set_slot, remove_slot, set_rig, clear_rig, set_clip, remove_clip, set_shape and remove_shape; a set adds the named thing or replaces it, and the checks (not the commands) say whether the references between them hold. It never reaches another document. author names the change in the journal. expect_revision runs it only if the document is still at that revision, so an edit based on a stale read is refused with the current revision.",
        ),
        spec(
            "mesh_doc_place",
            "Draw the open native mesh or mesh asset name in the scene at translation, rotation (a quaternion) and scale, and reply with its scene handle, its source (mesh_doc:name, which the inspector's Open mesh button reads the document from), its triangle count and its box. It is drawn through the normal mesh path and drawn again whenever the document's revision moves, so edits show as they land; it can be picked and selected in the editor, and moving it there moves the drawing. An asset's parts are drawn together, each as the native document it names. Placing a document twice draws two copies. The placement is live only: it is not written into the saved scene or a .gsrc source, so a mesh that exists only in the session never lands in a file. Loading a different scene drops it. Rebuilding the same scene's world puts it back while the document stays open. A mesh-workbench workspace cannot be placed.",
        ),
        spec(
            "mesh_doc_undo",
            "Undo the document name's last change, or steps of them; redo: true steps forward again. A cheap session history, separate from named checkpoints. No other document moves.",
        ),
    ]
}

fn host_specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "get_menu_settings",
            "The debug menu in force (text form): visible (shown or hidden), tab (page title), collapsed (folded section keys), wheel, keys, and place. wheel and keys are hover, modal, click, or passive. place is docked or floating: where the editor's top bar opens a category (a drawer on the right edge, or a panel that drags); the tabbed menu does not read it. Shown by default, with hover for the wheel and click for keys. --menu wins over GENOS_MENU, which wins over the scene value. tab, collapsed, wheel, and keys are the stored fields.",
        ),
        spec(
            "set_menu_settings",
            "Partial debug-menu update. Keys are visible (shown or hidden), tab, collapsed (comma-separated section keys), fold (add one key), open (remove one key), wheel and keys (hover, modal, click, or passive), and place (docked or floating). focus_wheel and focus_keys are the same as wheel and keys. A text field overlays key=value lines. Writes the scene. --menu and GENOS_MENU still overlay visible.",
        ),
        spec("quit", "Stop the example with exit code (default 0)."),
        spec(
            "list_scenes",
            "Names of the scenes this binary can load.",
        ),
        spec(
            "load_scene",
            "Load a scene by name. A large scene loads off the frame thread; the reply arrives when it is in place and the window keeps pumping. Drops light and object edits and clears the lighting cache. checkpoint (optional) jumps after the load; otherwise the first checkpoint is used.",
        ),
        spec(
            "list_checkpoints",
            "Checkpoint names for the scene that is loaded.",
        ),
        spec(
            "jump_checkpoint",
            "Move the camera to a checkpoint by name. That pose is the one Home resets to.",
        ),
        spec(
            "mesh_view",
            "The mesh-workbench workspace a mesh scene shows: workspace directory, loaded, revision, vertex and face counts, objects (id, name, origin, triangles, hidden), pick, shade, replay, sessions, editing (a mesh_command has opened the session), and lift (metres the picture raises the mesh so it stands on the ground). pick (face, object, or vertex) sets what a click selects. hide, show and solo take object ids, and show_all: true shows every object; hiding is local to the viewer. shade is shaded, wireframe (topology: the polygon edges, with each visible face's and vertex's ID as a label unless labels: false), tessellation (every triangle edge), object_ids, face_ids, collection_ids (mesh-workbench's ID colours), silhouette, face_orientation (orientation: red seen from behind), textured and uv_checker (a face with no UVs is magenta), vertex_colors, normals (RGB = (N + 1) / 2) and depth (255 nearest, 32 farthest), and the lit forms material (textured) and vertex_color_shaded. The ID shades, silhouette, textured, uv_checker, vertex_colors, normals and depth switch the view to the base colour (unlit), as mesh-workbench draws them. The reply lists collections (id, name, objects); solo_collection and hide_collection take a collection id. event: N returns what command N of the session sent and its reply. look is +x, -x, +y, -y, +z, -z (the side the camera stands on) or frame. replay: {session (an id, default latest), event} shows the recorded state after that command (0 is the session start) replay: \"next\" and \"previous\" step one command, and replay: \"live\" returns to the live mesh; the reply lists sessions with their latest commands. turntable: true turns the camera about the mesh. grid: false hides the ground grid. shadow: false hides the contact shadow, the soft dark patch on the ground under each object. projection is perspective or orthographic (a parallel projection). workspace opens another workspace directory (the reply lists the workspaces found on disk as workspaces). filter is the text that narrows the window's Objects panel (typed there with Shift and T), and command_filter the Replay panel's commands (Control and T). pose: {clip, time} shows the mesh at that time of an animation clip, pose: {clip, play: true} plays it in a loop, pose: \"stop\" holds it and pose: \"rest\" returns to rest; replay: \"play\" steps through the session every 0.7 s to the live mesh and replay: \"stop\" holds it; solo_match and hide_match take text and show only, or hide, the objects whose name contains it; bones: true draws the rig, and surfaces: false hides the mesh surfaces so the bones and the wireframe show; the reply lists clips (name, duration), pose, and rig_bones. Needs a mesh scene.",
        ),
        spec(
            "mesh_selection",
            "What the person selected in the mesh viewer, in mesh-workbench IDs: objects, object_names, faces, vertices, point (last picked surface point, mesh coordinates), note (what they typed), revision, and the camera in mesh coordinates. This is the viewer's selection, not the mesh-workbench vertex selection its move, scale and rotate use. objects, faces and vertices (lists of ids) replace that part; note sets the note; clear: true empties it first. grow: connected adds every face or vertex joined to the selection; grow: loop adds the ring of four-sided faces that runs through two selected neighbouring faces.",
        ),
        spec(
            "mesh_pick",
            "Pick the mesh under screen [x,y] (0..1, origin top left, default the centre). mode is face (default), object, or vertex. select is set (default: replace the selection with the hit), add, or none (report only). Replies hit (object, object_name, face, face_vertices, vertex, point) or null, and the selection. box: [x0,y0,x1,y1] or lasso: [[x,y],...] selects everything inside instead (faces by their centre, vertices, or objects with a face inside), only what the camera sees unless through: true, and replies added. In the window, Control and a left drag draws the box and Alt and a left drag the lasso; Shift adds.",
        ),
        spec(
            "mesh_object",
            "Mesh section. One mesh-workbench command for objects and collections: object_* and collection_* (create, rename, move, rotate, duplicate, instance, join, separate, delete, stage), and cube. The arguments are the command object itself, for example {\"command\": \"...\", ...}; a command of another family is refused and names its tool. mesh_help reads the parameters. Needs a mesh scene; the first call opens the session on the workspace.",
        ),
        spec(
            "mesh_select",
            "Mesh section. One mesh-workbench command for mesh-workbench's own vertex selection, which its move, scale and rotate act on: select and select_*. The person's selection in the viewer is mesh_selection. The arguments are the command object itself, for example {\"command\": \"...\", ...}; a command of another family is refused and names its tool. mesh_help reads the parameters. Needs a mesh scene; the first call opens the session on the workspace.",
        ),
        spec(
            "mesh_material",
            "Mesh section. One mesh-workbench command for UVs, textures and vertex colours (materials): uv_*, texture_* (import, create, assign, layers, masks, bake, maps), vertex_color_*, capture_uv, and their query_ and inspect_ commands. The arguments are the command object itself, for example {\"command\": \"...\", ...}; a command of another family is refused and names its tool. mesh_help reads the parameters. Needs a mesh scene; the first call opens the session on the workspace.",
        ),
        spec(
            "mesh_rig",
            "Mesh section. One mesh-workbench command for bones and skin weights: rig_set, rig_clear, rig_display_tails_set, skin_weights_set, query_rig. The arguments are the command object itself, for example {\"command\": \"...\", ...}; a command of another family is refused and names its tool. mesh_help reads the parameters. Needs a mesh scene; the first call opens the session on the workspace.",
        ),
        spec(
            "mesh_animation",
            "Mesh section. One mesh-workbench command for animation clips, tracks and keys: animation_* (set, update, remove, track_set, track_remove, keys_edit, ik_bake, sample) and query_animation. The arguments are the command object itself, for example {\"command\": \"...\", ...}; a command of another family is refused and names its tool. mesh_help reads the parameters. Needs a mesh scene; the first call opens the session on the workspace.",
        ),
        spec(
            "mesh_query",
            "Mesh section. One mesh-workbench command for reading the mesh without changing it: inspect, inspect_*, query_*, measure_clearance, capture (a rendered PNG), and help. The arguments are the command object itself, for example {\"command\": \"...\", ...}; a command of another family is refused and names its tool. mesh_help reads the parameters. Needs a mesh scene; the first call opens the session on the workspace.",
        ),
        spec(
            "mesh_document",
            "Mesh section. One mesh-workbench command for the document as a whole: undo, redo, transaction, save, load, import_glb, import_fbx, export, and the workflow_*, review_* and reference commands. The arguments are the command object itself, for example {\"command\": \"...\", ...}; a command of another family is refused and names its tool. mesh_help reads the parameters. Needs a mesh scene; the first call opens the session on the workspace.",
        ),
        spec(
            "mesh_edit",
            "Mesh section. One mesh-workbench command for geometry edits and generators: move, scale, rotate, extrude, inset, bevel, bridge, split, weld, dissolve, delete_faces, triangulate, bisect_plane, shade_smooth, sweep, revolve, loft, extrude_polygon, and every other command. The arguments are the command object itself, for example {\"command\": \"...\", ...}; a command of another family is refused and names its tool. mesh_help reads the parameters. Needs a mesh scene; the first call opens the session on the workspace.",
        ),
        spec(
            "mesh_help",
            "Mesh section. mesh-workbench's own help: with no field, the task index; all: true lists every topic; topic reads one (for example rigging-and-animation, uv-editing-and-vertex-painting, command-api); offset and limit page a long topic. Needs a mesh scene.",
        ),
        spec(
            "mesh_context",
            "Everything an agent needs to act on what the person asked for in the mesh viewer, in one reply: units (metres, Y up), intent (the note they typed), selection (objects, faces, vertices, the picked point, the camera in mesh coordinates), selected_faces (each face's object, vertex ids, centre and normal, up to 48), visible_objects (id, name, triangles, bounds), hidden_objects, view (shade, projection, pick, replay, preview), recent_edits (the latest commands that changed the mesh, each with its request, whether it ran, and the note it ran under), and screenshot (the picture as it is now, saved as a file; screenshot: false leaves it out). edits sets how many edits are listed. Needs a mesh scene.",
        ),
        spec(
            "mesh_preview",
            "Show an edit before it is committed. commands (a list of mesh-workbench commands, with optional guards) are prepared by mesh-workbench as one transaction and not committed; the reply is its report (diff, new defects, preview_id) and the picture shows the mesh as it would be. commit: true then commits that transaction as one undo step; discard: true drops it. Any other edit, or a second preview, replaces it. The result shown is made on a copy of the workspace under the output directory. Needs a mesh scene in genos-mesh.",
        ),
        spec(
            "mesh_commands",
            "The mesh-workbench commands as its own help documents them. With no field: each command, the tool it goes to (mesh_object, mesh_edit, ...) and the names of its fields; family lists one tool's commands. command: NAME gives that command's reference text (each field's form and what it does) and a JSON schema that names its fields. Read from mesh-workbench's built-in reference, so it follows the linked version; field types are in the text. Needs a mesh scene in genos-mesh.",
        ),
        spec(
            "mesh_command",
            "Run command (one mesh-workbench command object such as {\"command\":\"inspect\"}, or a list of up to 1024 that stops at the first refusal) on the mesh scene's workspace and return mesh-workbench's reply. The engine links mesh-workbench; the first call opens its session on the workspace, which then holds project.json and the recorded sessions. The picture reloads when the mesh changes.",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::{public_name, section_of, specs, SECTIONS};

    #[test]
    fn the_camera_declares_its_vectors_as_numbers() {
        let camera = specs().into_iter().find(|s| s.name == "camera").map_or(genos_mcp::json::Value::Null, |s| s.schema);
        let kind = |field: &str| camera.get("properties").and_then(|p| p.get(field)).and_then(|f| f.get("type")).and_then(genos_mcp::json::Value::as_str).map(str::to_owned);
        assert_eq!(kind("position").as_deref(), Some("array"));
        assert_eq!(kind("look_at").as_deref(), Some("array"));
        assert_eq!(kind("yaw").as_deref(), Some("number"));
    }

    #[test]
    fn every_command_is_in_one_known_section_and_says_so() {
        let specs = specs();
        for spec in &specs {
            let section = section_of(&spec.name);
            assert!(SECTIONS.contains(&section), "{} has section {section}", spec.name);
            assert!(spec.description.starts_with(&format!("[{section}] ")), "{}", spec.name);
        }
        // Every public name is its section, a dot and a name, and no two agree.
        let names: Vec<String> = specs.iter().map(|spec| public_name(&spec.name)).collect();
        for (at, name) in names.iter().enumerate() {
            assert!(!names[..at].contains(name), "two commands are published as {name}");
            assert!(name.contains('.'), "{name}");
        }
        for (name, public) in [
            ("get_lighting_settings", "lighting.get_settings"),
            ("lighting_cascade_gaps", "lighting.cascade_gaps"),
            ("lights", "lighting.lights"),
            ("mesh_view", "mesh.view"),
            ("set_fog_settings", "render.set_fog_settings"),
            ("save_hdr_to_scene", "render.save_hdr_to_scene"),
            ("fx.spawn", "fx.spawn"),
            ("capture", "capture.capture"),
            ("load_scene", "scene.load"),
            ("list_scenes", "scene.list_scenes"),
            ("editor_gizmo_list", "editor.gizmo_list"),
            ("editor_gizmo_drive", "editor.gizmo_drive"),
        ] {
            assert_eq!(public_name(name), public);
        }
        for (name, section) in [
            ("set_lighting_settings", "lighting"),
            ("lights", "lighting"),
            ("apply_preset", "lighting"),
            ("lighting_cascade_gaps", "lighting"),
            ("set_fog_settings", "render"),
            ("fx.spawn", "render"),
            ("load_scene", "scene"),
            ("camera", "scene"),
            ("capture", "capture"),
            ("flicker", "capture"),
            ("knobs", "editor"),
            ("set_menu_settings", "editor"),
            ("editor_gizmo_list", "editor"),
            ("editor_gizmo_drive", "editor"),
            ("editor_asset_list", "editor"),
            ("mesh_rig", "mesh"),
            ("mesh_selection", "mesh"),
        ] {
            assert_eq!(section_of(name), section, "{name}");
        }
        // No section is empty.
        for section in SECTIONS {
            assert!(specs.iter().any(|spec| section_of(&spec.name) == section), "{section} is empty");
        }
    }
}
