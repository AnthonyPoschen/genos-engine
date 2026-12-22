mod artifact;
mod ask;
mod endpoint;
mod lifecycle;
mod viewport;
pub mod worker;
use lifecycle::Supervisor;

use crate::{project::Project, wire};
use endpoint::Endpoint;
use genos_mcp::{
    json::{self, object, string, Value},
    project_tools,
};
use std::fs;
use std::io::{BufReader, ErrorKind};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

const PROTOCOL: &str = "genos-project/3";
const CONTROL: &str = "genos-control/1";

pub fn catalog_digest() -> String {
    let tools = json::array(project_tools());
    genos_load::hex(&genos_load::sha256(json::encode(&tools).as_bytes()))
}

pub struct Connection {
    reader: BufReader<UnixStream>,
    pub status: Value,
}

impl Connection {
    pub fn attach(project: &Project, runtime: &Path, identity: &str) -> Result<Self, String> {
        let endpoint = Endpoint::new(project, runtime)?;
        let connect = || {
            let stream = endpoint.connect(project)?;
            Self::handshake(
                project,
                BufReader::new(stream),
                "attach",
                identity,
                Value::Null,
            )
        };
        // An idle shutdown can unlink the socket after connect but before the
        // supervisor accepts this handshake. No scene command has been sent.
        let generation = endpoint.generation();
        match connect() {
            Err(_) if generation.is_some() && generation != endpoint.generation() => connect(),
            result => result,
        }
    }

    fn handshake(
        project: &Project,
        mut reader: BufReader<UnixStream>,
        op: &str,
        identity: &str,
        display: Value,
    ) -> Result<Self, String> {
        wire::send(
            reader.get_mut(),
            &object([
                ("protocol", string(PROTOCOL)),
                ("op", string(op)),
                ("control", string(CONTROL)),
                ("bridge", string(identity)),
                ("display", display),
                ("root", string(project.root.display().to_string())),
                ("scene", string(project.scene.display().to_string())),
            ]),
        )?;
        let status = wire::receive(&mut reader)?;
        if let Some(message) = status.get("error").and_then(Value::as_str) {
            if message.contains("protocol mismatch") {
                return Err(format!("{message}. Save edits and stop the previous backend with its original binary, then reload Genos MCP"));
            }
            return Err(message.into());
        }
        if wire::text(&status, "control")? != CONTROL
            || (op == "attach" && wire::text(&status, "protocol")? != PROTOCOL)
            || Path::new(&wire::text(&status, "root")?) != project.root
        {
            return Err("wrong project or incompatible backend".into());
        }
        Ok(Self { reader, status })
    }

    pub fn call(&mut self, method: &str, mut params: Value) -> wire::Rpc {
        let recovery = edit_hint(method, &mut params).map_err(|e| (-32602, e))?;
        let request = object([("method", string(method)), ("params", params)]);
        let result = wire::send(self.reader.get_mut(), &request)
            .and_then(|()| wire::receive(&mut self.reader));
        let reply = result.map_err(|e| {
            let _ = self.reader.get_mut().shutdown(std::net::Shutdown::Both);
            (-32000, format!("{e}. Select the worktree again.{recovery}"))
        })?;
        if let Some(status) = reply.get("status") {
            self.status = status.clone();
        }
        if let Some(error) = reply.get("error") {
            return Err((
                error.get("code").and_then(Value::as_i64).unwrap_or(-32603),
                format!(
                    "{}{recovery}",
                    wire::text(error, "message").unwrap_or_default()
                ),
            ));
        }
        reply
            .get("result")
            .cloned()
            .ok_or_else(|| (-32603, "invalid project reply".into()))
    }
}

fn edit_hint(method: &str, params: &mut Value) -> Result<String, String> {
    if method != "tools/call"
        || !matches!(
            params.get("name").and_then(Value::as_str),
            Some("set_object" | "spawn_object" | "scene.undo")
        )
    {
        return Ok(String::new());
    }
    let (_, args) = wire::fields(params)?
        .iter_mut()
        .find(|(k, _)| k == "arguments")
        .ok_or("missing arguments")?;
    let id = if args.get("request_id").is_some() {
        wire::text(args, "request_id")?
    } else {
        let id = nonce()?;
        wire::fields(args)?.push(("request_id".into(), string(&id)));
        id
    };
    Ok(format!(
        " Check scene.request_status with request_id {id} in the same scene before retrying."
    ))
}

pub fn editor(
    project: &Project,
    runtime: &Path,
    size: Option<&str>,
    close: bool,
) -> Result<(), String> {
    let endpoint = Endpoint::new(project, runtime)?;
    let (op, display, stream) = if close {
        let Some(stream) = endpoint.probe()? else {
            return Ok(());
        };
        ("close-window", Value::Null, stream)
    } else {
        (
            "editor",
            viewport::display_request(runtime, size)?,
            endpoint.connect(project)?,
        )
    };
    let status = Connection::handshake(project, BufReader::new(stream), op, "", display)?.status;
    println!("{}", json::encode(&status));
    Ok(())
}

pub fn inspect(project: &Project, runtime: &Path, op: &str, as_json: bool) -> Result<(), String> {
    let endpoint = Endpoint::new(project, runtime)?;
    let inspect = || {
        endpoint
            .probe()?
            .map(|stream| {
                Connection::handshake(project, BufReader::new(stream), op, "", Value::Null)
            })
            .transpose()
    };
    let generation = endpoint.generation();
    let connection = match inspect() {
        Err(_) if op == "status" && generation != endpoint.generation() => inspect()?,
        result => result?,
    };
    let status = if let Some(connection) = connection {
        connection.status
    } else {
        if matches!(op, "restart" | "queue" | "confirm") {
            return Err("no running backend. Start genos-engine mcp serve first".into());
        }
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
        for key in [
            "running_build",
            "requested_build",
            "pending_build",
            "last_error",
        ] {
            if let Some(value) = status.get(key).and_then(Value::as_str) {
                println!("{key} {value}");
            }
        }
    } else {
        println!("{} stopped", project.root.display());
    }
    Ok(())
}

pub fn nonce() -> Result<String, String> {
    fs::read_to_string("/proc/sys/kernel/random/uuid")
        .map(|s| s.trim().to_owned())
        .map_err(|e| e.to_string())
}

type Shared = Arc<Mutex<Supervisor>>;
fn lock(shared: &Shared) -> std::sync::MutexGuard<'_, Supervisor> {
    shared
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn session_status(state: &Supervisor, caller: &str, client: &str) -> Result<Value, String> {
    let mut status = state.status(caller)?;
    wire::fields(&mut status)?.extend([
        ("client".into(), string(client)),
        ("bridge_build".into(), string(caller)),
    ]);
    Ok(status)
}

struct Session {
    token: String,
    client: String,
    caller: String,
}

fn handshake(
    state: &mut Supervisor,
    hello: &Value,
    pid: i32,
) -> Result<(Value, Option<Session>), String> {
    let op = wire::text(hello, "op")?;
    if hello.get("control").and_then(Value::as_str) != Some(CONTROL)
        || Path::new(&wire::text(hello, "root")?) != state.project.root
    {
        return Err("project root or control protocol mismatch. Reload the Genos MCP connection using the current binary".into());
    }
    if matches!(op.as_str(), "attach" | "editor" | "close-window")
        && (wire::text(hello, "protocol")? != PROTOCOL
            || Path::new(&wire::text(hello, "scene")?) != state.project.scene)
    {
        return Err("incompatible scene or protocol. Upgrade with mcp restart and reload the Genos MCP connection".into());
    }
    let caller = state.artifact(pid)?;
    if matches!(op.as_str(), "editor" | "close-window") {
        state.window(
            &op,
            hello
                .get("display")
                .ok_or("missing display details")?
                .clone(),
            &caller,
        )?;
    } else {
        state.control(&op, &caller)?;
    }
    if op != "attach" {
        return Ok((state.status(&caller.digest)?, None));
    }
    let bridge = wire::text(hello, "bridge")?;
    if bridge.is_empty() {
        return Err("missing bridge identity".into());
    }
    let key = format!("{bridge}\0{}", state.project.root.display());
    let id = genos_load::sha256(key.as_bytes());
    let client = genos_load::hex(&id[..16]);
    let token = nonce()?;
    state.attach(&token, &client)?;
    let status = session_status(state, &caller.digest, &client)?;
    Ok((
        status,
        Some(Session {
            token,
            client,
            caller: caller.digest,
        }),
    ))
}

fn accept(shared: &Shared, stream: UnixStream) -> Result<(), String> {
    let pid = lock(shared).endpoint.check(&stream)?;
    let mut reader = BufReader::new(stream);
    let hello = wire::receive(&mut reader)?;
    let result = handshake(&mut lock(shared), &hello, pid);
    let (status, session) = match result {
        Ok(reply) => reply,
        Err(error) => return wire::send(reader.get_mut(), &object([("error", string(error))])),
    };
    let Some(Session {
        token,
        client,
        caller,
    }) = session
    else {
        return wire::send(reader.get_mut(), &status);
    };
    let shared = Arc::clone(shared);
    std::thread::spawn(move || {
        let mut serve = || -> Result<(), String> {
            reader
                .get_mut()
                .set_read_timeout(None)
                .map_err(|e| e.to_string())?;
            wire::send(reader.get_mut(), &status)?;
            while let Ok(request) = wire::receive(&mut reader) {
                let mut state = lock(&shared);
                let mut reply = state
                    .call(&token, request)
                    .unwrap_or_else(|e| wire::response(Value::Null, Err((-32000, e))));
                let status = session_status(&state, &caller, &client)?;
                drop(state);
                wire::fields(&mut reply)?.push(("status".into(), status));
                wire::send(reader.get_mut(), &reply)?;
            }
            Ok(())
        };
        if let Err(e) = serve() {
            eprintln!("client: {e}");
        }
        lock(&shared).detach(&token);
    });
    Ok(())
}

pub fn run(project: Project, runtime: &Path, grace: Duration) -> Result<(), String> {
    let endpoint = Endpoint::new(&project, runtime)?;
    let socket = endpoint.socket.clone();
    let state = Arc::new(Mutex::new(Supervisor::start(project, endpoint, grace)?));
    match fs::remove_file(&socket) {
        Ok(()) => (),
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(e) => return Err(e.to_string()),
    }
    let listener = UnixListener::bind(&socket).map_err(|e| e.to_string())?;
    let (tx, rx) = mpsc::sync_channel(8);
    std::thread::spawn(move || {
        for incoming in listener.incoming() {
            if tx.send(incoming).is_err() {
                break;
            }
        }
    });
    loop {
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(Ok(stream)) => {
                if let Err(e) = accept(&state, stream) {
                    eprintln!("client handshake: {e}");
                }
            }
            Ok(Err(e)) => return Err(e.to_string()),
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err("socket closed".into()),
            Err(mpsc::RecvTimeoutError::Timeout) => (),
        }
        let mut supervisor = lock(&state);
        supervisor.idle();
        if supervisor.closing || !socket.exists() {
            return Ok(());
        }
    }
}
