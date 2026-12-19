use genos_json::{self as json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{self, Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const TIMEOUT: Duration = Duration::from_secs(30);

// A parallel fork can briefly inherit the write descriptor for a newly
// staged fixture until exec. Retry only that pre-launch OS error.
fn launch(command: &mut Command) -> Child {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        match command.spawn() {
            Err(e)
                if e.kind() == std::io::ErrorKind::ExecutableFileBusy
                    && Instant::now() < deadline =>
            {
                thread::park_timeout(Duration::from_millis(10));
            }
            result => return result.expect("start fixture process"),
        }
    }
}

pub struct Sandbox {
    pub dir: PathBuf,
    pub executable: PathBuf,
    pub vulkan_drivers: Option<std::ffi::OsString>,
}

impl Sandbox {
    #[expect(
        clippy::disallowed_methods,
        reason = "forward the test runner's Vulkan driver choice without inheriting a display"
    )]
    pub fn new() -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("genos-{}-{time}", process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        Self {
            dir: dir.canonicalize().unwrap(),
            executable: PathBuf::from(env!("CARGO_BIN_EXE_genos-engine")),
            vulkan_drivers: std::env::var_os("VK_DRIVER_FILES")
                .or_else(|| std::env::var_os("VK_ICD_FILENAMES")),
        }
    }

    pub fn command(&self, cwd: &Path) -> Command {
        let mut command = Command::new(&self.executable);
        command
            .env_clear()
            .env("XDG_RUNTIME_DIR", &self.dir)
            .current_dir(cwd);
        if let Some(drivers) = &self.vulkan_drivers {
            command.env("VK_DRIVER_FILES", drivers);
        }
        command
    }

    fn engine(&self, cwd: &Path) -> Command {
        let mut command = self.command(cwd);
        command.arg("mcp");
        command
    }

    pub fn run(&self, root: &Path, args: &[&str]) -> Result<String, String> {
        run(self.engine(root).args(args))
    }

    pub fn status(&self, root: &Path) -> Value {
        json::parse(&self.run(root, &["status", "--json"]).unwrap()).unwrap()
    }

    pub fn wait_for_status(&self, root: &Path, ready: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let status = self.status(root);
            if ready(&status) {
                return status;
            }
            assert!(Instant::now() < deadline, "last server status: {status:?}");
            thread::park_timeout(Duration::from_millis(20));
        }
    }

    pub fn wait_for_disconnect(&self, root: &Path) {
        self.wait_for_status(root, |s| s.get("clients") == Some(&json::int(0)));
    }

    pub fn stop(&self, root: &Path) -> Result<(), String> {
        self.wait_for_disconnect(root);
        self.run(root, &["stop"])?;
        assert_eq!(self.status(root).get("running"), Some(&json::bool(false)));
        Ok(())
    }

    pub fn backend(&self, root: &Path) -> Backend {
        self.backend_with_args(root, &[])
    }

    pub fn backend_with_args(&self, root: &Path, args: &[&str]) -> Backend {
        let mut backend = Backend(launch(self.engine(root).arg("backend").args(args)));
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let status = self.status(root);
            if status.get("running") == Some(&json::bool(true)) {
                assert_eq!(
                    status.get("pid"),
                    Some(&json::int(i64::from(backend.0.id())))
                );
                return backend;
            }
            assert_eq!(backend.0.try_wait().unwrap(), None, "backend exited");
            assert!(Instant::now() < deadline, "backend did not start");
        }
    }

    pub fn serve(&self, cwd: &Path) -> Client {
        let mut child = launch(
            self.engine(cwd)
                .arg("serve")
                .stderr(Stdio::null())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped()),
        );
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for line in lines {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Client { child, rx, id: 0 }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

pub fn run(command: &mut Command) -> Result<String, String> {
    let mut child = launch(command.stdout(Stdio::piped()).stderr(Stdio::piped()));
    wait(&mut child).unwrap();
    let response = child.wait_with_output().unwrap();
    if response.status.success() {
        Ok(String::from_utf8(response.stdout).unwrap())
    } else {
        Err(String::from_utf8(response.stderr).unwrap())
    }
}

fn wait(child: &mut Child) -> std::io::Result<ExitStatus> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if start.elapsed() >= TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("process {} did not exit", child.id()),
            ));
        }
        thread::park_timeout(Duration::from_millis(5));
    }
}

pub struct Backend(Child);

impl Backend {
    pub fn crash(mut self) {
        use std::os::unix::process::ExitStatusExt;
        self.0.kill().unwrap();
        assert_eq!(self.0.wait().unwrap().signal(), Some(9));
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct Client {
    child: Child,
    rx: Receiver<std::io::Result<String>>,
    id: i64,
}

impl Client {
    pub fn initialize(&mut self) -> Value {
        let params = json::parse(r#"{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}"#).unwrap();
        let id = self.send("initialize", params);
        let result = self.reply(id);
        assert_eq!(
            result.get("protocolVersion"),
            Some(&json::string("2025-06-18"))
        );
        writeln!(
            self.child.stdin.as_mut().unwrap(),
            r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#
        )
        .unwrap();
        result
    }

    pub fn tools(&mut self) -> Value {
        let id = self.send("tools/list", json::object([]));
        self.reply(id)
    }

    fn send(&mut self, method: &str, params: Value) -> i64 {
        self.id += 1;
        let message = json::object([
            ("jsonrpc", json::string("2.0")),
            ("id", json::int(self.id)),
            ("method", json::string(method)),
            ("params", params),
        ]);
        writeln!(
            self.child.stdin.as_mut().unwrap(),
            "{}",
            json::encode(&message)
        )
        .unwrap();
        self.id
    }

    fn receive(&self, deadline: Instant) -> Value {
        let line = self
            .rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("MCP message")
            .unwrap();
        let response = json::parse(&line).expect("only JSON-RPC on stdout");
        assert_eq!(response.get("jsonrpc"), Some(&json::string("2.0")));
        response
    }

    pub fn expect_tools_changed(&self) {
        let message = self.receive(Instant::now() + TIMEOUT);
        assert!(message.get("id").is_none(), "{message:?}");
        assert_eq!(
            message.get("method"),
            Some(&json::string("notifications/tools/list_changed"))
        );
    }

    pub fn reply(&self, id: i64) -> Value {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let response = self.receive(deadline);
            if response.get("method").is_some() && response.get("id").is_none() {
                continue;
            }
            assert_eq!(response.get("id"), Some(&json::int(id)), "{response:?}");
            assert!(response.get("error").is_none(), "{response:?}");
            return response.get("result").unwrap().clone();
        }
    }

    pub fn send_tool(&mut self, name: &str, args: Value) -> i64 {
        self.send(
            "tools/call",
            json::object([("name", json::string(name)), ("arguments", args)]),
        )
    }

    pub fn tool_reply(&self, id: i64) -> Result<Value, String> {
        let result = self.reply(id);
        let text = result.get("content").unwrap().as_array().unwrap()[0]
            .get("text")
            .unwrap()
            .as_str()
            .unwrap();
        if result.get("isError") == Some(&json::bool(true)) {
            assert_ne!(text, "");
            return Err(text.to_string());
        }
        Ok(json::parse(text).unwrap())
    }

    pub fn call(&mut self, name: &str, args: Value) -> Result<Value, String> {
        let id = self.send_tool(name, args);
        self.tool_reply(id)
    }

    pub fn disconnect(mut self) {
        drop(self.child.stdin.take());
        assert!(wait(&mut self.child).unwrap().success());
        assert!(
            matches!(
                self.rx.recv_timeout(TIMEOUT),
                Err(RecvTimeoutError::Disconnected)
            ),
            "stdout did not close with the bridge"
        );
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
