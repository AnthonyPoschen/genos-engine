//! The supervisor serializes calls and upgrades at the same boundary. A worker
//! never receives a write between the final checkpoint and the handover.
use super::{artifact::Artifact, endpoint::Endpoint, nonce, worker::Worker, CONTROL, PROTOCOL};
use crate::{project::Project, wire};
use genos_mcp::json::{self, int, object, string, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Pending {
    artifact: Artifact,
    explicit: bool,
    blocked: bool,
}

pub(super) struct Supervisor {
    pub endpoint: Endpoint,
    pub project: Project,
    original: Artifact,
    worker: Worker,
    pending: Option<Pending>,
    previous: Option<PathBuf>,
    retired: BTreeSet<String>,
    last_error: Option<String>,
    idle_since: Option<Instant>,
    grace: Duration,
    pub closing: bool,
    unavailable: bool,
    // Drop the worker and owner lock before letting the next cold start proceed.
    _owner: fs::File,
    shutdown_gate: Option<fs::File>,
}

impl Supervisor {
    pub fn start(project: Project, endpoint: Endpoint, grace: Duration) -> Result<Self, String> {
        let owner = endpoint.lock("owner")?;
        let original = Artifact::process(
            i32::try_from(std::process::id()).map_err(|e| e.to_string())?,
            &[],
        )?;
        let worker = Worker::start(&project, original.clone(), &Value::Null)?;
        Ok(Self {
            project,
            endpoint,
            original,
            worker,
            pending: None,
            previous: None,
            retired: BTreeSet::new(),
            last_error: None,
            idle_since: Some(Instant::now()),
            grace,
            closing: false,
            unavailable: false,
            _owner: owner,
            shutdown_gate: None,
        })
    }

    fn clients(&self) -> u64 {
        self.worker
            .info
            .get("clients")
            .and_then(Value::as_u64)
            .unwrap_or(0)
    }
    fn queued_requests(&self) -> bool {
        self.worker
            .info
            .get("ask_pending")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            > 0
    }
    fn dirty(&self) -> bool {
        self.worker
            .info
            .get("dirty")
            .and_then(Value::as_bool)
            .unwrap_or(true)
    }

    pub fn artifact(&self, pid: i32) -> Result<Artifact, String> {
        Artifact::process(pid, &[&self.original, &self.worker.artifact])
    }

    pub fn status(&self, caller: &str) -> Result<Value, String> {
        let mut status = self.project.identity();
        let fields = wire::fields(&mut status)?;
        fields.extend([
            ("protocol".into(), string(PROTOCOL)),
            ("control".into(), string(CONTROL)),
            ("protocol_min".into(), int(3)),
            ("protocol_max".into(), int(3)),
            ("recovery_format".into(), int(1)),
            ("pid".into(), int(i64::from(std::process::id()))),
            ("worker_pid".into(), int(i64::from(self.worker.pid()))),
            ("instance".into(), string(&self.worker.instance)),
            ("running".into(), json::bool(!self.closing)),
            (
                "ready".into(),
                json::bool(!self.closing && !self.unavailable),
            ),
            ("running_build".into(), string(&self.worker.artifact.digest)),
            ("requested_build".into(), string(caller)),
            (
                "pending_build".into(),
                self.pending
                    .as_ref()
                    .map_or(Value::Null, |p| string(&p.artifact.digest)),
            ),
            (
                "previous".into(),
                self.previous
                    .as_ref()
                    .map_or(Value::Null, |p| string(p.display().to_string())),
            ),
            (
                "last_error".into(),
                self.last_error.as_ref().map_or(Value::Null, string),
            ),
            ("jobs".into(), int(0)),
            (
                "idle_remaining_ms".into(),
                self.idle_since
                    .filter(|_| self.pending.is_none())
                    .map_or(Value::Null, |since| {
                        int(
                            i64::try_from(self.grace.saturating_sub(since.elapsed()).as_millis())
                                .unwrap_or(i64::MAX),
                        )
                    }),
            ),
            (
                "pending_blocked".into(),
                json::bool(self.pending.as_ref().is_some_and(|p| p.blocked)),
            ),
        ]);
        if let Value::Object(entries) = &self.worker.info {
            fields.extend(entries.iter().cloned());
        }
        Ok(status)
    }

    pub fn window(&mut self, op: &str, display: Value, caller: &Artifact) -> Result<(), String> {
        if op == "editor" {
            self.control("attach", caller)?;
        }
        self.worker.command(op, display)?;
        self.update_idle();
        Ok(())
    }

    fn refresh_window(&mut self) -> Result<(), String> {
        if self.worker.info.get("window_open") == Some(&json::bool(true))
            || self
                .worker
                .info
                .get("game_pid")
                .and_then(Value::as_u64)
                .is_some()
            || self
                .worker
                .info
                .get("ask_listeners")
                .and_then(Value::as_u64)
                .is_some_and(|n| n > 0)
        {
            self.worker.command("view-status", Value::Null)?;
            self.update_idle();
        }
        Ok(())
    }

    pub fn control(&mut self, op: &str, artifact: &Artifact) -> Result<(), String> {
        if !self.unavailable {
            self.refresh_window()?;
        }
        if op == "status" {
            return Ok(());
        }
        if self.closing {
            return Err("server stopping. Reconnect".into());
        }
        if self.unavailable {
            return Err(self
                .last_error
                .clone()
                .unwrap_or_else(|| "worker unavailable".into()));
        }
        if op == "stop" {
            if self.queued_requests() {
                return Err("server has pending Ask requests".into());
            }
            if self.clients() != 0 || self.dirty() {
                return Err("server has active clients or unsaved edits".into());
            }
            return self.shutdown();
        }
        match op {
            "attach" => {
                self.project = match self.project.verify() {
                    Ok(current) => current,
                    Err(error) if self.dirty() => {
                        return Err(format!(
                            "{error} Restore the original checkout to save outstanding edits."
                        ))
                    }
                    Err(_) => self.project.select(&self.project.root)?,
                };
                // Re-selecting from a pre-upgrade bridge must not queue a downgrade.
                if self.pending.is_none()
                    && artifact.digest != self.worker.artifact.digest
                    && !self.retired.contains(&artifact.digest)
                {
                    self.pending = Some(Pending {
                        artifact: artifact.clone(),
                        explicit: false,
                        blocked: false,
                    });
                    if self.clients() == 0 {
                        self.replace(false)?;
                    }
                }
            }
            "restart" if self.clients() != 0 => {
                let affected = self
                    .worker
                    .info
                    .get("active_views")
                    .map_or_else(String::new, json::encode);
                return Err(format!(
                    "{} clients and 0 jobs affected. Use mcp restart --confirm or --when-idle. Active views {affected}",
                    self.clients()
                ));
            }
            "restart" | "queue" | "confirm" => {
                self.pending = Some(Pending {
                    artifact: artifact.clone(),
                    explicit: true,
                    blocked: false,
                });
                self.last_error = None;
                if op != "queue" || self.clients() == 0 {
                    self.replace(false)?;
                }
            }
            _ => return Err("unknown control operation".into()),
        }
        Ok(())
    }

    fn replace(&mut self, queued: bool) -> Result<(), String> {
        let pending = self.pending.take().ok_or("no pending build")?;
        let result = self.swap(&pending.artifact, queued);
        if let Err(error) = &result {
            if !self.unavailable {
                let _ = self.worker.command("resume", Value::Null);
            }
            self.last_error = Some(error.clone());
            if pending.explicit || queued {
                self.pending = Some(Pending {
                    blocked: true,
                    ..pending
                });
            }
        } else {
            self.last_error = None;
        }
        result
    }

    fn swap(&mut self, requested: &Artifact, queued: bool) -> Result<(), String> {
        let _gate = self.endpoint.lock("startup")?;
        self.project = self.project.verify()?;
        let build = if queued {
            requested.recheck(&self.worker.artifact)?
        } else {
            requested.clone()
        };
        let checkpoint = self
            .worker
            .command("checkpoint", Value::Null)
            .map_err(|e| format!("checkpoint failed: {e}"))?;
        let mut candidate = Worker::start(&self.project, build, &checkpoint)
            .map_err(|e| format!("candidate rejected: {e}"))?;
        for key in [
            "documents",
            "dirty",
            "clients",
            "active_views",
            "ask_pending",
        ] {
            if candidate.info.get(key) != self.worker.info.get(key) {
                return Err(format!("candidate did not restore {key}"));
            }
        }
        let documents = checkpoint
            .get("documents")
            .ok_or("missing checkpoint documents")?;
        let backup = self
            .backup(documents)
            .map_err(|e| format!("checkpoint backup failed: {e}"))?;
        if queued {
            if let Err(error) = requested.recheck(&candidate.artifact) {
                let _ = fs::remove_dir_all(backup);
                return Err(error);
            }
        }
        let handover = self.worker.command("release", Value::Null).and_then(|_| {
            candidate.command("activate", documents.clone())?;
            if candidate.info.get("writer") != Some(&json::bool(true)) {
                return Err("candidate did not acquire writer lock".into());
            }
            Ok(())
        });
        if let Err(error) = handover {
            drop(candidate);
            if let Err(recovery) = self.worker.command("activate", documents.clone()) {
                self.unavailable = true;
                return Err(format!("candidate activation failed: {error}. Rollback failed: {recovery}. Recovery in {}",backup.display()));
            }
            let _ = fs::remove_dir_all(backup);
            return Err(format!(
                "candidate activation failed: {error}. Restored prior worker"
            ));
        }
        self.retired.insert(self.worker.artifact.digest.clone());
        self.worker = candidate;
        if let Some(old) = self.previous.replace(backup) {
            let _ = fs::remove_dir_all(old);
        }
        Ok(())
    }

    fn backup(&self, documents: &Value) -> Result<PathBuf, String> {
        let dir = self
            .endpoint
            .socket
            .with_extension(format!("previous-{}", nonce()?));
        fs::create_dir(&dir).map_err(|e| e.to_string())?;
        if let Err(e) = self.copy_backup(&dir, documents) {
            let _ = fs::remove_dir_all(&dir);
            return Err(e);
        }
        Ok(dir)
    }

    fn copy_backup(&self, dir: &Path, documents: &Value) -> Result<(), String> {
        let copy =
            |source: &Path, name: &str| fs::copy(source, dir.join(name)).map_err(|e| e.to_string());
        copy(&self.worker.artifact.executable(), "genos-engine")?;
        let docs = documents.as_array().ok_or("invalid document manifest")?;
        for doc in docs {
            let path = PathBuf::from(wire::text(doc, "journal")?);
            copy(
                &path,
                path.file_name()
                    .and_then(|s| s.to_str())
                    .ok_or("invalid journal path")?,
            )?;
        }
        fs::write(
            dir.join("manifest.json"),
            json::encode(&object([
                ("build", string(&self.worker.artifact.digest)),
                ("documents", json::array(docs.to_vec())),
            ])),
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn attach(&mut self, token: &str, client: &str) -> Result<(), String> {
        self.worker.command(
            "attach",
            object([("token", string(token)), ("client", string(client))]),
        )?;
        self.idle_since = None;
        Ok(())
    }

    pub fn call(&mut self, token: &str, mut request: Value) -> Result<Value, String> {
        if self.unavailable {
            return Err("worker unavailable. Check mcp status".into());
        }
        if wire::text(&request, "method")? == "ping" {
            return Ok(wire::response(Value::Null, Ok(object([]))));
        }
        let fields = wire::fields(&mut request)?;
        fields.retain(|(k, _)| k != "token");
        fields.push(("token".into(), string(token)));
        self.worker.command("dispatch", request)
    }

    pub fn detach(&mut self, token: &str) {
        if let Err(error) = self
            .worker
            .command("detach", object([("token", string(token))]))
        {
            if !self.unavailable {
                self.last_error = Some(error);
            }
            return;
        }
        self.update_idle();
    }

    fn update_idle(&mut self) {
        if self.clients() > 0 || self.queued_requests() {
            self.idle_since = None;
        } else if self.idle_since.is_none() {
            self.idle_since = Some(Instant::now());
            if self.pending.as_ref().is_some_and(|p| !p.blocked) {
                if let Err(e) = self.replace(true) {
                    eprintln!("{e}");
                }
            }
        }
    }

    fn shutdown(&mut self) -> Result<(), String> {
        let gate = self.endpoint.lock("startup")?;
        if self.clients() != 0 {
            return Err("server is active".into());
        }
        if let Err(error) = self.worker.command("checkpoint", Value::Null) {
            let message = format!("checkpoint failed: {error}");
            self.last_error = Some(message.clone());
            return Err(message);
        }
        fs::remove_file(&self.endpoint.socket).map_err(|e| e.to_string())?;
        self.shutdown_gate = Some(gate);
        self.closing = true;
        if let Some(dir) = self.previous.take() {
            let _ = fs::remove_dir_all(dir);
        }
        Ok(())
    }

    pub fn idle(&mut self) {
        if !self.closing && !self.unavailable {
            if let Err(e) = self.refresh_window() {
                self.last_error = Some(e);
            }
            self.update_idle();
        }
        if !self.unavailable && self.worker.exited() {
            eprintln!("engine worker exited. Reconnect and check outstanding edit IDs");
            self.closing = true;
            let _ = fs::remove_file(&self.endpoint.socket);
        }
        if !self.closing
            && self.pending.is_none()
            && self.idle_since.is_some_and(|t| t.elapsed() >= self.grace)
        {
            if let Err(e) = self.shutdown() {
                eprintln!("{e}");
                self.idle_since = Some(Instant::now());
            }
        }
    }
}
