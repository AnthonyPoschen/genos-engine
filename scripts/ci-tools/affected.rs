use crate::{
    graph::{Graph, Names},
    metadata, output, Result, ROOT,
};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};

const FULL: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "clippy.toml",
    "deny.toml",
    "Makefile",
    "rust-toolchain",
    "rust-toolchain.toml",
    ".gitattributes",
    "tools/lighting/src/bin/vk-validation-gate.rs",
    "scripts/vk-validation-gate.py",
];
const LINT: &[&str] = &[
    "scripts/lint.sh",
    "scripts/max-file-size.sh",
    "scripts/install-git-hooks.sh",
    "scripts/fetch-sponza.py",
    "scripts/rust-tools/src/bin/check-terms.rs",
    "scripts/rust-tools/src/bin/fetch-sponza.rs",
];

fn starts(path: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|prefix| path.starts_with(prefix))
}

struct Plan {
    reason: Option<String>,
    crates: Names,
    clippy_all: bool,
}

impl Plan {
    fn full(reason: impl Into<String>) -> Self {
        Self {
            reason: Some(reason.into()),
            crates: Names::new(),
            clippy_all: true,
        }
    }

    fn render(&self) -> [(&'static str, String); 9] {
        let full = self.reason.is_some();
        let names = if full {
            "all".into()
        } else if self.crates.is_empty() {
            "none".into()
        } else {
            self.crates.iter().cloned().collect::<Vec<_>>().join(" ")
        };
        let needed = |roots: &[&str]| full || roots.iter().any(|r| self.crates.contains(*r));
        let gpu = needed(&["genos-render", "genos-stress"]);
        [
            ("full", full.to_string()),
            ("reason", self.reason.clone().unwrap_or_default()),
            ("affected_crates", names.clone()),
            (
                "clippy_packages",
                if self.clippy_all { "all".into() } else { names },
            ),
            ("unit_tests", (full || !self.crates.is_empty()).to_string()),
            ("gpu_integrity", gpu.to_string()),
            ("noise_gate", needed(&["genos-stress"]).to_string()),
            ("gate_knockout", gpu.to_string()),
            (
                "window",
                needed(&["genos-window", "genos-input"]).to_string(),
            ),
        ]
    }
}

fn classify(paths: &[&str], graph: &Graph, event: &str, lfs: &Names) -> Plan {
    if event != "pull_request" {
        return Plan::full(format!("event {event}: every push runs the full suite"));
    }
    if paths.is_empty() {
        return Plan::full("no changed files found");
    }
    let mut seeds = Names::new();
    let mut clippy_all = false;
    for &path in paths {
        if FULL.contains(&path) || starts(path, &[".github/", ".cargo/", ".config/", "scripts/ci-"])
        {
            return Plan::full(format!(
                "{path}: workflow, CI script, lockfile or toolchain change"
            ));
        }
        clippy_all |= path.starts_with("lint/");
        let named = graph.readers(Path::new(path));
        let owner = graph.owner(Path::new(path));
        if !named.is_empty() {
            seeds.extend(named);
            seeds.extend(owner.cloned());
        } else if matches!(
            path,
            "LICENSE" | ".gitignore" | ".mcp.json" | "asset-registry.jsonl"
        ) || path.ends_with(".md")
            || starts(
                path,
                &[
                    "docs/",
                    ".cursor/",
                    "skills/",
                    ".claude-plugin/",
                    "genos-debug/",
                    "lint/",
                ],
            )
            || (path.starts_with("assets/") && lfs.contains(path))
            || LINT.contains(&path)
        {
            continue;
        } else if let Some(name) = owner {
            seeds.insert(name.clone());
        } else if !starts(
            path,
            &[
                "scripts/tests/",
                "scripts/hooks/",
                "scripts/verdict/",
                "scripts/lighting/",
                "tools/",
                "scripts/lint-",
            ],
        ) {
            return Plan::full(format!(
                "{path}: not mapped to a crate; unknown paths run everything"
            ));
        }
    }
    Plan {
        reason: None,
        crates: graph.dependents(seeds),
        clippy_all,
    }
}

fn changed(root: &Path, base: &str, head: &str) -> Result<String> {
    let git = |args: &[&str]| output(Command::new("git").current_dir(root).args(args));
    let merge = git(&["merge-base", base, head])?;
    git(&["diff", "--name-only", "--no-renames", merge.trim(), head])
}

pub(crate) fn lfs_paths(root: &Path, paths: &[&str]) -> Result<Names> {
    let assets: Vec<_> = paths
        .iter()
        .copied()
        .filter(|p| p.starts_with("assets/"))
        .collect();
    if assets.is_empty() {
        return Ok(Names::new());
    }
    let mut child = Command::new("git")
        .current_dir(root)
        .args(["check-attr", "-z", "--stdin", "filter"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().ok_or("git stdin unavailable")?;
    let data = assets.join("\0") + "\0";
    let writer = std::thread::spawn(move || input.write_all(data.as_bytes()));
    let out = child.wait_with_output()?;
    writer.join().map_err(|_| "could not send git paths")??;
    if !out.status.success() {
        return Err("git check-attr failed".into());
    }
    let text = String::from_utf8(out.stdout)?;
    let fields: Vec<_> = text.split_terminator('\0').collect();
    if fields.len() != 3 * assets.len() {
        return Err("incomplete git attributes".into());
    }
    Ok(fields
        .chunks_exact(3)
        .filter(|f| f[2] == "lfs")
        .map(|f| f[0].into())
        .collect())
}

struct Options {
    root: String,
    event: String,
    base: String,
    head: String,
    files: Option<String>,
    github: Option<String>,
    summary: Option<String>,
}

impl Options {
    fn plan(&self) -> Result<(Plan, usize)> {
        let root = Path::new(&self.root);
        let lines = match self.files.as_deref() {
            Some("-") => io::read_to_string(io::stdin())?,
            Some(path) => fs::read_to_string(path)?,
            None if self.event != "pull_request" => String::new(),
            None if self.base.is_empty() || self.head.is_empty() => {
                return Err("--base and --head are required for a pull request".into())
            }
            None => changed(root, &self.base, &self.head)?,
        };
        let paths: Vec<_> = lines
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let graph = Graph::read(&metadata(root, false)?)?;
        Ok((
            classify(&paths, &graph, &self.event, &lfs_paths(root, &paths)?),
            lines.lines().count(),
        ))
    }
}

pub fn run(mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut opts = Options {
        root: ROOT.into(),
        event: "pull_request".into(),
        base: String::new(),
        head: String::new(),
        files: None,
        github: None,
        summary: None,
    };
    while let Some(key) = args.next() {
        if matches!(key.as_str(), "-h" | "--help") {
            println!("affected [--event NAME] [--base BASE --head HEAD | --files PATH] [--root DIR] [--github-output PATH] [--summary PATH]\nCompare HEAD against its merge base with BASE in DIR (default repository root).\n--files reads one path per line (- for stdin). Events other than pull_request run everything.\nAppend key=value lines to --github-output and a Markdown report to --summary.");
            return Ok(());
        }
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {key}"))?;
        match key.as_str() {
            "--event" => opts.event = value,
            "--root" => opts.root = value,
            "--base" => opts.base = value,
            "--head" => opts.head = value,
            "--files" => opts.files = Some(value),
            "--github-output" => opts.github = Some(value),
            "--summary" => opts.summary = Some(value),
            _ => return Err(format!("unknown option {key}").into()),
        }
    }
    let (plan, count) = opts.plan().unwrap_or_else(|err| {
        eprintln!("ci-affected: {err}; running everything");
        (Plan::full("classifier error: running everything"), 0)
    });
    let rows = plan.render();
    let append = |path: String| OpenOptions::new().create(true).append(true).open(path);
    let mut github = opts.github.map(append).transpose()?;
    for (key, value) in &rows {
        println!("{key}={value}");
        if let Some(file) = &mut github {
            writeln!(file, "{key}={value}")?;
        }
    }
    if let Some(path) = opts.summary {
        let mut file = append(path)?;
        writeln!(file, "### ci-affected\n\n| output | value |\n|---|---|")?;
        for (key, value) in &rows {
            writeln!(
                file,
                "| {key} | {} |",
                if value.is_empty() { "-" } else { value }
            )?;
        }
        writeln!(file, "\n{count} changed file(s) against the merge base.")?;
    }
    Ok(())
}
