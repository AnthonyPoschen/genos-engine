use crate::{args, Result};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Child, Command},
    time::{Duration, Instant},
};
pub struct Config {
    pub values: BTreeMap<String, String>,
    pub settings: Value,
    pub captures: Vec<String>,
    pub picks: Vec<String>,
    pub views: Vec<String>,
    pub out: PathBuf,
}
impl std::ops::Index<&str> for Config {
    type Output = str;
    fn index(&self, key: &str) -> &str {
        &self.values[key]
    }
}
impl Config {
    /// # Errors
    /// Rejects unknown flags, missing arguments and invalid ports.
    pub fn parse(help: &str, port: u16, dir: &str, defaults: &[(&str, &str)]) -> Result<Self> {
        let mut values = BTreeMap::from([
            ("bin".into(), "target/release/genos-lighting".into()),
            ("port".into(), port.to_string()),
            ("out".into(), dir.to_string()),
        ]);
        for &(k, v) in defaults {
            values.insert(k.into(), v.into());
        }
        let mut args = std::env::args().skip(1);
        let mut settings = json!({});
        let (mut captures, mut picks, mut views) = (vec![], vec![], vec![]);
        while let Some(flag) = args.next() {
            let key = flag.strip_prefix("--").ok_or("expected --option")?;
            if !help.contains(&flag) {
                return Err(format!("unknown argument {flag}").into());
            }
            if matches!(key, "attach" | "reference" | "measure-only") {
                values.insert(key.into(), "yes".into());
                continue;
            }
            let val = args
                .next()
                .ok_or_else(|| format!("missing value for {flag}"))?;
            match key {
                "set" => {
                    let (k, v) = val.split_once('=').ok_or("expected KEY=VALUE")?;
                    settings[k] = json!(v);
                }
                "capture" => captures.push(val),
                "pick" => picks.push(val),
                "view" if !values.contains_key("view") => views.push(val),
                _ if values.contains_key(key) => {
                    values.insert(key.into(), val);
                }
                _ => return Err(format!("unknown argument {flag}").into()),
            }
        }
        values["port"].parse::<u16>()?;
        let out = if values["out"].is_empty() {
            PathBuf::new()
        } else {
            std::path::absolute(&values["out"])?
        };
        Ok(Self {
            values,
            settings,
            captures,
            picks,
            views,
            out,
        })
    }
    #[must_use]
    pub fn only(&self, key: &str) -> bool {
        self["only"].split(',').any(|n| n == key)
    }
    /// # Errors
    /// The option is missing or is not a number.
    pub fn num(&self, k: &str) -> Result<f64> {
        Ok(self.values.get(k).ok_or("missing argument")?.parse()?)
    }
}
pub struct Driver {
    port: u16,
    child: Option<Child>,
    timeout: u64,
    pub out: PathBuf,
    scoped: bool,
}
fn delay(ms: u64) {
    std::thread::park_timeout(Duration::from_millis(ms));
}
impl Drop for Driver {
    fn drop(&mut self) {
        if self.child.is_some() {
            let _ = self.request(if self.scoped { "quit" } else { "scene.quit" }, "{}", 5);
            if let Some(mut child) = self.child.take() {
                let t = Instant::now();
                while t.elapsed().as_secs() < if self.scoped { 2 } else { 20 } {
                    if let Ok(Some(_)) = child.try_wait() {
                        return;
                    }
                    delay(50);
                }
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}
impl Driver {
    #[must_use]
    pub fn attach(port: u16) -> Self {
        Self {
            port,
            child: None,
            timeout: 120,
            out: PathBuf::new(),
            scoped: false,
        }
    }
    /// # Errors
    /// The process cannot launch or never draws a lit frame.
    pub fn start(
        cfg: &Config,
        out: &Path,
        scene: &str,
        extra: &[&str],
        scoped: bool,
        timeout: u64,
    ) -> Result<Self> {
        let mut d = Self::attach(cfg["port"].parse()?);
        d.timeout = timeout;
        out.clone_into(&mut d.out);
        d.scoped = scoped;
        if !cfg.values.contains_key("attach") {
            let binary = std::path::absolute(&cfg["bin"])?;
            if !binary.is_file() {
                return Err(format!("{} is not built", binary.display()).into());
            }
            if !scoped
                && scene == "sponza"
                && fs::metadata("assets/built/sponza/sponza.gltf").map_or(true, |m| m.len() < 1024)
            {
                return Err("Sponza is missing or a Git LFS pointer".into());
            }
            fs::create_dir_all(out)?;
            let log = fs::File::create(out.join("run.log"))?;
            let mut cmd = if scoped {
                let mut c = Command::new("systemd-run");
                c.args([
                    "--user",
                    "--scope",
                    "-q",
                    "-p",
                    "MemoryMax=12G",
                    "-p",
                    "MemorySwapMax=0",
                ])
                .arg(binary);
                c
            } else {
                Command::new(binary)
            };
            let size = cfg.values.get("size").map_or("1280x720", String::as_str);
            d.child = Some(
                cmd.args(["--headless", "--menu", "hidden", "--scene", scene])
                    .args(extra)
                    .args(["--size", size, "--mcp-port", &cfg["port"], "--out"])
                    .arg(out)
                    .stdout(log.try_clone()?)
                    .stderr(log)
                    .spawn()?,
            );
        }
        for _ in 0..if scoped { 240 } else { 600 } {
            if let Some(child) = &mut d.child {
                if let Some(status) = child.try_wait()? {
                    d.child = None;
                    return Err(
                        format!("genos-lighting {status}, see {}/run.log", out.display()).into(),
                    );
                }
            }
            if d.request(
                if scoped {
                    "luminance"
                } else {
                    "capture.luminance"
                },
                "{}",
                5,
            )
            .is_ok_and(|v| v["luminance"].as_f64() > Some(0.01))
            {
                return Ok(d);
            }
            delay(1000);
        }
        Err("scene did not load".into())
    }
    fn request(&self, name: &str, body: &str, timeout: u64) -> Result<Value> {
        let reply = Command::new("curl")
            .args([
                "--silent",
                "--show-error",
                "--fail-with-body",
                "--noproxy",
                "*",
                "--max-time",
                &timeout.to_string(),
                "-X",
                "POST",
                &format!("http://localhost:{}/cmd/{name}", self.port),
                "-d",
                body,
            ])
            .output()?;
        if !reply.status.success() {
            return Err(format!(
                "{name}: {} {}",
                String::from_utf8_lossy(&reply.stderr),
                String::from_utf8_lossy(&reply.stdout)
            )
            .into());
        }
        Ok(serde_json::from_slice(&reply.stdout).map_err(|e| format!("{name}: {e}"))?)
    }
    /// # Errors
    /// The command fails or returns invalid JSON.
    pub fn call(&self, name: &str, body: impl Into<Value>) -> Result<Value> {
        self.request(name, &body.into().to_string(), self.timeout)
    }
    /// # Errors
    /// The query fails or returns invalid JSON.
    pub fn get(&self, name: &str) -> Result<Value> {
        self.call(name, json!({}))
    }
    /// # Errors
    /// The scene cannot advance to the requested frame.
    pub fn wait(&self, n: u32) -> Result {
        self.call(
            if self.scoped { "wait" } else { "scene.wait" },
            json!({"frames":n}),
        )?;
        Ok(())
    }
    /// # Errors
    /// The scene fails to advance during the interval.
    pub fn settle(&self, seconds: f64) -> Result {
        let duration = Duration::try_from_secs_f64(seconds)?;
        let start = Instant::now();
        while start.elapsed() < duration {
            self.wait(10)?;
        }
        Ok(())
    }
    /// # Errors
    /// The probe field fails to become resident.
    pub fn ready(&self, fine: bool) -> Result<Value> {
        let deadline = Instant::now() + Duration::from_secs(300);
        for _ in 0..4000 {
            let v = self.get("cone_stats")?;
            if v["cascades"][0]["probes"].as_u64() > Some(0)
                && (!fine || !v["field"].as_str().unwrap_or("").starts_with("coarse"))
            {
                return Ok(v);
            }
            if Instant::now() >= deadline {
                break;
            }
            self.wait(1)?;
        }
        Err("cone field did not become resident".into())
    }
    /// # Errors
    /// The scene cannot pause, run the measurement or resume.
    pub fn paused<T>(&self, measure: impl FnOnce() -> Result<T>) -> Result<T> {
        self.call("scene.time", json!({"pause":true}))?;
        let result = measure();
        self.call("scene.time", json!({"pause":false}))?;
        result
    }
    /// # Errors
    /// The measurement cannot be written.
    pub fn save(&self, path: &str, v: &Value) -> Result {
        fs::write(self.out.join(path), serde_json::to_vec_pretty(v)?)?;
        Ok(())
    }
}
/// # Errors
/// The requested number is absent from the reply.
pub fn num(v: &Value, key: &str) -> Result<f64> {
    v[key]
        .as_f64()
        .ok_or_else(|| format!("missing {key} in {v}").into())
}
/// # Errors
/// The reply does not contain an array.
pub fn list(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "expected array".into())
}
/// # Errors
/// The pose does not have five numeric components.
pub fn pose(text: &str) -> Result<Value> {
    let v = text
        .split(',')
        .map(str::parse)
        .collect::<std::result::Result<Vec<f64>, _>>()?;
    let [x, y, z, yaw, pitch] = v[..] else {
        return Err("pose requires x,y,z,yaw,pitch".into());
    };
    Ok(json!({"position":[x,y,z],"yaw":yaw,"pitch":pitch}))
}
/// # Errors
/// The selected view has no checkpoint.
pub fn view(cfg: &Config, kind: &str) -> Result<(&'static str, Value, PathBuf)> {
    let (scene, p) = match &cfg["view"] {
        "hall" => ("lighting-stress", "14.5,1.7,23.5,-0.3554,0.08"),
        "sponza" => ("sponza", "-13.39384,2.12628,-4.41117,-4.62119,-0.102"),
        _ => return Err("view must be hall or sponza".into()),
    };
    let out = if cfg["out"].is_empty() {
        std::path::absolute(format!(
            "genos-debug/{kind}/{}-{}",
            &cfg["view"], &cfg["size"]
        ))?
    } else {
        cfg.out.clone()
    };
    Ok((
        scene,
        pose(
            cfg.values
                .get("pose")
                .filter(|v| !v.is_empty())
                .map_or(p, String::as_str),
        )?,
        out,
    ))
}
pub fn finish(help: &str, run: fn() -> Result<bool>, code: u8) -> std::process::ExitCode {
    use std::process::ExitCode;
    if args(help).is_none() {
        return ExitCode::SUCCESS;
    }
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("UNSURE: {e}");
            ExitCode::from(code)
        }
    }
}
#[derive(Default)]
pub struct Grades {
    pub passed: usize,
    pub total: usize,
}
impl Grades {
    pub fn grade(&mut self, name: &str, ok: bool, detail: &str) {
        self.total += 1;
        self.passed += usize::from(ok);
        println!("{} {name}: {detail}", if ok { "PASS" } else { "FAIL" });
    }
    #[must_use]
    pub fn result(&self) -> bool {
        println!("{} of {} checks passed", self.passed, self.total);
        self.total > 0 && self.total == self.passed
    }
}
/// # Errors
/// A flicker sample fails or has no popped share.
pub fn worst_flicker(d: &Driver) -> Result<Value> {
    let sample = || d.call("capture.flicker", json!({"frames":60,"mode":"bounce"}));
    let first = sample()?;
    let second = sample()?;
    Ok(
        if num(&second, "popped_share")? > num(&first, "popped_share")? {
            second
        } else {
            first
        },
    )
}
