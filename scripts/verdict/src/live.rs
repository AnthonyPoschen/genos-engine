use crate::{fs, git, score, Args, Command, Evidence, Path, PathBuf, Result, Row, Value, CAPTURE};
use serde_json::json;
use std::fmt::Write as _;
use std::{
    io::Write,
    net::TcpListener,
    process::{Child, Stdio},
    thread::park_timeout,
    time::{Duration, Instant},
};

const VIEWS: [(&str, &str, &str, &str); 8] = [
    ("stress-still", "hall", "stress", "hall"),
    ("stress-still", "room-a", "stress", "room-a"),
    ("stress-moving", "hall-moving", "stress", "hall"),
    ("stress-moving", "box-step-before", "stress", "hall"),
    ("stress-moving", "box-step", "stress", "hall"),
    ("bounce-corner", "corner", "bounce_corner", "corner"),
    ("hell-100", "night-hall", "hell", "hall"),
    ("direct-only", "hall", "stress", "hall"),
];

struct Lock;
impl Lock {
    fn hold() -> Result<Self> {
        let path = Path::new(git::LOCK);
        fs::create_dir_all(path.parent().ok_or("invalid lock")?)?;
        if path.exists() {
            if git::holder(path).is_some() {
                return Err("GPU is busy".into());
            }
            fs::remove_file(path)?;
        }
        let mut file = fs::File::create_new(path)?;
        writeln!(file, "{}", std::process::id())?;
        Ok(Self)
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        if git::holder(Path::new(git::LOCK)) == Some(std::process::id()) {
            let _ = fs::remove_file(git::LOCK);
        }
    }
}

fn request(port: u16, cmd: &str, body: Option<Value>, timeout: &str) -> Result<Value> {
    let mut curl = Command::new("curl");
    curl.args(["-q", "--noproxy", "*", "-fsS", "--max-time", timeout]);
    if let Some(payload) = body {
        curl.args([
            "-H",
            "Content-Type: application/json",
            "-d",
            &payload.to_string(),
        ]);
    }
    let data = git::checked(curl.arg(format!("http://127.0.0.1:{port}/cmd{cmd}")))?;
    if cmd.is_empty() {
        return Ok(Value::Null);
    }
    let value: Value = serde_json::from_str(&data)?;
    if !value.is_object() {
        return Err(format!("mcp {cmd} reply was not an object").into());
    }
    Ok(value)
}
fn wait(child: &mut Child, seconds: u64) -> Result<bool> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(seconds) {
        if child.try_wait()?.is_some() {
            return Ok(true);
        }
        park_timeout(Duration::from_millis(20));
    }
    Ok(false)
}
fn stop(child: &mut Child, port: u16) -> Result<()> {
    let _ = request(port, "/quit", Some(json!({"code":0})), "5");
    if !wait(child, 20)? {
        Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .output()?;
        if !wait(child, 20)? {
            return Err("process ignored SIGTERM".into());
        }
    }
    Ok(())
}

struct Binary<'a> {
    path: &'a Path,
    help: String,
    display: &'a str,
}
impl<'a> Binary<'a> {
    fn probe(path: &'a Path, display: &'a str) -> Result<Self> {
        if !path.is_file() {
            return Err(format!("missing binary {}", path.display()).into());
        }
        let result = Command::new("timeout")
            .arg("15")
            .arg(path)
            .arg("--help")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .output()?;
        if result.status.code() == Some(124) {
            return Err("binary --help timed out".into());
        }
        let help = String::from_utf8_lossy(&result.stdout).to_string()
            + "\n"
            + &String::from_utf8_lossy(&result.stderr);
        Ok(Self {
            path,
            help,
            display,
        })
    }

    fn launch(&self, ev: &Evidence, scene: &str, cp: &str, port: u16) -> Result<Child> {
        let dest = ev.dir.to_string_lossy();
        let port = port.to_string();
        let mut argv = vec![self.path.to_str().ok_or("invalid binary path")?];
        let mut mirrors = Row::new();
        let flags = self
            .help
            .split_whitespace()
            .map(|s| {
                s.split('=')
                    .next()
                    .unwrap_or_default()
                    .trim_end_matches([',', '.', ';', ':'])
            })
            .collect::<Vec<_>>();
        for (flag, value, mirror) in [
            ("--headless", "", ""),
            ("--display", self.display, ""),
            ("--scene", scene, "GENOS_SCENE"),
            ("--checkpoint", cp, "GENOS_CHECKPOINT"),
            ("--mcp-port", &port, "GENOS_MCP_PORT"),
            ("--out", &dest, ""),
            ("--size", "320x180", ""),
            ("--menu", "hidden", "GENOS_MENU"),
        ] {
            if flags.contains(&flag) {
                argv.push(flag);
                if !value.is_empty() {
                    argv.push(value);
                }
            } else if !mirror.is_empty()
                && (flag == "--mcp-port"
                    || self
                        .help
                        .split(|c: char| !c.is_alphanumeric() && c != '_')
                        .any(|s| s == mirror))
            {
                mirrors.insert(mirror.into(), value.into());
            } else if matches!(flag, "--scene" | "--checkpoint") {
                return Err(format!("binary help has no {} argument", &flag[2..]).into());
            }
        }
        ev.write("argv.txt", argv.join("\n") + "\n")?;
        let mut env = format!("WAYLAND_DISPLAY={}\n", self.display);
        for (k, v) in &mirrors {
            writeln!(env, "{k}={v}")?;
        }
        ev.write("launch-env.txt", env)?;
        ev.write("capture.json", CAPTURE)?;
        Ok(Command::new(self.path)
            .args(&argv[1..])
            .env_remove("DISPLAY")
            .env("WAYLAND_DISPLAY", self.display)
            .envs(mirrors)
            .stdout(Stdio::from(fs::File::create(ev.dir.join("stdout.log"))?))
            .stderr(Stdio::from(fs::File::create(ev.dir.join("stderr.log"))?))
            .spawn()?)
    }

    fn capture(&self, dir: PathBuf, scene: &str, cp: &str, limit: u32) -> Result<Row> {
        let ev = Evidence { dir, refs: vec![] };
        let port = TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port();
        let mut child = self.launch(&ev, scene, cp, port)?;
        let measured = measure(&mut child, port, limit, &ev);
        stop(&mut child, port)?;
        measured
    }
}

fn measure(child: &mut Child, port: u16, limit: u32, ev: &Evidence) -> Result<Row> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Err(format!("app exited {status} before mcp answered").into());
        }
        if request(port, "", None, "1").is_ok() {
            break;
        }
        if start.elapsed() > Duration::from_secs(30) {
            return Err("mcp did not answer".into());
        }
        park_timeout(Duration::from_millis(100));
    }
    let settled = request(
        port,
        "/wait_settled",
        Some(json!({"timeout_frames":limit,"quiet_frames":3})),
        "120",
    )?;
    let timing = request(port, "/timing", Some(json!({"frames":30})), "120")?;
    let path = ev.dir.join("pose.png");
    request(
        port,
        "/capture",
        Some(json!({"ui":false,"name":"pose","path":path})),
        "120",
    )?;
    ev.write(
        "mcp.json",
        json!({"settled":settled,"timing":timing}).to_string() + "\n",
    )?;
    if !timing["frame_ms"].is_number() {
        return Err("timing reply has no frame_ms".into());
    }
    Ok(Row::from([
        ("image".into(), path.display().to_string()),
        ("frame_ms".into(), timing["frame_ms"].to_string()),
        (
            "settled".into(),
            u8::from(settled["settled"] == true).to_string(),
        ),
        (
            "settle_frames".into(),
            settled["frames"]
                .as_u64()
                .filter(|n| *n > 0)
                .unwrap_or(u64::from(limit))
                .to_string(),
        ),
    ]))
}

pub fn repeat(a: &Args, ev: &Evidence, path: &Path, n: usize, limit: u32) -> Result<Vec<Row>> {
    let _lock = Lock::hold()?;
    let binary = Binary::probe(path, a.display()?)?;
    let mut rows = Vec::new();
    for i in 1..=n {
        let mut row = binary.capture(
            ev.dir.join(format!("run-{i}")),
            a.get("scene", "stress"),
            a.get("checkpoint", "hall"),
            limit,
        )?;
        row.insert("repeat".into(), i.to_string());
        rows.push(row);
    }
    Ok(rows)
}

pub fn build(a: &Args, ev: &Evidence, label: &str, sha: &str) -> Result<PathBuf> {
    let dir = ev.dir.join("work").join(label);
    let dest = dir.to_str().ok_or("invalid build path")?;
    if dir.exists() {
        git::git(a.repo(), &["worktree", "remove", "--force", dest])?;
    }
    git::git(a.repo(), &["worktree", "add", "--detach", dest, sha])?;
    let result = Command::new("cargo")
        .current_dir(&dir)
        .args([
            "build",
            "--locked",
            "--release",
            "-p",
            "genos-lighting",
            "--manifest-path",
        ])
        .arg(dir.join("Cargo.toml"))
        .env_remove("CARGO_TARGET_DIR")
        .output()?;
    ev.write(
        &format!("build-{label}.log"),
        [result.stdout, result.stderr].concat(),
    )?;
    if !result.status.success() {
        return Err(format!("build {label} failed").into());
    }
    Ok(dir
        .join("target/release")
        .join(a.get("binary-name", "genos-lighting")))
}

pub fn capture_views(a: &Args, ev: &Evidence, left: &Path, right: &Path) -> Result<Vec<Row>> {
    let _lock = Lock::hold()?;
    let first = Binary::probe(left, a.display()?)?;
    let second = Binary::probe(right, a.display()?)?;
    let mut rows = vec![];
    for (name, cp, scene, checkpoint) in VIEWS {
        let mut row = Row::from([
            ("scene".into(), name.into()),
            ("checkpoint".into(), cp.into()),
        ]);
        let mut paths = vec![];
        for (label, binary) in [("base", &first), ("head", &second)] {
            let sample = binary.capture(
                ev.dir.join(label).join(format!("{name}-{cp}")),
                scene,
                checkpoint,
                180,
            )?;
            if sample["settled"] != "1" {
                return Err(
                    format!("{scene} {checkpoint} did not settle within 180 frames").into(),
                );
            }
            row.insert(format!("{label}_ms"), sample["frame_ms"].clone());
            paths.push(PathBuf::from(&sample["image"]));
        }
        score::metrics(&mut row, ev, &paths[0], &paths[1])?;
        rows.push(row);
    }
    Ok(rows)
}
