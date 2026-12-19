mod endpoint;

use crate::{project::Project, wire};
use endpoint::Endpoint;
use genos_mcp::{
    json::{self, int, object, string, Value},
    ProjectScene,
};
use std::fs;
use std::io::{BufReader, ErrorKind};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

const PROTOCOL: &str = "genos-project/2";

pub struct Connection {
    reader: BufReader<UnixStream>,
    pub status: Value,
}

impl Connection {
    pub fn attach(project: &Project, runtime: &Path, identity: &str) -> Result<Self, String> {
        let stream = Endpoint::new(project, runtime)?.connect(project)?;
        let reader = BufReader::new(stream);
        Self::handshake(project, reader, "attach", identity)
    }

    fn handshake(
        project: &Project,
        mut reader: BufReader<UnixStream>,
        op: &str,
        identity: &str,
    ) -> Result<Self, String> {
        wire::send(
            reader.get_mut(),
            &object([
                ("protocol", string(PROTOCOL)),
                ("op", string(op)),
                ("bridge", string(identity)),
                ("root", string(project.root.display().to_string())),
                ("scene", string(project.scene.display().to_string())),
            ]),
        )?;
        let status = wire::receive(&mut reader)?;
        if let Some(message) = status.get("error").and_then(Value::as_str) {
            return Err(message.into());
        }
        if wire::text(&status, "protocol")? != PROTOCOL
            || Path::new(&wire::text(&status, "root")?) != project.root
        {
            return Err("wrong project or incompatible backend".into());
        }
        Ok(Self { reader, status })
    }

    pub fn call(&mut self, method: &str, params: Value) -> wire::Rpc {
        let request = object([("method", string(method)), ("params", params)]);
        let result = wire::send(self.reader.get_mut(), &request)
            .and_then(|()| wire::receive(&mut self.reader));
        let reply = result.map_err(|e| {
            let _ = self.reader.get_mut().shutdown(std::net::Shutdown::Both);
            (
                -32000,
                format!("{e}; check the edit outcome and select the worktree again"),
            )
        })?;
        if let Some(error) = reply.get("error") {
            return Err((
                error.get("code").and_then(Value::as_i64).unwrap_or(-32603),
                wire::text(error, "message").unwrap_or_default(),
            ));
        }
        reply
            .get("result")
            .cloned()
            .ok_or_else(|| (-32603, "invalid project reply".into()))
    }
}

pub fn inspect(project: &Project, runtime: &Path, op: &str, as_json: bool) -> Result<(), String> {
    let endpoint = Endpoint::new(project, runtime)?;
    let status = if let Some(stream) = endpoint.probe()? {
        Connection::handshake(project, BufReader::new(stream), op, "")?.status
    } else {
        let mut status = project.identity();
        wire::fields(&mut status)?.push(("running".into(), json::bool(false)));
        status
    };
    if as_json {
        println!("{}", json::encode(&status));
    } else if status.get("running").and_then(Value::as_bool) == Some(true) {
        println!(
            "{} running ({}) with {} clients, unsaved edits: {}",
            project.root.display(),
            wire::text(&status, "instance")?,
            status.get("clients").and_then(Value::as_u64).unwrap_or(0),
            status
                .get("dirty")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        );
    } else {
        println!("{} stopped", project.root.display());
    }
    Ok(())
}

struct Backend {
    project: Project,
    scene: Arc<ProjectScene>,
    instance: String,
}

impl Backend {
    fn clients(&self) -> usize {
        Arc::strong_count(&self.scene) - 1
    }

    fn accept(&mut self, mut reader: BufReader<UnixStream>) -> Result<bool, String> {
        let hello = wire::receive(&mut reader)?;
        let op = wire::text(&hello, "op")?;
        if wire::text(&hello, "protocol")? != PROTOCOL
            || Path::new(&wire::text(&hello, "root")?) != self.project.root
            || (op == "attach" && Path::new(&wire::text(&hello, "scene")?) != self.project.scene)
        {
            return reject(&mut reader, "project root, scene or protocol mismatch");
        }
        let stop = op == "stop";
        let attach = op == "attach";
        if !stop && !attach && op != "status" {
            return reject(&mut reader, "unknown operation");
        }
        if stop && (self.clients() != 0 || self.scene.dirty()) {
            return reject(&mut reader, "server has active clients or unsaved edits");
        }
        if attach {
            if let Err(error) = self.refresh() {
                return reject(&mut reader, &error);
            }
        }
        let mut status = self.project.identity();
        let fields = wire::fields(&mut status)?;
        fields.extend([
            ("protocol".into(), string(PROTOCOL)),
            ("pid".into(), int(i64::from(std::process::id()))),
            ("instance".into(), string(&self.instance)),
            ("running".into(), json::bool(!stop)),
            (
                "clients".into(),
                int(i64::try_from(self.clients()).map_err(|e| e.to_string())? + i64::from(attach)),
            ),
            ("dirty".into(), json::bool(self.scene.dirty())),
            ("documents".into(), self.scene.status()),
        ]);
        if attach {
            // A selection expires on reconnect. Authorship follows this stdio bridge.
            let bridge = wire::text(&hello, "bridge")?;
            if bridge.is_empty() {
                return reject(&mut reader, "missing bridge identity");
            }
            let key = format!("{bridge}\0{}", self.project.root.display());
            let id = genos_load::sha256(key.as_bytes());
            fields.push(("client".into(), string(genos_load::hex(&id[..16]))));
        }
        wire::send(reader.get_mut(), &status)?;
        if attach {
            reader
                .get_mut()
                .set_read_timeout(None)
                .map_err(|e| e.to_string())?;
            let scene = Arc::clone(&self.scene);
            let client = wire::text(&status, "client")?;
            std::thread::spawn(move || {
                let session = scene.connect_as(client);
                while let Ok(request) = wire::receive(&mut reader) {
                    let Ok(method) = wire::text(&request, "method") else {
                        break;
                    };
                    let Some(params) = request.get("params") else {
                        break;
                    };
                    let result = session.dispatch(&method, params);
                    if wire::send(reader.get_mut(), &wire::response(Value::Null, result)).is_err() {
                        break;
                    }
                }
            });
        }
        Ok(stop)
    }

    fn refresh(&mut self) -> Result<(), String> {
        let current = match self.project.verify() {
            Ok(current) => current,
            Err(error) if self.scene.dirty() => {
                return Err(format!(
                    "{error} Restore the original checkout to save outstanding edits."
                ));
            }
            Err(_) => self.project.select(&self.project.root)?,
        };
        if current.scene != self.project.scene {
            return Err("project changed while attaching".into());
        }
        if let Err(error) = self.scene.check_source() {
            if self.clients() != 0 || self.scene.dirty() {
                return Err(format!("{error}. Resolve the conflict before attaching."));
            }
            self.scene = Arc::new(ProjectScene::open_in(&current.root, &current.scene)?);
        }
        self.project = current;
        Ok(())
    }
}

fn reject(reader: &mut BufReader<UnixStream>, message: &str) -> Result<bool, String> {
    wire::send(reader.get_mut(), &object([("error", string(message))]))?;
    Ok(false)
}

pub fn run(project: Project, runtime: &Path) -> Result<(), String> {
    let endpoint = Endpoint::new(&project, runtime)?;
    let _writer = endpoint.lock("writer")?;
    let scene = Arc::new(ProjectScene::open_in(&project.root, &project.scene)?);
    let mut backend = Backend {
        project,
        scene,
        instance: nonce()?,
    };
    match fs::remove_file(&endpoint.socket) {
        Ok(()) => (),
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(e) => return Err(e.to_string()),
    }
    let listener = UnixListener::bind(&endpoint.socket).map_err(|e| e.to_string())?;
    let (tx, rx) = mpsc::sync_channel(8);
    std::thread::spawn(move || {
        for incoming in listener.incoming() {
            if tx.send(incoming).is_err() {
                break;
            }
        }
    });
    let mut last_active = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(Ok(stream)) => {
                if let Err(error) = endpoint.check(&stream) {
                    eprintln!("rejected connection: {error}");
                    continue;
                }
                match backend.accept(BufReader::new(stream)) {
                    Ok(true) => break,
                    Ok(false) => (),
                    Err(err) => eprintln!("client handshake: {err}"),
                }
            }
            Ok(Err(e)) => return Err(e.to_string()),
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err("socket closed".into()),
            Err(mpsc::RecvTimeoutError::Timeout) => (),
        }
        if backend.clients() > 0 || backend.scene.dirty() {
            last_active = Instant::now();
        }
        if !endpoint.socket.exists() || last_active.elapsed() >= Duration::from_secs(300) {
            break;
        }
    }
    fs::remove_file(&endpoint.socket).map_err(|e| e.to_string())
}

pub fn nonce() -> Result<String, String> {
    fs::read_to_string("/proc/sys/kernel/random/uuid")
        .map(|s| s.trim().to_owned())
        .map_err(|e| e.to_string())
}
