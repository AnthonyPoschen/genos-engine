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
    initialize(params, true, "Read and edit the live scene at genos://scene. A handle stays the same until that object is removed. Before editing meshes, load the agent skills in the genos-engine repository: skills/mesh-editing/SKILL.md first, skills/session-retro/SKILL.md at the end (index: skills/README.md).")
}

/// Capabilities the stdio bridge can advertise before selecting a worktree.
#[must_use]
pub fn project_initialize(params: &Value) -> Value {
    initialize(
        params,
        false,
        "Select a checkout with worktree.select before editing. Check editor.context and read_scene for saved solids. Scripts and assets stay unloaded. Pass the current selection_id to each edit and scene.save.",
    )
}

fn initialize(params: &Value, subscribe: bool, instructions: &str) -> Value {
    json::object([
        ("protocolVersion", json::string(negotiate(params))),
        (
            "capabilities",
            json::object([
                ("tools", json::object([("listChanged", json::bool(false))])),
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
        "tools/call" => call_tool(host, params),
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

fn call_tool(host: &Host, params: &Value) -> Reply {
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
    if let Some(registered) = crate::command::resolve(name) {
        let timeout = command_timeout(arguments);
        return Reply::Result(match crate::command::call_or_job(&registered, arguments.clone(), timeout) {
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
    matches!(name, "read_scene" | "editor.context")
}

/// Only advertise edits that round-trip through a saved solid row.
#[must_use]
pub fn project_tools() -> Vec<Value> {
    vec![
        tool(
            "editor.context",
            "Read the scene name, file, revision and unsaved status.",
            schema(&[], vec![]),
        ),
        tool(
            "read_scene",
            "Read saved solids and the initial camera. The floor is a placeholder.",
            schema(&[], vec![]),
        ),
        tool(
            "set_object",
            "Edit a saved solid by its read_scene handle.",
            solid_schema("handle", string_schema()),
        ),
        tool(
            "spawn_object",
            "Add a solid and return its handle.",
            solid_schema("kind", enum_schema(&["solid"])),
        ),
        tool(
            "scene.save",
            "Save edits to the selected scene file.",
            schema(&["selection_id"], vec![("selection_id", string_schema())]),
        ),
    ]
}

fn solid_schema(key: &str, target: Value) -> Value {
    schema(
        &[key, "selection_id"],
        vec![
            ("selection_id", string_schema()),
            (key, target),
            ("position", vec3_schema()),
            ("size", number_schema()),
            ("height", number_schema()),
        ],
    )
}

pub(crate) fn project_dispatch(
    host: &Host,
    document: &mut crate::project::Document,
    session: &str,
    method: &str,
    params: &Value,
) -> Reply {
    match method {
        "initialize" => Reply::Result(project_initialize(params)),
        "tools/list" => Reply::Result(json::object([("tools", json::array(project_tools()))])),
        "tools/call" => project_call(host, document, params),
        "resources/list" => Reply::Result(json::object([(
            "resources",
            resources("Saved solids and the initial camera. Scripts and assets stay unloaded."),
        )])),
        "ping" | "resources/read" => dispatch(host, session, method, params),
        _ => Reply::Error {
            code: -32601,
            message: format!("unknown method {method}"),
        },
    }
}

fn project_call(host: &Host, document: &mut crate::project::Document, params: &Value) -> Reply {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return Reply::Error {
            code: -32602,
            message: "missing tool name".into(),
        };
    };
    let empty = json::object([]);
    let arguments = params.get("arguments").unwrap_or(&empty);
    let Value::Object(fields) = arguments else {
        return Reply::Result(tool_content("arguments must be an object".into(), true));
    };
    let allowed: &[&str] = match name {
        "editor.context" | "read_scene" | "scene.save" => &[],
        "set_object" => &["handle", "position", "size", "height"],
        "spawn_object" => &["kind", "position", "size", "height"],
        _ => {
            return Reply::Error {
                code: -32602,
                message: format!("unknown tool {name}"),
            }
        }
    };
    if let Some((field, _)) = fields
        .iter()
        .find(|(key, _)| !allowed.contains(&key.as_str()))
    {
        return Reply::Result(tool_content(format!("unknown field {field}"), true));
    }
    match name {
        "editor.context" => Reply::Result(tool_content(document.context(host), false)),
        "scene.save" => Reply::Result(match document.save(host) {
            Ok(text) => tool_content(text, false),
            Err(message) => tool_content(message, true),
        }),
        "set_object"
            if !arguments
                .get("handle")
                .and_then(Value::as_str)
                .is_some_and(|s| s.starts_with("solid:")) =>
        {
            Reply::Result(tool_content(
                "set_object needs a saved solid handle".into(),
                true,
            ))
        }
        "spawn_object" if arguments.get("kind").and_then(Value::as_str) != Some("solid") => {
            Reply::Result(tool_content("spawn_object needs kind solid".into(), true))
        }
        _ => host_tool(host, name, arguments),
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

fn read_resource(host: &Host, params: &Value) -> Reply {
    match params.get("uri").and_then(Value::as_str) {
        Some(SCENE_URI) => Reply::Result(json::object([(
            "contents",
            json::array(vec![json::object([
                ("uri", json::string(SCENE_URI)),
                ("mimeType", json::string("application/json")),
                ("text", json::string(host.scene_text())),
            ])]),
        )])),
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

fn tool_content(text: String, is_error: bool) -> Value {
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

fn tool_image(png: &[u8], text: String) -> Value {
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
            schema(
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
            schema(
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
            schema(&["handle"], vec![("handle", string_schema())]),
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
