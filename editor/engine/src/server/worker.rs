//! A replaceable engine behind the supervisor's private socket pair.
//! Only the active worker holds the writer lease or accepts scene commands.
mod cell_plan;
mod hold;
mod terrain;
use super::viewport::Views;
use super::{artifact::Artifact, endpoint::Endpoint, nonce, CONTROL, PROTOCOL};
use crate::{project::Project, wire};
use genos_mcp::{
    json::{self, object, string, Value},
    ProjectScene, ProjectSession,
};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufReader};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub(super) struct Worker {
    pub artifact: Artifact,
    pub info: Value,
    pub instance: String,
    child: Child,
    pipe: BufReader<UnixStream>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Worker {
    pub fn start(
        project: &Project,
        artifact: Artifact,
        checkpoint: &Value,
    ) -> Result<Self, String> {
        let (local, remote) = UnixStream::pair().map_err(|e| e.to_string())?;
        let timeout = Some(Duration::from_secs(50));
        local
            .set_read_timeout(timeout)
            .and_then(|()| local.set_write_timeout(timeout))
            .map_err(|e| e.to_string())?;
        let child = Command::new(artifact.executable())
            .args(["mcp", "worker", "--project"])
            .arg(&project.root)
            .current_dir(&project.root)
            .stdin(Stdio::from(OwnedFd::from(remote)))
            .stdout(Stdio::null())
            .spawn()
            .map_err(|e| format!("launch worker: {e}"))?;
        let mut worker = Self {
            artifact,
            child,
            info: Value::Null,
            instance: String::new(),
            pipe: BufReader::new(local),
        };
        let boot = object([
            ("control", string(CONTROL)),
            ("protocol", string(PROTOCOL)),
            ("project", project.identity()),
            ("scene", string(project.scene.display().to_string())),
            ("checkpoint", checkpoint.clone()),
        ]);
        let ready = worker.command("prepare", boot)?;
        if ready.get("control").and_then(Value::as_str) != Some(CONTROL)
            || ready.get("protocol").and_then(Value::as_str) != Some(PROTOCOL)
            || ready.get("project") != Some(&project.identity())
            || ready.get("recovery_format") != Some(&json::int(1))
        {
            return Err("incompatible worker. Reload Genos MCP with a compatible build".into());
        }
        worker.instance = wire::text(&ready, "instance")?;
        wire::text(&worker.info, "catalog_digest")?;
        Ok(worker)
    }

    pub fn exited(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(Some(_)))
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn command(&mut self, op: &str, data: Value) -> Result<Value, String> {
        let reply = wire::send(
            self.pipe.get_mut(),
            &object([("op", string(op)), ("data", data)]),
        )
        .and_then(|()| wire::receive(&mut self.pipe))
        .inspect_err(|_| {
            // A late reply must never be mistaken for the next client's result.
            let _ = self.pipe.get_mut().shutdown(std::net::Shutdown::Both);
        })?;
        if let Some(info) = reply.get("info") {
            self.info = info.clone();
        }
        if let Some(message) = reply.get("error").and_then(Value::as_str) {
            return Err(message.into());
        }
        reply
            .get("result")
            .cloned()
            .ok_or_else(|| "worker sent no result".into())
    }
}

struct Engine {
    scene: ProjectScene,
    sessions: BTreeMap<String, (String, ProjectSession)>,
    writer: Option<File>,
    catalog: String,
    views: Views,
    frozen: bool,
    held: hold::Queue,
}

impl Engine {
    fn prepare(project: &Project, endpoint: &Endpoint, data: &Value) -> Result<Self, String> {
        if wire::text(data, "control")? != CONTROL
            || wire::text(data, "protocol")? != PROTOCOL
            || data.get("project") != Some(&project.identity())
            || Path::new(&wire::text(data, "scene")?) != project.scene
        {
            return Err("incompatible supervisor or project identity".into());
        }
        let checkpoint = data.get("checkpoint").ok_or("missing checkpoint")?;
        let (writer, scene) = if checkpoint.is_null() {
            let lease = endpoint.lock("writer")?;
            (
                Some(lease),
                ProjectScene::open_in(&project.root, &project.scene)?,
            )
        } else {
            (
                None,
                ProjectScene::resume(
                    &project.root,
                    &project.scene,
                    checkpoint.get("documents").ok_or("missing documents")?,
                )?,
            )
        };
        let catalog = super::catalog_digest();
        let mut engine = Self {
            frozen: false,
            held: hold::Queue::default(),
            views: Views::new(&scene),
            writer,
            scene,
            sessions: BTreeMap::new(),
            catalog,
        };
        if !checkpoint.is_null() {
            if let Some(views) = checkpoint.get("views") {
                engine.views.restore(views)?;
            }
            for entry in checkpoint
                .get("sessions")
                .and_then(Value::as_array)
                .ok_or("missing sessions")?
            {
                let client = wire::text(entry, "client")?;
                let session = engine.scene.connect_as(client.clone());
                session.restore(entry.get("view").ok_or("missing view")?)?;
                engine
                    .sessions
                    .insert(wire::text(entry, "token")?, (client, session));
            }
        }
        Ok(engine)
    }

    fn context(
        ask: &mut super::ask::Ask,
        token: &str,
        session: &ProjectSession,
        params: &Value,
    ) -> Result<Value, String> {
        let mut args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| object([]));
        if args.get("audio").is_some() || args.get("events").is_some() {
            return ask.inbox.request_context(&args);
        }
        let doc = args
            .get("scene")
            .map_or_else(|| object([]), |scene| object([("scene", scene.clone())]));
        wire::fields(&mut args)?.retain(|(key, _)| key != "scene");
        let mut context = session.execute("editor.context", &doc)?;
        wire::fields(&mut context)?.append(wire::fields(&mut ask.context(token, &args)?)?);
        Ok(context)
    }

    fn info(&self) -> Value {
        let mut active: Vec<_> = self
            .sessions
            .values()
            .map(|(client, session)| {
                object([
                    ("client", string(client)),
                    ("path", string(session.active_path().display().to_string())),
                ])
            })
            .collect();
        if self.views.open() {
            active.push(object([
                ("client", string("author")),
                ("path", string(self.views.path().display().to_string())),
            ]));
        }
        let mut info = object([
            ("dirty", json::bool(self.scene.dirty())),
            ("documents", self.scene.status()),
            ("catalog_digest", string(&self.catalog)),
            ("writer", json::bool(self.writer.is_some())),
            (
                "clients",
                json::int(i64::try_from(active.len()).unwrap_or(i64::MAX)),
            ),
            ("active_views", json::array(active)),
        ]);
        self.views.info(&mut info);
        info
    }

    fn dispatch(&mut self, project: &Project, data: &Value) -> Result<Value, String> {
        let token = wire::text(data, "token")?;
        let (client, session) = self.sessions.get(&token).ok_or("unknown resume token")?;
        let method = wire::text(data, "method")?;
        let params = data.get("params").ok_or("missing params")?;
        let tool = params
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if method == "tools/call"
            && tool == "project.history"
            && params
                .get("arguments")
                .and_then(|a| a.get("patch"))
                .is_some()
        {
            project.verify()?;
        }
        let result = if method == "tools/call"
            && self.views.holding()
            && matches!(
                tool,
                "set_object" | "spawn_object" | "scene.undo" | "scene.save"
            ) {
            let response = self.held.enqueue(project, session, &token, tool, params);
            self.views.held(self.held.len());
            Ok(match response {
                Ok(value) => genos_mcp::tool_content(json::encode(&value), false),
                Err(message) => genos_mcp::tool_content(message, true),
            })
        } else if method == "tools/call" && matches!(tool, "editor.ui" | "editor.tool") {
            Ok(
                match self.views.inspector_call(project, session, tool, params) {
                    Ok(value) => genos_mcp::tool_content(json::encode(&value), false),
                    Err(error) => genos_mcp::tool_content(error, true),
                },
            )
        } else if method == "tools/call" && matches!(tool, "editor.cell_plan" | "editor.terrain") {
            let call = if tool == "editor.terrain" {
                terrain::call
            } else {
                cell_plan::call
            };
            Ok(match call(project, params) {
                Ok(value) => genos_mcp::tool_content(json::encode(&value), false),
                Err(error) => genos_mcp::tool_content(error, true),
            })
        } else if method == "tools/call" && tool == "editor.context" {
            let mut result = Self::context(&mut self.views.ask, &token, session, params);
            if let Ok(Value::Object(fields)) = &mut result {
                // Audio chunks and walkthrough pages are independent of the live inspector.
                if fields.iter().any(|(key, _)| key == "requests") {
                    let author = self.views.inspector_context();
                    if let Some(marked) = author.get("marked_cells") {
                        fields.push(("marked_cells".into(), marked.clone()));
                    }
                    fields.push(("author".into(), author));
                    if let Some(view) = genos_mcp::terrain_view::read(&project.root) {
                        fields.push(("terrain_view".into(), view));
                    }
                }
            }
            Ok(match result {
                Ok(value) => genos_mcp::tool_content(json::encode(&value), false),
                Err(error) => genos_mcp::tool_content(error, true),
            })
        } else if method == "tools/call"
            && params.get("name").and_then(Value::as_str) == Some("screenshot")
        {
            Ok(self
                .views
                .capture(&project.root, &token, client, session, params))
        } else {
            session.dispatch(&method, params)
        };
        Ok(wire::response(Value::Null, result))
    }

    fn command(
        &mut self,
        project: &Project,
        endpoint: &Endpoint,
        op: &str,
        data: &Value,
    ) -> Result<Value, String> {
        if op == "activate" {
            let lease = endpoint.lock("writer")?;
            project.verify()?;
            // The source and journals must still match the preflight read when
            // we acquire the lease, including after a failed candidate activation.
            ProjectScene::resume(&project.root, &project.scene, data)?;
            self.views.activate(project)?;
            self.scene.activate_history()?;
            self.frozen = false;
            self.writer = Some(lease);
            return Ok(Value::Null);
        }
        // A failed handover can leave both workers inactive. Disconnected
        // transports must still release their views without masking the failure.
        if op == "detach" {
            let token = wire::text(data, "token")?;
            self.sessions.remove(&token);
            self.held.detach(&token);
            self.views.held(self.held.len());
            self.views.detach(&token);
            return Ok(Value::Null);
        }
        if self.writer.is_none() {
            return Err("worker is inactive".into());
        }
        match op {
            "view-status" => self.views.check_game(),
            "resume" => self.frozen = false,
            "close-window" => {
                self.views.close();
                self.held = hold::Queue::default();
            }
            "release" => {
                self.writer = None;
            }
            "checkpoint" => {
                if self.views.holding() {
                    return Err("resume agent edits before restarting".into());
                }
                if self.views.editing() {
                    return Err("finish the drag or Ask draft before restarting".into());
                }
                if self.views.ask.inbox.has_audio() {
                    return Err(
                        "acknowledge or cancel queued voice requests before restarting".into(),
                    );
                }
                let documents = self.scene.checkpoint()?;
                let sessions = self
                    .sessions
                    .iter()
                    .map(|(token, (client, session))| {
                        object([
                            ("token", string(token)),
                            ("client", string(client)),
                            ("view", session.snapshot()),
                        ])
                    })
                    .collect();
                // Hold input still until the replacement owns the lease or we roll back.
                self.frozen = true;
                return Ok(object([
                    ("documents", documents),
                    ("sessions", json::array(sessions)),
                    ("views", self.views.checkpoint()),
                ]));
            }
            "attach" | "editor" => {
                if let Err(error) = self.scene.check_source() {
                    if self.views.open() || !self.sessions.is_empty() || self.scene.dirty() {
                        return Err(format!("{error}. Resolve the conflict before attaching."));
                    }
                    self.scene = ProjectScene::open_in(&project.root, &project.scene)?;
                    let mut fresh = Views::new(&self.scene);
                    std::mem::swap(&mut fresh.ask, &mut self.views.ask);
                    self.views = fresh;
                }
                if op == "editor" {
                    self.views.show(project, data)?;
                    return Ok(Value::Null);
                }
                let client = wire::text(data, "client")?;
                self.sessions.insert(
                    wire::text(data, "token")?,
                    (client.clone(), self.scene.connect_as(client)),
                );
            }
            "dispatch" => {
                return self.dispatch(project, data);
            }
            _ => return Err(format!("unknown worker operation {op}")),
        }
        Ok(Value::Null)
    }
}

pub fn run(project: &Project, runtime: &Path) -> Result<(), String> {
    let endpoint = Endpoint::new(project, runtime)?;
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(message) = wire::receive(&mut input) {
            if tx.send(message).is_err() {
                break;
            }
        }
    });
    // Lifecycle diagnostics use stdout. Keep replies on the full-duplex
    // supervisor socket even during window destruction.
    let mut output = UnixStream::from(
        io::stdin()
            .as_fd()
            .try_clone_to_owned()
            .map_err(|e| e.to_string())?,
    );
    let mut engine: Option<Engine> = None;
    let mut next = Instant::now();
    let mut sweep = next;
    loop {
        let now = Instant::now();
        let mut wake = now + Duration::from_secs(5);
        if let Some(owner) = engine.as_mut().filter(|e| !e.frozen && e.writer.is_some()) {
            if now >= sweep {
                owner.scene.maintain_history();
                sweep = wake;
            }
            wake = sweep;
            if owner.views.open() {
                if now >= next {
                    // A zero delay still polls the command channel between frames.
                    next = now + owner.views.frame(project);
                    owner.resume_edits(project);
                }
                wake = wake.min(next);
            }
        }
        let message = match rx.recv_timeout(wake.saturating_duration_since(Instant::now())) {
            Ok(message) => message,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let op = wire::text(&message, "op")?;
        let data = message.get("data").ok_or("missing worker data")?;
        let result = if let Some(current) = &mut engine {
            Engine::command(current, project, &endpoint, &op, data)
        } else if op == "prepare" {
            Engine::prepare(project, &endpoint, data).and_then(|new| {
                engine = Some(new);
                Ok(object([
                    ("control", string(CONTROL)),
                    ("protocol", string(PROTOCOL)),
                    ("instance", string(nonce()?)),
                    ("project", project.identity()),
                    ("recovery_format", json::int(1)),
                ]))
            })
        } else {
            Err("prepare the worker first".into())
        };
        let response = match result {
            Ok(value) => object([
                ("info", engine.as_ref().map_or(Value::Null, Engine::info)),
                ("result", value),
            ]),
            Err(error) => object([
                ("error", string(error)),
                ("info", engine.as_ref().map_or(Value::Null, Engine::info)),
            ]),
        };
        wire::send(&mut output, &response)?;
    }
    Ok(())
}
