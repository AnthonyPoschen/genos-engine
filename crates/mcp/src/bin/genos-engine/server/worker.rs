//! A replaceable engine behind the supervisor's private socket pair.
//! Only the active worker holds the writer lease or accepts scene commands.
use super::{artifact::Artifact, endpoint::Endpoint, nonce, CONTROL, PROTOCOL};
use crate::{project::Project, wire};
use genos_mcp::{
    json::{self, object, string, Value},
    ProjectScene, ProjectSession,
};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufReader};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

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
        let timeout = Some(Duration::from_secs(6));
        local
            .set_read_timeout(timeout)
            .and_then(|()| local.set_write_timeout(timeout))
            .map_err(|e| e.to_string())?;
        let input = remote.try_clone().map_err(|e| e.to_string())?;
        let child = Command::new(artifact.executable())
            .args(["mcp", "worker", "--project"])
            .arg(&project.root)
            .current_dir(&project.root)
            .stdin(Stdio::from(OwnedFd::from(input)))
            .stdout(Stdio::from(OwnedFd::from(remote)))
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
        if let Some(message) = reply.get("error").and_then(Value::as_str) {
            return Err(message.into());
        }
        self.info = reply.get("info").ok_or("worker sent no status")?.clone();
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
            writer,
            scene,
            sessions: BTreeMap::new(),
            catalog,
        };
        if !checkpoint.is_null() {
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

    fn info(&self) -> Value {
        object([
            ("dirty", json::bool(self.scene.dirty())),
            ("documents", self.scene.status()),
            ("catalog_digest", string(&self.catalog)),
            ("writer", json::bool(self.writer.is_some())),
            (
                "active_views",
                json::array(
                    self.sessions
                        .values()
                        .map(|(client, session)| {
                            object([
                                ("client", string(client)),
                                ("path", string(session.active_path().display().to_string())),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "clients",
                json::int(i64::try_from(self.sessions.len()).unwrap_or(i64::MAX)),
            ),
        ])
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
            self.writer = Some(lease);
            return Ok(Value::Null);
        }
        // A failed handover can leave both workers inactive. Disconnected
        // transports must still release their views without masking the failure.
        if op == "detach" {
            self.sessions.remove(&wire::text(data, "token")?);
            return Ok(Value::Null);
        }
        if self.writer.is_none() {
            return Err("worker is inactive".into());
        }
        match op {
            "release" => {
                self.writer = None;
            }
            "checkpoint" => {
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
                return Ok(object([
                    ("documents", documents),
                    ("sessions", json::array(sessions)),
                ]));
            }
            "attach" => {
                if let Err(error) = self.scene.check_source() {
                    if !self.sessions.is_empty() || self.scene.dirty() {
                        return Err(format!("{error}. Resolve the conflict before attaching."));
                    }
                    self.scene = ProjectScene::open_in(&project.root, &project.scene)?;
                }
                let client = wire::text(data, "client")?;
                self.sessions.insert(
                    wire::text(data, "token")?,
                    (client.clone(), self.scene.connect_as(client)),
                );
            }
            "dispatch" => {
                let (_, session) = self
                    .sessions
                    .get(&wire::text(data, "token")?)
                    .ok_or("unknown resume token")?;
                let result = session.dispatch(
                    &wire::text(data, "method")?,
                    data.get("params").ok_or("missing params")?,
                );
                return Ok(wire::response(Value::Null, result));
            }
            _ => return Err(format!("unknown worker operation {op}")),
        }
        Ok(Value::Null)
    }
}

pub fn run(project: &Project, runtime: &Path) -> Result<(), String> {
    let endpoint = Endpoint::new(project, runtime)?;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut engine = None;
    while let Some(line) = wire::read(&mut input).map_err(|e| e.to_string())? {
        let message = json::parse(&line)?;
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
            Err(error) => object([("error", string(error))]),
        };
        wire::send(&mut output, &response)?;
    }
    Ok(())
}
