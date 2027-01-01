//! MCP methods for the live scene. The socket layer does not edit the scene.

use crate::json::{self, Value};
use crate::live::{Host, ToolResult, SCENE_URI};

const VERSIONS: &[&str] = &["2025-03-26", "2025-06-18"];

pub enum Reply {
    Result(Value),
    Error { code: i64, message: String },
}

pub fn negotiate(params: &Value) -> String {
    let requested = params.get("protocolVersion").and_then(Value::as_str);
    if let Some(version) = requested {
        if VERSIONS.contains(&version) {
            return version.to_string();
        }
    }
    "2025-06-18".to_string()
}

pub fn known_version(version: &str) -> bool {
    VERSIONS.contains(&version)
}

pub fn initialize_result(params: &Value) -> Value {
    initialize(params, true, false, "Read and edit the live scene at genos://scene. A handle stays the same until that object is removed. Before editing meshes, load the agent skills in the genos-engine repository: skills/mesh-editing/SKILL.md first, skills/session-retro/SKILL.md at the end (index: skills/README.md).")
}

/// Capabilities the stdio bridge can advertise before selecting a worktree.
#[must_use]
pub fn project_initialize(params: &Value) -> Value {
    initialize(
        params,
        false,
        true,
        "Select a checkout with worktree.select before editing. Check editor.context and read_scene for saved solids. Pass selection_id on writes. Include expected_revision from read_scene on scene edits, undo and save. Supply scene to address a background document. In the project bridge prefer mesh.doc_open and mesh.doc_command for mesh editing. Pass selection_id on every mesh tool and expect_revision from the mesh. Start with mesh.native_help without a query for the full command index and example batch. Search by task or command name with query.",
    )
}

fn initialize(params: &Value, subscribe: bool, tool_changes: bool, instructions: &str) -> Value {
    json::object([
        ("protocolVersion", json::string(negotiate(params))),
        (
            "capabilities",
            json::object([
                ("tools", json::object([("listChanged", json::bool(tool_changes))])),
                (
                    "resources",
                    json::object([
                        ("subscribe", json::bool(subscribe)),
                        ("listChanged", json::bool(false)),
                    ]),
                ),
            ]),
        ),
        (
            "serverInfo",
            json::object([
                ("name", json::string("genos")),
                ("version", json::string("0.1.0")),
            ]),
        ),
        ("instructions", json::string(instructions)),
    ])
}

pub fn dispatch(host: &Host, session: &str, method: &str, params: &Value) -> Reply {
    match method {
        "ping" => Reply::Result(json::object([])),
        "tools/list" => Reply::Result(json::object([("tools", tools())])),
        "tools/call" => call_tool(host, session, params),
        "resources/list" => Reply::Result(json::object([("resources", resources("Live floor, walls, solids, lights, and camera."))])),
        "resources/read" => read_resource(host, params),
        "resources/subscribe" => subscribe(host, session, params, true),
        "resources/unsubscribe" => subscribe(host, session, params, false),
        _ => Reply::Error {
            code: -32601,
            message: format!("unknown method {method}"),
        },
    }
}

fn call_tool(host: &Host, session: &str, params: &Value) -> Reply {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return Reply::Error {
            code: -32602,
            message: "missing tool name".into(),
        };
    };
    let empty = json::object([]);
    let arguments = params.get("arguments").unwrap_or(&empty);
    if name == "lighting_status" {
        return Reply::Result(tool_content(crate::lighting::current(), false));
    }
    if name == "take_screenshot" {
        return match crate::control::wait_shot(std::time::Duration::from_secs(2)) {
            Ok(path) => Reply::Result(tool_content(path.display().to_string(), false)),
            Err(text) => Reply::Result(tool_content(text, true)),
        };
    }
    if name == "screenshot" {
        return screenshot(arguments);
    }
    if name == "set_lighting" {
        return match settings_text(arguments) {
            Ok(text) => match crate::control::post_settings(&text) {
                Ok(body) => Reply::Result(tool_content(body, false)),
                Err(body) => Reply::Result(tool_content(body, true)),
            },
            Err(text) => Reply::Result(tool_content(text, true)),
        };
    }
    if name == "job_status" {
        return Reply::Result(job_status(arguments));
    }
    if let Some(registered) = crate::command::resolve(name)
        .or_else(|| crate::command::is_reserved(name).then(|| name.to_owned())) {
        let timeout = command_timeout(arguments);
        return Reply::Result(match crate::command::call_for(Some(session), &registered, arguments.clone(), timeout) {
            crate::command::Outcome::Done(Ok(value)) => tool_content(json::encode(&value), false),
            crate::command::Outcome::Done(Err(text)) => tool_content(text, true),
            crate::command::Outcome::Running(job) => tool_content(json::encode(&running(job, &registered, timeout)), false),
        });
    }
    host_tool(host, name, arguments)
}

fn host_tool(host: &Host, name: &str, arguments: &Value) -> Reply {
    match host.call_tool(name, arguments) {
        ToolResult::Unknown => Reply::Error {
            code: -32602,
            message: format!("unknown tool {name}"),
        },
        ToolResult::Done(Ok(text)) => Reply::Result(tool_content(text, false)),
        ToolResult::Done(Err(text)) => Reply::Result(tool_content(text, true)),
    }
}

#[must_use]
pub fn project_read_only(name: &str) -> bool {
    matches!(
        name,
        "read_scene" | "editor.context" | "scene.request_status" | "screenshot"
    )
}

pub(crate) fn document_write(name: &str) -> bool {
    matches!(
        name,
        "set_object" | "spawn_object" | "scene.save" | "scene.undo"
    )
}

fn revision_schema() -> Value {
    json::object([("type", json::string("integer")), ("minimum", json::int(1))])
}

fn project_tool(
    name: &str,
    description: &str,
    mut required: Vec<&'static str>,
    mut fields: Vec<(&'static str, Value)>,
) -> Value {
    if name != "scene.open" {
        fields.push(("scene", string_schema()));
    }
    if !project_read_only(name) {
        fields.push(("selection_id", string_schema()));
        required.push("selection_id");
    }
    if document_write(name) {
        if name != "scene.save" {
            fields.push(("request_id", string_schema()));
        }
        fields.push(("expected_revision", revision_schema()));
        required.push("expected_revision");
    }
    tool(name, description, schema(&required, fields))
}

fn terrain_tool() -> Value {
    let pair = || {
        json::object([
            ("type", json::string("array")),
            ("minItems", json::int(2)),
            ("maxItems", json::int(2)),
            ("items", number_schema()),
        ])
    };
    let points = json::object([
        ("type", json::string("array")),
        ("minItems", json::int(3)),
        ("maxItems", json::int(4096)),
        ("items", pair()),
    ]);
    let color = json::object([
        (
            "type",
            json::array(vec![json::string("array"), json::string("null")]),
        ),
        ("minItems", json::int(3)),
        ("maxItems", json::int(3)),
        ("items", integer_range(0, 255)),
    ]);
    let modifier = schema(
        &["id", "points", "height"],
        vec![
            ("id", string_schema()),
            ("points", points),
            ("height", number_schema()),
            ("slope", pair()),
            ("relative", json::object([("type", json::string("boolean"))])),
            ("spacing", number_schema()),
            ("priority", integer_range(i32::MIN.into(), i32::MAX.into())),
            ("falloff", number_schema()),
            ("color", color),
            ("surface", string_schema()),
            (
                "follow",
                schema(
                    &["source", "anchor"],
                    vec![("source", string_schema()), ("anchor", vec3_schema())],
                ),
            ),
        ],
    );
    project_tool(
        "editor.terrain",
        "Read saved terrain modifiers for a project-relative .scene path, optionally filtered by id. To save, pass the returned revision string as expected_revision and upsert a complete modifier or delete by id. Use map [X,Z] metres, height at first point, slope [dY/dX,dY/dZ], spacing >= 0.078125 m, nonnegative falloff in metres, priority (higher last) and optional RGB bytes. Use Terrain > Refresh terrain after changes.",
        vec!["scene", "action"],
        vec![
            ("action", enum_schema(&["read", "upsert", "delete"])),
            ("modifier", modifier),
            ("id", string_schema()),
            ("expected_revision", string_schema()),
        ],
    )
}

fn cell_plan_tool() -> Value {
    let list = |items| json::object([("type", json::string("array")), ("items", items)]);
    let pair = || {
        json::object([
            ("type", json::string("array")),
            ("items", integer_range(i32::MIN.into(), i32::MAX.into())),
            ("minItems", json::int(2)),
            ("maxItems", json::int(2)),
        ])
    };
    let note = schema(
        &["cell_m", "cell", "text"],
        vec![
            ("cell_m", integer_range(16, 256)),
            ("cell", pair()),
            ("text", string_schema()),
        ],
    );
    let change = schema(
        &["name"],
        vec![
            ("name", string_schema()),
            ("parent", string_schema()),
            ("description", string_schema()),
            ("cell_m", number_schema()),
            ("cells", list(pair())),
            ("elevation_m", pair()),
            ("detail_cells", list(pair())),
            ("notes", list(note)),
        ],
    );
    project_tool("editor.cell_plan",
        "Read saved groups by scene name, or preview then apply an additive batch. New subgroups need name, parent, cell_m and cells (global [x,z] indices). Regional groups can include detail_cells at 256 m outside their full cells. Set optional elevation_m to [low, high] in whole metres on new groups. Put parents first. Existing groups accept only name and new notes. Use the regional width, 256, 128, 64, 32 or 16 m. Notes use 256 m or finer. To apply repeat changes with the preview token. Does not build terrain or change selection.",
        vec!["scene","action"],vec![("action",enum_schema(&["read","preview","apply"])),("changes",list(change)),("preview",string_schema())])
}

fn project_context_tool() -> Value {
    project_tool(
            "editor.context",
            "Read this view, marked_cells and the project's Ask queue. For standalone terrain windows check terrain_view.marked_cells. Read view.in_view, view.overlays and view.center for what is shown, layers for selected cell instructions. Include selection_id to register a listener or change a request. Use the returned agent for claim, release or ack. With selection_id, read a WAV chunk with audio or a walkthrough page with events (request id and optional offset).",
            vec![],
            vec![
                ("selection_id", string_schema()),
                ("register", string_schema()),
                ("agent", string_schema()),
                ("listening", json::object([("type", json::string("boolean"))])),
                ("disconnect", json::object([("type", json::string("boolean"))])),
                ("claim", revision_schema()),
                ("release", revision_schema()),
                ("ack", revision_schema()),
                ("audio", revision_schema()),
                ("events", revision_schema()),
                ("offset", integer_range(0, i64::MAX)),
            ],
        )
}

fn integer_range(minimum: i64, maximum: i64) -> Value {
    json::object([
        ("type", json::string("integer")),
        ("minimum", json::int(minimum)),
        ("maximum", json::int(maximum)),
    ])
}

fn project_history_tool() -> Value {
    let limits =
        crate::project::HISTORY_LIMITS.map(|(key, maximum)| (key, integer_range(1, maximum)));
    let patch = json::object([
        ("type", json::string("object")),
        ("properties", json::object(limits)),
        ("additionalProperties", json::bool(false)),
        ("minProperties", json::int(1)),
    ]);
    let mut input = schema(
        &[],
        vec![
            ("selection_id", string_schema()),
            ("patch", patch),
            ("limit", integer_range(0, 1024)),
            ("offset", integer_range(0, 1024)),
        ],
    );
    if let Value::Object(fields) = &mut input {
        fields.push((
            "dependentRequired".into(),
            json::object([("patch", json::array(vec![json::string("selection_id")]))]),
        ));
    }
    tool(
        "project.history",
        "Read project limits, history usage per open scene and recent activity, newest first. Use offset and limit (default 20, zero for counts only). Pass selection_id and a partial patch to save new limits. Lower limits can discard undo history and request receipts.",
        input,
    )
}

// The bridge adds its own guards to the same native controls the HTTP editor lists.
fn workspace_tool(name: &str, description: &str, native: &str) -> Option<Value> {
    let mut input = json::parse(native).ok()?;
    let Value::Object(fields) = &mut input else {
        return None;
    };
    for (key, value) in fields {
        match (key.as_str(), value) {
            ("properties", Value::Object(inputs)) => {
                inputs.push(("selection_id".into(), string_schema()));
                if name == "editor.ui" {
                    inputs.push(("expected_revision".into(), revision_schema()));
                }
            }
            ("required", Value::Array(required)) => required.push(json::string("selection_id")),
            _ => (),
        }
    }
    Some(tool(name, description, input))
}

fn add_workspace_tools(tools: &mut Vec<Value>) {
    tools.extend(workspace_tool(
        "editor.ui",
        "Inspect native controls and effective.tools. Use patch.tools to toggle presets and patch.objects to label objects. Describe, bindings, read and validate are read-only. Apply, save, reload and write need selection_id. For write also pass expected_revision from read_scene.",
        crate::command::EDITOR_UI_SCHEMA,
    ));
    tools.extend(workspace_tool(
        "editor.tool",
        "Offer 1 to 4 preview sliders. Pass selection_id and either targets or a when selector. Use scene to guard the author's view. Use scope to save a project or system preset.",
        crate::command::EDITOR_TOOL_SCHEMA,
    ));
}

#[must_use]
pub fn project_tools() -> Vec<Value> {
    let pixels = |maximum| integer_range(64, maximum);
    let solid = || {
        vec![
            ("handle", string_schema()),
            ("position", vec3_schema()),
            ("size", number_schema()),
            ("height", number_schema()),
        ]
    };
    let mut tools = vec![
        project_context_tool(),
        cell_plan_tool(),
        terrain_tool(),
        project_history_tool(),
        project_tool(
            "read_scene",
            "Read saved solids and the client camera. Pass scene for a background file.",
            vec![],
            vec![],
        ),
        project_tool(
            "screenshot",
            "Render this client's scene, preview and camera to a private PNG without a window. AA defaults to taa (8x). Temporal modes warm up for 16 frames.",
            vec![],
            vec![
                ("width", pixels(1920)),
                ("height", pixels(1080)),
                ("aa", enum_schema(&["off", "fxaa", "taa", "taa2x", "taa4x", "taa8x", "fsr", "dlaa"])),
            ],
        ),
        project_tool(
            "scene.open",
            "Make a project-relative .scene file active for this connection.",
            vec!["path"],
            vec![("path", string_schema())],
        ),
        project_tool(
            "editor.select",
            "Select a solid for this client. Omit handle to clear.",
            vec![],
            vec![("handle", string_schema())],
        ),
        project_tool(
            "set_camera",
            "Move this client's camera.",
            vec![],
            vec![
                ("position", vec3_schema()),
                ("yaw", number_schema()),
                ("pitch", number_schema()),
                ("look", vec3_schema()),
            ],
        ),
        project_tool(
            "editor.preview",
            "Preview privately until the next revision. Omit the patch to clear.",
            vec![],
            solid(),
        ),
        project_tool(
            "set_object",
            "Edit a saved solid at the revision from read_scene.",
            vec!["handle"],
            solid(),
        ),
        project_tool(
            "spawn_object",
            "Add a solid and return its handle.",
            vec!["kind"],
            vec![
                ("kind", enum_schema(&["solid"])),
                ("position", vec3_schema()),
                ("size", number_schema()),
                ("height", number_schema()),
            ],
        ),
        project_tool(
            "scene.request_status",
            "Check a durable edit ID in this scene before retrying an interrupted request.",
            vec!["request_id"],
            vec![("request_id", string_schema())],
        ),
        project_tool(
            "scene.undo",
            "Undo your latest edit if no later edit depends on it.",
            vec![],
            vec![],
        ),
        project_tool(
            "scene.save",
            "Write this shared revision to the original scene file.",
            vec![],
            vec![],
        ),
    ];
    add_workspace_tools(&mut tools);
    tools
}

pub(crate) fn project_dispatch(
    session: &crate::ProjectSession,
    method: &str,
    params: &Value,
) -> Reply {
    match method {
        "initialize" => Reply::Result(project_initialize(params)),
        "tools/list" => Reply::Result(json::object([("tools", json::array(project_tools()))])),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Reply::Error {
                    code: -32602,
                    message: "missing tool name".into(),
                };
            };
            let empty = json::object([]);
            let args = params.get("arguments").unwrap_or(&empty);
            if !matches!(
                name,
                "scene.open"
                    | "scene.request_status"
                    | "project.history"
                    | "editor.context"
                    | "editor.select"
                    | "editor.preview"
                    | "set_camera"
                    | "read_scene"
            ) && !document_write(name)
            {
                return Reply::Error {
                    code: -32602,
                    message: format!("unknown tool {name}"),
                };
            }
            Reply::Result(match session.execute(name, args) {
                Ok(value) => tool_content(json::encode(&value), false),
                Err(error) => tool_content(error, true),
            })
        }
        "resources/list" => Reply::Result(json::object([(
            "resources",
            resources("Saved solids and the client's camera. Scripts and assets stay unloaded."),
        )])),
        "resources/read" => {
            if params.get("uri").and_then(Value::as_str) != Some(SCENE_URI) {
                return Reply::Error {
                    code: -32602,
                    message: "expected genos://scene".into(),
                };
            }
            match session.execute("read_scene", &json::object([])) {
                Ok(value) => scene_resource(json::encode(&value)),
                Err(message) => Reply::Error {
                    code: -32603,
                    message,
                },
            }
        }
        "ping" => Reply::Result(json::object([])),
        _ => Reply::Error {
            code: -32601,
            message: format!("unknown method {method}"),
        },
    }
}

/// The reply for a command still running past its wait.
fn running(job: u64, name: &str, waited: std::time::Duration) -> Value {
    json::object([
        ("job", json::int(i64::try_from(job).unwrap_or(i64::MAX))),
        ("status", json::string("running")),
        ("command", json::string(name)),
        ("waited_s", json::float(waited.as_secs_f64().round())),
        ("note", json::string("still running; call job_status {job, wait_s} to collect the reply")),
    ])
}

/// `job_status` `{job, wait_s?}`: a long command's reply once it finishes.
fn job_status(arguments: &Value) -> Value {
    let Some(job) = arguments.get("job").and_then(Value::as_f64).filter(|j| *j >= 1.0).and_then(|j| format!("{j:.0}").parse::<u64>().ok()) else {
        return tool_content("job_status needs job: the id a running command returned".to_string(), true);
    };
    let wait = arguments.get("wait_s").and_then(Value::as_f64).unwrap_or(0.0).clamp(0.0, 110.0);
    match crate::command::job_wait(job, std::time::Duration::from_secs_f64(wait)) {
        crate::command::Job::Finished(Ok(value)) => tool_content(json::encode(&value), false),
        crate::command::Job::Finished(Err(text)) => tool_content(text, true),
        crate::command::Job::Running => tool_content(json::encode(&json::object([("job", json::int(i64::try_from(job).unwrap_or(i64::MAX))), ("status", json::string("running"))])), false),
        crate::command::Job::Unknown => tool_content(format!("no job {job}: never started, or its reply was already collected"), true),
    }
}

/// How long a command may take: `timeout_s` in its arguments, else two minutes
/// (a wait for the light to settle on a software GPU takes tens of seconds).
pub fn command_timeout(arguments: &Value) -> std::time::Duration {
    // A command that is given `seconds` of work gets them on top of the default.
    let work = arguments
        .get("seconds")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let seconds = arguments
        .get("timeout_s")
        .and_then(Value::as_f64)
        .unwrap_or(120.0 + work.max(0.0) * 1.5);
    std::time::Duration::from_secs_f64(seconds.clamp(0.1, 3600.0) + 1.0)
}

fn scene_resource(text: String) -> Reply {
    Reply::Result(json::object([(
            "contents",
            json::array(vec![json::object([
                ("uri", json::string(SCENE_URI)),
                ("mimeType", json::string("application/json")),
                ("text", json::string(text)),
            ])]),
        )]))
}

fn read_resource(host: &Host, params: &Value) -> Reply {
    match params.get("uri").and_then(Value::as_str) {
        Some(SCENE_URI) => scene_resource(host.scene_text()),
        Some(uri) => Reply::Error {
            code: -32602,
            message: format!("unknown resource {uri}"),
        },
        None => Reply::Error {
            code: -32602,
            message: "missing uri".into(),
        },
    }
}

fn subscribe(host: &Host, session: &str, params: &Value, on: bool) -> Reply {
    let Some(uri) = params.get("uri").and_then(Value::as_str) else {
        return Reply::Error {
            code: -32602,
            message: "missing uri".into(),
        };
    };
    let result = if on {
        host.subscribe(session, uri)
    } else {
        host.unsubscribe(session, uri)
    };
    match result {
        Ok(()) => Reply::Result(json::object([])),
        Err(message) => Reply::Error {
            code: -32602,
            message,
        },
    }
}

#[must_use]
pub fn tool_content(text: String, is_error: bool) -> Value {
    json::object([
        (
            "content",
            json::array(vec![json::object([
                ("type", json::string("text")),
                ("text", json::string(text)),
            ])]),
        ),
        ("isError", json::bool(is_error)),
    ])
}

fn screenshot(arguments: &Value) -> Reply {
    let (picking, timeout) = match crate::inspect::screenshot_request(arguments) {
        Ok(request) => request,
        Err(text) => return Reply::Result(tool_content(text, true)),
    };
    match crate::control::wait_shot(timeout) {
        Ok(path) => {
            let png = crate::control::shot_bytes();
            Reply::Result(tool_image(&png, crate::inspect::screenshot_text(&png, &path, picking)))
        }
        Err(text) => Reply::Result(tool_content(text, true)),
    }
}

#[must_use]
pub fn tool_image(png: &[u8], text: String) -> Value {
    json::object([
        (
            "content",
            json::array(vec![
                json::object([
                    ("type", json::string("image")),
                    ("data", json::string(crate::inspect::base64(png))),
                    ("mimeType", json::string("image/png")),
                ]),
                json::object([("type", json::string("text")), ("text", json::string(text))]),
            ]),
        ),
        ("isError", json::bool(false)),
    ])
}

fn tools() -> Value {
    let mut list = builtin_tools();
    for spec in crate::command::published() {
        list.push(tool(&spec.name, &spec.description, spec.schema));
    }
    json::array(list)
}

fn screenshot_tool() -> Value {
    tool(
        "screenshot",
        "Return the current frame as a PNG. The light is not settled first. picking asks for an entity-id buffer; the reply names that the readback is colour only.",
        schema(
            &[],
            vec![
                (
                    "picking",
                    json::object([
                        ("type", json::string("boolean")),
                        ("description", json::string("true asks for an entity-id buffer beside the colour.")),
                    ]),
                ),
                (
                    "timeout_s",
                    json::object([
                        ("type", json::string("number")),
                        ("exclusiveMinimum", json::float(0.0)),
                        ("description", json::string("Seconds to wait for the frame. Default 5.")),
                    ]),
                ),
            ],
        ),
    )
}

fn job_status_tool() -> Value {
tool(
            "job_status",
            "Collect the reply of a command that outran its wait (it replied {job, status: running}). wait_s (0 to 110) waits for it to finish first.",
            schema(
                &["job"],
                vec![
                    ("job", json::object([("type", json::string("integer")), ("description", json::string("The job id the running command returned."))])),
                    ("wait_s", json::object([("type", json::string("number")), ("description", json::string("Seconds to wait for it to finish. Default 0."))])),
                ],
            ),
        )
}

fn edit_schema(required: &[&str], mut fields: Vec<(&str, Value)>) -> Value {
    if crate::command::is_reserved("set_object") {
        fields.push(("expected_revision", revision_schema()));
    }
    schema(required, fields)
}

fn builtin_tools() -> Vec<Value> {
    vec![
        job_status_tool(),
        tool(
            "read_scene",
            "Read the live floor, walls, solids, lights, and camera.",
            schema(&[], vec![]),
        ),
        tool(
            "lighting_status",
            "Read the live probe report. stable is true when no brick is still updating.",
            schema(&[], vec![]),
        ),
        tool(
            "take_screenshot",
            "Save the live picture and return its path. The light is not settled first.",
            schema(&[], vec![]),
        ),
        screenshot_tool(),
        tool(
            "set_lighting",
            "Change the sun, the sky, the moving boxes, the moving-lamp share, or the time of day.",
            schema(
                &[],
                vec![
                    ("sun", enum_schema(&["freeze", "run"])),
                    ("sky", enum_schema(&["on", "off"])),
                    ("boxes", enum_schema(&["still", "move"])),
                    ("dynamic", number_schema()),
                    ("day", number_schema()),
                ],
            ),
        ),
        tool(
            "set_object",
            "Change stored fields on the object with this handle. rotation is a quaternion (x, y, z, w). scale is three factors.",
            edit_schema(
                &["handle"],
                vec![
                    ("handle", string_schema()),
                    ("position", vec3_schema()),
                    ("rotation", quat_schema()),
                    ("scale", vec3_schema()),
                    ("half_x", number_schema()),
                    ("half_z", number_schema()),
                    ("height", number_schema()),
                    ("size", number_schema()),
                    ("shape", enum_schema(&["square", "circle"])),
                    ("color", vec3_schema()),
                    ("absorption", number_schema()),
                ],
            ),
        ),
        tool(
            "spawn_object",
            "Add a wall, a solid, or a light. The result names the new handle.",
            edit_schema(
                &["kind"],
                vec![
                    ("kind", enum_schema(&["wall", "solid", "light"])),
                    ("position", vec3_schema()),
                    ("rotation", quat_schema()),
                    ("scale", vec3_schema()),
                    ("half_x", number_schema()),
                    ("half_z", number_schema()),
                    ("height", number_schema()),
                    ("size", number_schema()),
                    ("shape", enum_schema(&["square", "circle"])),
                    ("color", vec3_schema()),
                    ("absorption", number_schema()),
                ],
            ),
        ),
        tool(
            "remove_object",
            "Remove the wall, solid, or light with this handle. The floor stays.",
            edit_schema(&["handle"], vec![("handle", string_schema())]),
        ),
        tool(
            "set_camera",
            "Set the eye position, yaw, pitch, or look direction.",
            schema(
                &[],
                vec![
                    ("position", vec3_schema()),
                    ("yaw", number_schema()),
                    ("pitch", number_schema()),
                    ("look", vec3_schema()),
                ],
            ),
        ),
    ]
}

fn resources(description: &str) -> Value {
    json::array(vec![json::object([
        ("uri", json::string(SCENE_URI)),
        ("name", json::string("scene")),
        (
            "description",
            json::string(description),
        ),
        ("mimeType", json::string("application/json")),
    ])])
}

fn settings_text(arguments: &Value) -> Result<String, String> {
    let mut lines = Vec::new();
    for key in ["sun", "sky", "boxes", "dynamic", "day"] {
        let Some(value) = arguments.get(key) else {
            continue;
        };
        let text = value
            .as_str()
            .map(str::to_string)
            .or_else(|| value.as_f64().map(|n| n.to_string()))
            .ok_or_else(|| format!("{key} is a string or a number"))?;
        lines.push(format!("{key}={text}"));
    }
    Ok(lines.join("\n"))
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json::object([
        ("name", json::string(name)),
        ("description", json::string(description)),
        ("inputSchema", input_schema),
    ])
}

fn schema(required: &[&str], properties: Vec<(&str, Value)>) -> Value {
    json::object([
        ("type", json::string("object")),
        (
            "properties",
            Value::Object(
                properties
                    .into_iter()
                    .map(|(key, value)| (key.to_string(), value))
                    .collect(),
            ),
        ),
        (
            "required",
            json::array(required.iter().copied().map(json::string).collect()),
        ),
        ("additionalProperties", json::bool(false)),
    ])
}

fn string_schema() -> Value {
    json::object([("type", json::string("string"))])
}

fn number_schema() -> Value {
    json::object([("type", json::string("number"))])
}

fn quat_schema() -> Value {
    json::object([
        ("type", json::string("array")),
        ("minItems", json::int(4)),
        ("maxItems", json::int(4)),
        ("items", number_schema()),
    ])
}

fn vec3_schema() -> Value {
    json::object([
        ("type", json::string("array")),
        ("minItems", json::int(3)),
        ("maxItems", json::int(3)),
        ("items", number_schema()),
    ])
}

fn enum_schema(values: &[&str]) -> Value {
    json::object([
        ("type", json::string("string")),
        (
            "enum",
            json::array(values.iter().copied().map(json::string).collect()),
        ),
    ])
}
