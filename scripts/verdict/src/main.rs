use std::fmt::Write as _;
mod bench;
mod git;
mod image;
mod live;
mod score;

use serde_json::Value;
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};
use Status::{Error, Fail, Pass, Unsure};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Row = BTreeMap<String, String>;
type Outcome = (Status, String);
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const CAPTURE: &str = "{\"ui\": false, \"name\": \"pose\"}\n";
const HELP: &str = "genos-verdict COMMAND [options]
  precheck --base REF [--head HEAD] [--gpu-busy-percent 50] [--process-file PATH]
           [--gpu-util-file PATH] [--lock PIDFILE]   check merge, GPU and cache
  noise-floor --repeats N [--fixture DIR | --base REF --binary PATH --scene ID
              --checkpoint ID --display NAME] [--settle-frames 600]
  ab-verdict BASE HEAD [--live | --fixture DIR] [--noise-floor spread.json]
             [--scene stress --checkpoint hall --repeats 3 --settle-frames 600]
             [--binary-name genos-lighting]   measure BASE first if no floor
  checkpoint-catalog --fixture DIR [--repeats N]   compare repeated checkpoints
  pose-diff [--before PNG --after PNG | --fixture DIR] [--scene ID --checkpoint ID]
  pr-watch [--state JSON] [--prs-file JSON]   report new PR heads
  rtx4070 RESULTS [--reference DIR_OR_PIN] [--out DIR]   default pin 52875490
Options: --out DIR (default ./genos-debug/verdict/KIND/SHA), --dry-run (no launch),
--repo DIR (default engine checkout), --display WAYLAND_NAME, --sha COMMIT,
--key TEXT and --input FILE (repeatable cache inputs), --cache-dir DIR.";
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Status {
    Pass,
    Unsure,
    Fail,
    Error,
}
impl Status {
    fn name(self) -> &'static str {
        match self {
            Pass => "PASS",
            Fail => "FAIL",
            Unsure => "UNSURE",
            Error => "ERROR",
        }
    }
    fn code(self) -> u8 {
        match self {
            Pass => 0,
            Fail => 1,
            Unsure => 2,
            Error => 3,
        }
    }
}

#[derive(Default)]
struct Args {
    raw: Vec<String>,
    opts: Row,
    keys: Vec<String>,
    inputs: Vec<String>,
    positionals: Vec<String>,
}
impl Args {
    fn allowed(command: &str, flag: &str) -> bool {
        if command == "rtx4070" {
            return matches!(flag, "reference" | "out");
        }
        if matches!(
            flag,
            "dry-run" | "key" | "input" | "sha" | "cache-dir" | "display" | "out"
        ) {
            return true;
        }
        match command {
            "pose-diff" => matches!(
                flag,
                "before" | "after" | "scene" | "checkpoint" | "fixture"
            ),
            "pr-watch" => matches!(flag, "repo" | "state" | "prs-file"),
            "checkpoint-catalog" => matches!(flag, "fixture" | "repeats"),
            "precheck" => matches!(
                flag,
                "base"
                    | "head"
                    | "repo"
                    | "gpu-busy-percent"
                    | "lock"
                    | "process-file"
                    | "gpu-util-file"
            ),
            "ab-verdict" | "noise-floor" => {
                matches!(
                    flag,
                    "scene"
                        | "checkpoint"
                        | "fixture"
                        | "repeats"
                        | "settle-frames"
                        | "repo"
                        | "lock"
                        | "process-file"
                        | "gpu-util-file"
                        | "gpu-busy-percent"
                ) || (command == "noise-floor" && matches!(flag, "base" | "binary"))
                    || (command == "ab-verdict"
                        && matches!(flag, "live" | "binary-name" | "noise-floor"))
            }
            _ => false,
        }
    }
    fn parse(command: &str, raw: Vec<String>, mirrors: &Row) -> Result<Self> {
        let mut a = Self::default();
        let mut iter = raw.iter();
        while let Some(token) = iter.next() {
            if !token.starts_with("--") {
                a.positionals.push(token.clone());
                continue;
            }
            let (flag, inline) = token[2..]
                .split_once('=')
                .map_or((&token[2..], None), |(k, v)| (k, Some(v)));
            if !Self::allowed(command, flag) {
                return Err(format!("unknown option --{flag}").into());
            }
            let value = if matches!(flag, "dry-run" | "live") {
                "1".into()
            } else if let Some(v) = inline {
                v.to_owned()
            } else {
                iter.next()
                    .ok_or_else(|| format!("missing value for --{flag}"))?
                    .clone()
            };
            match flag {
                "key" => a.keys.push(value),
                "input" => a.inputs.push(value),
                _ => {
                    a.opts.insert(flag.into(), value);
                }
            }
        }
        if command == "ab-verdict" {
            for (k, v) in ["base", "head"].into_iter().zip(&a.positionals) {
                a.opts.insert(k.into(), v.clone());
            }
        }
        a.mirrors(command, mirrors)?;
        a.raw = raw;
        Ok(a)
    }
    fn mirrors(&mut self, command: &str, mirrors: &Row) -> Result<()> {
        for (key, mirror) in [
            ("out", "GENOS_VERDICT_OUT"),
            ("display", "GENOS_VERDICT_DISPLAY"),
            ("sha", "GENOS_VERDICT_SHA"),
            ("cache-dir", "GENOS_VERDICT_CACHE_DIR"),
            ("base", "GENOS_VERDICT_BASE"),
            ("head", "GENOS_VERDICT_HEAD"),
            ("scene", "GENOS_VERDICT_SCENE"),
            ("checkpoint", "GENOS_VERDICT_CHECKPOINT"),
            ("noise-floor", "GENOS_VERDICT_NOISE_FLOOR"),
            ("gpu-busy-percent", "GENOS_VERDICT_GPU_BUSY_PERCENT"),
            ("state", "GENOS_VERDICT_PR_STATE"),
            ("reference", "GENOS_VERDICT_4070_REFERENCE"),
            ("repo", "GENOS_VERDICT_REPO"),
            ("settle-frames", "GENOS_VERDICT_SETTLE_FRAMES"),
        ] {
            if !self.has(key)
                && (Self::allowed(command, key)
                    || (command == "ab-verdict" && matches!(key, "base" | "head")))
            {
                if let Some(value) = mirrors.get(mirror) {
                    if !value.trim().is_empty() {
                        self.opts.insert(key.into(), value.trim().into());
                    }
                }
            }
        }
        for key in ["out", "cache-dir", "noise-floor"] {
            if let Some(value) = self.opts.get_mut(key) {
                if let Ok(path) = Path::new(value).strip_prefix("~") {
                    *value = Path::new(mirrors.get("HOME").ok_or("missing home directory")?)
                        .join(path)
                        .display()
                        .to_string();
                }
            }
        }
        Ok(())
    }
    fn has(&self, k: &str) -> bool {
        self.opts.contains_key(k)
    }
    fn get<'a>(&'a self, k: &str, default: &'a str) -> &'a str {
        self.opts.get(k).map_or(default, String::as_str)
    }
    fn need(&self, k: &str) -> Result<&str> {
        self.opts
            .get(k)
            .map(String::as_str)
            .ok_or_else(|| format!("missing --{k}").into())
    }
    fn repo(&self) -> &Path {
        Path::new(self.get("repo", ROOT))
    }
    fn display(&self) -> Result<&str> {
        let name = self.need("display")?;
        if name.rsplit_once('-').is_some_and(|(kind, index)| {
            matches!(kind, "HDMI-A" | "DP" | "eDP" | "DVI-D" | "VGA")
                && index.parse::<u32>().is_ok()
        }) {
            return Err("display name is a connector, pass a Wayland display".into());
        }
        if name.starts_with('.') || name.contains(['/', '\\']) || name.is_empty() {
            return Err("display name must be a Wayland display, not a path".into());
        }
        Ok(name)
    }
    fn fixture(&self) -> Option<&Path> {
        self.opts.get("fixture").map(Path::new)
    }
    fn dry(&self) -> bool {
        self.has("dry-run")
    }
}

fn absolute(path: impl AsRef<Path>) -> Result<PathBuf> {
    let path = path.as_ref();
    Ok(std::path::absolute(path)?)
}

struct Evidence {
    dir: PathBuf,
    refs: Vec<(&'static str, String)>,
}
impl Evidence {
    fn new(args: &Args, kind: &str, label: &str) -> Result<Self> {
        let safe = if label.is_empty()
            || label.contains("..")
            || label.contains(['/', '\\'])
            || label.chars().any(char::is_control)
        {
            "unknown"
        } else {
            label
        };
        let dir = absolute(args.get("out", &format!("genos-debug/verdict/{kind}/{safe}")))?;
        Ok(Self {
            dir,
            refs: Vec::new(),
        })
    }
    fn write(&self, file: &str, data: impl AsRef<[u8]>) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        fs::write(self.dir.join(file), data)?;
        Ok(())
    }
    fn record(&self, a: &Args) -> Result<()> {
        self.write("args.txt", a.raw.join("\n") + "\n")?;
        if !self.refs.is_empty() {
            self.write("sha.txt", self.sha_lines())?;
        }
        Ok(())
    }
    fn sha_lines(&self) -> String {
        let mut lines = String::new();
        for (k, v) in &self.refs {
            let _ = writeln!(lines, "{k} {v}");
        }
        lines
    }
    fn dry(&self, a: &Args) -> Result<Outcome> {
        self.record(a)?;
        self.write(
            "probation.txt",
            "probation\nA miss becomes a test in scripts/verdict/tests/\n",
        )?;
        Ok((Pass, "dry-run".into()))
    }
    fn emit(&self, result: Result<Outcome>) -> ExitCode {
        let (status, mut reason) = result.unwrap_or_else(|e| (Error, e.to_string()));
        if status != Error {
            for (name, value) in &self.refs {
                let _ = write!(reason, " {name}={value}");
            }
        }
        let reason = reason.split_whitespace().collect::<Vec<_>>().join(" ");
        let line = format!(
            "{} {reason} evidence={}\n",
            status.name(),
            self.dir.display()
        );
        if let Err(e) = self.write("verdict.txt", &line) {
            println!("ERROR {e} evidence={}", self.dir.display());
            return Error.code().into();
        }
        print!("{line}");
        status.code().into()
    }
}

fn run(cmd: &str, a: &Args, ev: &mut Evidence) -> Result<Outcome> {
    if a.has("display") {
        a.display()?;
    }
    match cmd {
        "precheck" => git::precheck(a, ev),
        "pr-watch" => git::watch(a, ev),
        "noise-floor" => score::noise(a, ev),
        "ab-verdict" => score::ab(a, ev),
        "checkpoint-catalog" => score::checkpoint(a, ev),
        "pose-diff" => score::pose(a, ev),
        _ => Err("unknown verdict command".into()),
    }
}
fn main() -> ExitCode {
    let mut raw = env::args().skip(1);
    let cmd = raw.next().unwrap_or_default();
    let raw: Vec<_> = raw.collect();
    if cmd.is_empty()
        || std::iter::once(&cmd)
            .chain(&raw)
            .any(|s| matches!(s.as_str(), "-h" | "--help"))
    {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let mirrors = env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .collect();
    let a = match Args::parse(&cmd, raw, &mirrors) {
        Ok(args) => args,
        Err(e) => {
            if cmd == "rtx4070" {
                println!("UNSURE bad arguments");
                return Unsure.code().into();
            }
            println!("ERROR {e}");
            return Error.code().into();
        }
    };
    if cmd == "rtx4070" {
        return match bench::run(&a) {
            Ok(status) => status.code().into(),
            Err(e) => {
                println!("UNSURE {e}");
                Unsure.code().into()
            }
        };
    }
    let (kind, label) = match cmd.as_str() {
        "pose-diff" => ("pose", a.get("checkpoint", "pose")),
        "checkpoint-catalog" => ("checkpoint", "fixture"),
        "ab-verdict" => (
            "ab",
            if a.dry() {
                a.get("head", "dry-run")
            } else {
                "fixture"
            },
        ),
        "pr-watch" => ("pr-watch", "latest"),
        "precheck" | "noise-floor" => (cmd.as_str(), a.get("head", "dry-run")),
        _ => ("unknown", "unknown"),
    };
    let mut ev = match Evidence::new(&a, kind, a.get("sha", label)) {
        Ok(ev) => ev,
        Err(e) => {
            println!("ERROR {e}");
            return Error.code().into();
        }
    };
    let result = run(&cmd, &a, &mut ev);
    ev.emit(result)
}
