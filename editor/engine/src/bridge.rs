mod mesh;
use crate::{
    project::Project,
    server::{self, Connection},
    wire,
};
use genos_mcp::{
    json::{self, array, object, string, Value},
    project_initialize, project_read_only, project_tools,
};
use std::io;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

enum ToolNotifications {
    Disabled,
    Negotiated,
    Ready { announced: String },
}

struct Bridge<'a> {
    meshes: mesh::Sessions,
    runtime: &'a Path,
    identity: String,
    suggested: Project,
    target: Project,
    connection: Result<Connection, String>,
    selection: Option<String>,
    notifications: ToolNotifications,
    listed: Option<String>,
}

impl Bridge<'_> {
    fn digest(&self) -> &str {
        self.connection
            .as_ref()
            .ok()
            .and_then(|c| c.status.get("catalog_digest"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                static FALLBACK: std::sync::OnceLock<String> = std::sync::OnceLock::new();
                FALLBACK.get_or_init(server::catalog_digest)
            })
    }

    fn tool_change(&mut self) -> Option<Value> {
        let ToolNotifications::Ready { announced } = &self.notifications else {
            return None;
        };
        let digest = self.digest();
        if announced == digest {
            return None;
        }
        self.notifications = ToolNotifications::Ready {
            announced: digest.to_owned(),
        };
        Some(object([
            ("jsonrpc", string("2.0")),
            ("method", string("notifications/tools/list_changed")),
        ]))
    }

    fn tools(&mut self, params: Value) -> wire::Rpc {
        let tools = match self.forward("tools/list", params) {
            Ok(result) => result
                .get("tools")
                .and_then(Value::as_array)
                .ok_or_else(|| (-32603, "invalid project tool catalog".into()))?
                .to_vec(),
            Err((-32000, _)) => project_tools(),
            Err(error) => return Err(error),
        };
        self.listed = Some(self.digest().to_owned());
        Ok(catalog(tools))
    }

    fn current(&mut self) -> Result<Value, String> {
        let mut status = match self.target.verify() {
            Ok(project) => project.identity(),
            Err(error) => {
                self.selection = None;
                let mut identity = self.target.identity();
                wire::fields(&mut identity)?.push(("invalid".into(), string(error)));
                identity
            }
        };
        let fields = wire::fields(&mut status)?;
        if let Err((_, error)) = self.forward("ping", object([])) {
            fields.push(("error".into(), string(error)));
        } else if let Ok(connection) = &self.connection {
            let Value::Object(entries) = &connection.status else {
                return Err("invalid project status".into());
            };
            for (key, value) in entries {
                if !fields.iter().any(|(name, _)| name == key) {
                    fields.push((key.clone(), value.clone()));
                }
            }
            let stale = self
                .listed
                .as_deref()
                .is_some_and(|listed| listed != self.digest());
            let bridge = connection.status.get("bridge_build");
            let update = bridge != connection.status.get("running_build")
                && bridge != connection.status.get("pending_build");
            fields.push(("reload_required".into(), json::bool(stale)));
            fields.push(("bridge_update_available".into(), json::bool(update)));
            if stale {
                fields.push((
                    "reload_reason".into(),
                    string("The tool list changed. Request tools/list or reload the MCP connection to clear cached tools."),
                ));
            } else if update {
                fields.push((
                    "reload_reason".into(),
                    string("The worker and bridge use different builds. Reload the MCP connection to update the bridge."),
                ));
            }
        }
        fields.extend([
            (
                "suggested".into(),
                string(self.suggested.root.display().to_string()),
            ),
            ("writable".into(), json::bool(self.selection.is_some())),
            (
                "selection_id".into(),
                self.selection.as_ref().map_or(Value::Null, string),
            ),
        ]);
        Ok(status)
    }

    fn worktree(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        match name {
            "worktree.current" => self.current(),
            "worktree.list" => self.suggested.list(),
            "worktree.select" => {
                self.selection = None;
                let path = wire::text(args, "path")?;
                let target = self.suggested.select(Path::new(&path))?;
                let connection = Connection::attach(&target, self.runtime, &self.identity)?;
                self.selection = Some(server::nonce()?);
                self.target = target;
                self.connection = Ok(connection);
                self.current()
            }
            _ => Err(format!("unknown tool {name}")),
        }
    }

    fn authorize(&mut self, args: &mut Value) -> Result<(), String> {
        let expected = self
            .selection
            .as_deref()
            .ok_or("select a worktree with worktree.select before editing")?;
        if args.get("selection_id").and_then(Value::as_str) != Some(expected) {
            return Err("missing or stale selection_id; verify worktree.current".into());
        }
        if let Err(e) = self.target.verify() {
            self.selection = None;
            return Err(e);
        }
        wire::fields(args)?.retain(|(key, _)| key != "selection_id");
        Ok(())
    }

    fn guard_tool(&mut self, name: &str, args: &mut Value) -> Result<(), String> {
        if name == "project.history"
            && args.get("patch").is_none()
            && args.get("selection_id").is_none()
        {
            return Ok(());
        }
        if name == "editor.ui" {
            let action = args
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("describe");
            let write = action == "write";
            let read = matches!(action, "describe" | "bindings" | "read" | "validate");
            if !read || args.get("selection_id").is_some() {
                self.authorize(args)?;
            }
            if write
                && args
                    .get("expected_revision")
                    .and_then(Value::as_u64)
                    .is_none_or(|rev| rev == 0)
            {
                return Err("editor.ui write requires expected_revision from read_scene".into());
            }
        } else {
            let ask = name == "editor.context"
                && matches!(args, Value::Object(fields) if fields.iter().any(|(k,_)| k != "scene"));
            if !project_read_only(name) || ask {
                self.authorize(args)?;
            }
        }
        Ok(())
    }

    fn forward(&mut self, method: &str, params: Value) -> wire::Rpc {
        let connection = self.connection.as_mut().map_err(|e| (-32000, e.clone()))?;
        let result = connection.call(method, params);
        if let Err((-32000, error)) = &result {
            self.selection = None;
            self.connection = Err(error.clone());
        }
        result
    }

    fn dispatch(&mut self, method: &str, params: Value) -> wire::Rpc {
        match method {
            "initialize" => {
                self.notifications = ToolNotifications::Negotiated;
                Ok(project_initialize(&params))
            }
            "ping" => Ok(object([])),
            "tools/list" => self.tools(params),
            "tools/call" => {
                let name = wire::text(&params, "name").map_err(|e| (-32602, e))?;
                let mut args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| object([]));
                if name.starts_with("worktree.") {
                    return Ok(tool_result(self.worktree(&name, &args)));
                }
                if let Err(error) = self.guard_tool(&name, &mut args) {
                    return Ok(tool_result(Err(error)));
                }
                if let Some(tool) = mesh::resolve(&name) {
                    return Ok(tool_result(self.meshes.call(
                        &self.target.root,
                        tool,
                        &args,
                    )));
                }
                self.forward(
                    method,
                    object([("name", string(name)), ("arguments", args)]),
                )
            }
            _ => self.forward(method, params),
        }
    }

    fn handle(&mut self, line: &str) -> Option<Value> {
        let request = match json::parse(line) {
            Ok(value) => value,
            Err(e) => return Some(wire::response(Value::Null, Err((-32700, e)))),
        };
        let id = request.get("id");
        let Some(method) = request
            .get("method")
            .and_then(Value::as_str)
            .filter(|_| request.get("jsonrpc").and_then(Value::as_str) == Some("2.0"))
        else {
            return Some(wire::response(
                Value::Null,
                Err((-32600, "invalid JSON-RPC request".into())),
            ));
        };
        if id.is_none()
            && method == "notifications/initialized"
            && matches!(self.notifications, ToolNotifications::Negotiated)
        {
            self.notifications = ToolNotifications::Ready {
                announced: self.digest().to_owned(),
            };
        }
        let id = id?.clone();
        let params = request.get("params").cloned().unwrap_or_else(|| object([]));
        Some(wire::response(id, self.dispatch(method, params)))
    }
}

fn tool_result(outcome: Result<Value, String>) -> Value {
    let failed = outcome.is_err();
    let text = match outcome {
        Ok(value) => json::encode(&value),
        Err(message) => message,
    };
    object([
        ("isError", json::bool(failed)),
        (
            "content",
            array(vec![object([
                ("type", string("text")),
                ("text", string(text)),
            ])]),
        ),
    ])
}

fn catalog(mut tools: Vec<Value>) -> Value {
    tools.extend(mesh::catalog());
    let path = object([
        ("type", string("string")),
        (
            "description",
            string("Absolute project root from worktree.list"),
        ),
    ]);
    for (name, description) in [
        (
            "worktree.list",
            "List project paths in this repository, including detached worktrees.",
        ),
        (
            "worktree.current",
            "Check the project root, branch, write selection, builds and whether the tool list needs a reload.",
        ),
        (
            "worktree.select",
            "Select the intended Genos project before editing. Use the returned selection_id for writes. Does not switch the Codex shell or Git.",
        ),
    ] {
        let (properties, required) = if name == "worktree.select" {
            (object([("path", path.clone())]), vec![string("path")])
        } else {
            (object([]), vec![])
        };
        let schema = object([
            ("type", string("object")),
            ("properties", properties),
            ("required", array(required)),
            ("additionalProperties", json::bool(false)),
        ]);
        tools.push(object([
            ("name", string(name)),
            ("description", string(description)),
            ("inputSchema", schema),
        ]));
    }
    object([("tools", array(tools))])
}

pub fn serve(project: Project, runtime: &Path) -> Result<(), String> {
    let identity = server::nonce()?;
    let connection = Connection::attach(&project, runtime, &identity);
    if let Err(error) = &connection {
        eprintln!("{error}");
    }
    let mut bridge = Bridge {
        meshes: mesh::Sessions::default(),
        runtime,
        identity,
        connection,
        suggested: project.clone(),
        target: project,
        selection: None,
        notifications: ToolNotifications::Disabled,
        listed: None,
    };
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Some(line) = wire::read(&mut input).transpose() {
            let failed = line.is_err();
            if tx.send(line).is_err() || failed {
                break;
            }
        }
    });
    let mut output = io::stdout().lock();
    let interval = Duration::from_secs(1);
    let mut next_poll = Instant::now() + interval;
    loop {
        match rx.recv_timeout(next_poll.saturating_duration_since(Instant::now())) {
            Ok(line) => {
                if let Some(response) = bridge.handle(&line.map_err(|e| e.to_string())?) {
                    wire::send(&mut output, &response)?;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Err(RecvTimeoutError::Timeout) => (),
        }
        if Instant::now() >= next_poll {
            if matches!(bridge.notifications, ToolNotifications::Ready { .. })
                && bridge.connection.is_ok()
            {
                let _ = bridge.forward("ping", object([]));
            }
            next_poll = Instant::now() + interval;
        }
        if let Some(change) = bridge.tool_change() {
            wire::send(&mut output, &change)?;
        }
    }
}
