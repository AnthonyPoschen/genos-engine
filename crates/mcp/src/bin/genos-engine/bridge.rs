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

struct Bridge<'a> {
    runtime: &'a Path,
    identity: String,
    suggested: Project,
    target: Project,
    connection: Result<Connection, String>,
    selection: Option<String>,
}

impl Bridge<'_> {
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
            for key in ["instance", "client"] {
                fields.push((key.into(), string(wire::text(&connection.status, key)?)));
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
            "initialize" => Ok(project_initialize(&params)),
            "ping" => Ok(object([])),
            "tools/list" => Ok(catalog()),
            "tools/call" => {
                let name = wire::text(&params, "name").map_err(|e| (-32602, e))?;
                let mut args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| object([]));
                if name.starts_with("worktree.") {
                    return Ok(tool_result(self.worktree(&name, &args)));
                }
                if !project_read_only(&name) {
                    if let Err(error) = self.authorize(&mut args) {
                        return Ok(tool_result(Err(error)));
                    }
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

fn catalog() -> Value {
    let path = object([
        ("type", string("string")),
        (
            "description",
            string("Absolute project root from worktree.list"),
        ),
    ]);
    let mut tools = project_tools();
    for (name,description) in [
        ("worktree.list","List project paths in this repository, including detached worktrees."),
        ("worktree.current","Check this Genos session's project root, branch, backend and write selection."),
        ("worktree.select","Select the intended Genos project before editing. Use the returned selection_id for writes. Does not switch the Codex shell or Git."),
    ] {
        let select=name=="worktree.select";
        let schema=object([
            ("type",string("object")),
            ("properties",if select {object([("path",path.clone())])}else{object([])}),
            ("required",array(if select {vec![string("path")]}else{vec![]})),
            ("additionalProperties",json::bool(false)),
        ]);
        tools.push(object([("name",string(name)),("description",string(description)),("inputSchema",schema)]));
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
        runtime,
        identity,
        connection,
        suggested: project.clone(),
        target: project,
        selection: None,
    };
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    while let Some(line) = wire::read(&mut input).map_err(|e| e.to_string())? {
        if let Some(response) = bridge.handle(&line) {
            wire::send(&mut output, &response)?;
        }
    }
    Ok(())
}
