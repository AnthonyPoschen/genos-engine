use super::{json, Args, Result, Value};
use std::{
    fs,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Process {
    fn wait_for(&mut self, path: &Path) -> Result<()> {
        let start = Instant::now();
        while !path.exists() {
            if self.0.try_wait()?.is_some() || start.elapsed().as_secs() >= 120 {
                return Err(format!("{} missing, see editor.log", path.display()).into());
            }
            std::thread::park_timeout(Duration::from_millis(100));
        }
        Ok(())
    }
}
pub struct Studio {
    url: String,
    session: String,
    editor: Process,
    _weston: Process,
    runtime: tempfile::TempDir,
}
impl Studio {
    pub fn new(args: &Args, out: &Path) -> Result<Self> {
        let runtime = tempfile::tempdir()?;
        let log = fs::File::create(out.join("editor.log"))?;
        let spawn = |cmd: &mut Command| -> Result<Process> {
            Ok(Process(
                cmd.env("XDG_RUNTIME_DIR", runtime.path())
                    .env("WAYLAND_DISPLAY", "studio")
                    .env("VK_DRIVER_FILES", "/usr/share/vulkan/icd.d/lvp_icd.json")
                    .stdout(log.try_clone()?)
                    .stderr(log.try_clone()?)
                    .spawn()?,
            ))
        };
        let mut weston = spawn(Command::new("weston").args([
            "--backend=headless",
            "--socket=studio",
            "--idle-time=0",
        ]))?;
        weston.wait_for(&runtime.path().join("studio"))?;
        let mut editor = spawn(
            Command::new(&args.editor)
                .args([
                    "--headless",
                    "--viewer-gpu",
                    "--size",
                    "544x624",
                    "--mcp-port",
                    "0",
                    "--out",
                ])
                .arg(out)
                .arg("--drive")
                .arg(json!({"do":"open_file","path":args.mesh}).to_string()),
        )?;
        let file = runtime
            .path()
            .join(format!("genos/mcp/{}.json", editor.0.id()));
        editor.wait_for(&file)?;
        let record: Value = serde_json::from_slice(&fs::read(&file)?)?;
        let mut studio = Self {
            url: record["url"].as_str().ok_or("missing MCP URL")?.into(),
            session: String::new(),
            editor,
            _weston: weston,
            runtime,
        };
        studio.rpc("initialize",&json!({"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"clip-video","version":"1"}}))?;
        Ok(studio)
    }
    fn rpc(&mut self, method: &str, params: &Value) -> Result<Value> {
        let mut cmd = Command::new("curl");
        cmd.args([
            "-fsS",
            "--max-time",
            "120",
            "-H",
            "Content-Type: application/json",
            "-H",
            "Accept: application/json, text/event-stream",
        ]);
        let headers = self.runtime.path().join("headers");
        if self.session.is_empty() {
            cmd.arg("-D").arg(&headers);
        } else {
            cmd.arg("-H")
                .arg(format!("Mcp-Session-Id: {}", self.session));
        }
        let reply = cmd
            .arg("--data-binary")
            .arg(json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}).to_string())
            .arg(&self.url)
            .output()?;
        if !reply.status.success() {
            return Err(String::from_utf8_lossy(&reply.stderr).into_owned().into());
        }
        if self.session.is_empty() {
            self.session = fs::read_to_string(headers)?
                .lines()
                .filter_map(|s| s.split_once(':'))
                .find(|(k, _)| k.eq_ignore_ascii_case("mcp-session-id"))
                .ok_or("missing MCP session")?
                .1
                .trim()
                .into();
        }
        let mut data: Value = serde_json::from_slice(&reply.stdout)?;
        if !data["error"].is_null() {
            return Err(data["error"].to_string().into());
        }
        Ok(data["result"].take())
    }
    pub fn call(&mut self, name: &str, arguments: &Value) -> Result<Value> {
        for retry in 0..4 {
            let reply = self.rpc("tools/call", &json!({"name":name,"arguments":arguments}))?;
            let content = reply["content"].as_array().ok_or("missing tool response")?;
            let text = content
                .first()
                .and_then(|v| v["text"].as_str())
                .unwrap_or("");
            if reply["isError"] == true {
                if retry < 3 && text == format!("unknown command {}", name.replace('.', "_")) {
                    continue;
                }
                return Err(text.to_owned().into());
            }
            if name == "screenshot" {
                return Ok(content
                    .iter()
                    .find(|v| v["type"] == "image")
                    .ok_or("no screenshot")?["data"]
                    .clone());
            }
            return Ok(serde_json::from_str(text)?);
        }
        Err("viewer unavailable".into())
    }
    pub fn close(&mut self) -> Result<()> {
        let status = Command::new("curl")
            .args([
                "-fsS",
                "--max-time",
                "10",
                "-H",
                "Content-Type: application/json",
                "-d",
                r#"{"code":0}"#,
            ])
            .arg(format!("{}/cmd/quit", self.url.trim_end_matches("/mcp")))
            .stdout(Stdio::null())
            .status()?;
        if !status.success() {
            return Err("quit request failed".into());
        }
        let start = Instant::now();
        while self.editor.0.try_wait()?.is_none() {
            if start.elapsed().as_secs() >= 15 {
                return Err("editor quit timed out".into());
            }
            std::thread::park_timeout(Duration::from_millis(50));
        }
        Ok(())
    }
}
