use crate::{output, ROOT};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const BIN: &str = env!("CI_BIN");
type Output = BTreeMap<String, String>;

pub(crate) struct Temp(pub PathBuf);
impl Temp {
    pub(crate) fn new() -> Self {
        Self(PathBuf::from(
            output(Command::new("mktemp").arg("-d")).unwrap().trim(),
        ))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(root: &str, files: &str, event: &str) -> Output {
    let mut cmd = Command::new(BIN)
        .args(["affected", "--root", root, "--files", "-", "--event", event])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    cmd.stdin
        .take()
        .unwrap()
        .write_all(files.as_bytes())
        .unwrap();
    let out = cmd.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| {
            let (k, v) = line.split_once('=').unwrap();
            (k.into(), v.into())
        })
        .collect()
}

struct Workspace {
    root: Temp,
}
impl Workspace {
    fn new() -> Self {
        let temp = Temp::new();
        let root = &temp.0;
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers=['crates/*','examples/stress','debug/lighting']\nresolver='2'",
        )
        .unwrap();
        for (name, deps) in [
            ("json", ""),
            ("math", ""),
            ("window", ""),
            ("meshcheck", "json"),
            ("meshkernel", "json meshcheck"),
            ("render", "math window json"),
            ("stress", "render"),
            ("scene-program", "meshkernel render"),
            ("lighting", "scene-program render"),
            ("ui", "render"),
        ] {
            let group = match name {
                "stress" => "examples",
                "lighting" => "debug",
                _ => "crates",
            };
            let dir = root.join(group).join(name);
            fs::create_dir_all(dir.join("src")).unwrap();
            let source = match name {
                "lighting" => r#"include_str!("../../../examples/stress/scenes/room.rhai");"#,
                "stress" => r#"include_bytes!("../../../docs/systems/lighting/ref.png");"#,
                "meshkernel" => r#"let mesh = "assets/test/meshes";"#,
                _ => "",
            };
            fs::write(dir.join("src/lib.rs"), source).unwrap();
            let mut manifest = format!(
                "[package]\nname='genos-{name}'\nversion='0.1.0'\nedition='2021'\n[dependencies]\n"
            );
            for dep in deps.split_whitespace() {
                manifest += &format!("genos-{dep}={{path='../../crates/{dep}'}}\n");
            }
            if name == "math" {
                manifest += "[[test]]\nname='shared'\npath='../window/tests/shared_math.rs'\n";
            }
            fs::write(dir.join("Cargo.toml"), manifest).unwrap();
        }
        for path in [
            "examples/stress/scenes/room.rhai",
            "docs/systems/lighting/ref.png",
            "crates/window/tests/shared_math.rs",
            "assets/test/meshes/mesh.gmesh",
        ] {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        output(
            Command::new("git")
                .current_dir(root)
                .args(["init", "-q", "-b", "main"]),
        )
        .unwrap();
        fs::write(
            root.join(".gitattributes"),
            "*.gmesh filter=lfs\n*.png filter=lfs\n*.bin filter=lfs\n",
        )
        .unwrap();
        Self { root: temp }
    }
    fn run(&self, files: &str) -> Output {
        run(self.root.0.to_str().unwrap(), files, "pull_request")
    }
}

const HEAVY: [&str; 5] = [
    "unit_tests",
    "gpu_integrity",
    "noise_gate",
    "gate_knockout",
    "window",
];
fn everything(out: &Output) {
    assert_eq!(out["full"], "true");
    assert_eq!(out["affected_crates"], "all");
    assert_eq!(out["clippy_packages"], "all");
    for job in HEAVY {
        assert_eq!(out[job], "true", "{job}");
    }
}
fn lint_only(out: &Output) {
    assert_eq!(out["full"], "false");
    assert_eq!(out["affected_crates"], "none");
    assert_eq!(out["clippy_packages"], "none");
    for job in HEAVY {
        assert_eq!(out[job], "false", "{job}");
    }
}

#[test]
fn reverse_dependencies_select_jobs() {
    let ws = Workspace::new();
    let mesh = ws.run("crates/meshkernel/src/lib.rs\ncrates/meshcheck/src/a.rs");
    assert_eq!(
        mesh["affected_crates"],
        "genos-lighting genos-meshcheck genos-meshkernel genos-scene-program"
    );
    assert_eq!(mesh["clippy_packages"], mesh["affected_crates"]);
    assert_eq!(mesh["unit_tests"], "true");
    for job in &HEAVY[1..] {
        assert_eq!(mesh[*job], "false");
    }
    assert!(
        ws.run("crates/meshcheck/tests/data.bin")["affected_crates"].contains("genos-meshcheck")
    );
    let shader = ws.run("crates/render/shaders/compose.comp");
    for job in &HEAVY[..4] {
        assert_eq!(shader[*job], "true");
    }
    assert_eq!(shader["window"], "false");
    assert!(!shader["affected_crates"].contains("meshkernel"));
    assert!(shader["affected_crates"].contains("genos-stress"));
    let leaf = ws.run("crates/json/src/lib.rs");
    assert_eq!(leaf["noise_gate"], "true");
    assert!(leaf["affected_crates"].contains("genos-meshkernel"));
    assert!(!leaf["affected_crates"].contains("genos-window"));
    let window = ws.run("crates/window/src/lib.rs");
    assert_eq!(window["window"], "true");
    assert_eq!(window["gpu_integrity"], "true");
}

#[test]
fn readers_and_foreign_targets_join_the_directory_owner() {
    let ws = Workspace::new();
    let docs = ws.run("docs/systems/lighting/ref.png");
    assert_eq!(docs["affected_crates"], "genos-stress");
    assert_eq!(docs["gpu_integrity"], "true");
    assert_eq!(
        ws.run("examples/stress/scenes/room.rhai")["affected_crates"],
        "genos-lighting genos-stress"
    );
    let shared = ws.run("crates/window/tests/shared_math.rs");
    for name in ["genos-math", "genos-window"] {
        assert!(shared["affected_crates"].contains(name));
    }
    assert!(ws.run("assets/test/meshes/mesh.gmesh")["affected_crates"].contains("genos-meshkernel"));
}

#[test]
fn docs_lint_and_unreferenced_lfs_art() {
    let ws = Workspace::new();
    lint_only(
        &ws.run("docs/plans/x.md\nREADME.md\nscripts/lint-semgrep.sh\nscripts/tests/test.sh"),
    );
    lint_only(&ws.run("assets/meshes/soldier/body.gmesh\nassets/meshes/soldier/albedo.png\nasset-registry.jsonl\nskills/humanoid/SKILL.md\ntools/character/fit.rs\ngenos-debug/soldier/x.png\nassets/source/soldier/credits.md"));
    let lint = ws.run("lint/lossy-cast-baseline.txt");
    assert_eq!(lint["clippy_packages"], "all");
    assert_eq!(lint["affected_crates"], "none");
    assert_eq!(lint["noise_gate"], "false");
    everything(&ws.run("assets/materials/x.recipe"));
    everything(&ws.run("mystery/big.bin"));
}

#[test]
fn full_suite_on_ci_changes_unknown_paths_and_errors() {
    let ws = Workspace::new();
    for path in [
        ".github/workflows/lint.yml",
        ".github/workflows/gate-knockout.yml",
        "scripts/ci-apt.sh",
        "scripts/ci-tools/graph.rs",
        "scripts/ci-gpu-integrity.sh",
        "tools/lighting/src/bin/vk-validation-gate.rs",
        ".config/nextest.toml",
        "Cargo.lock",
        "Cargo.toml",
        "clippy.toml",
        "deny.toml",
        "Makefile",
        "rust-toolchain.toml",
        ".gitattributes",
        "mystery/file.bin",
    ] {
        everything(&ws.run(&format!("docs/a.md\ncrates/meshcheck/src/a.rs\n{path}")));
    }
    for event in ["push", "workflow_dispatch", "merge_group"] {
        everything(&run(ws.root.0.to_str().unwrap(), "docs/a.md", event));
    }
    everything(&ws.run(""));
    let empty = Temp::new();
    let error = run(empty.0.to_str().unwrap(), "docs/a.md", "pull_request");
    everything(&error);
    assert_eq!(error["reason"], "classifier error: running everything");
}

#[test]
fn real_workspace_uses_git_lfs_attributes() {
    lint_only(&run(
        ROOT,
        "assets/ci-affected-probe/body.gmesh\nskills/humanoid/SKILL.md\ndocs/a.md",
        "pull_request",
    ));
    let paths = [
        "assets/meshes/x/body.gmesh",
        "assets/meshes/x/albedo.png",
        "assets/materials/x.recipe",
        "assets/test/anims/x.clips",
    ];
    let lfs = crate::affected::lfs_paths(std::path::Path::new(ROOT), &paths).unwrap();
    assert_eq!(lfs, [paths[0].to_string(), paths[1].to_string()].into());
}

#[test]
fn merge_base_excludes_changes_only_on_main() {
    let ws = Workspace::new();
    let root = &ws.root.0;
    let git = |args: &[&str]| {
        output(
            Command::new("git")
                .current_dir(root)
                .args([
                    "-c",
                    "user.email=t@example.com",
                    "-c",
                    "user.name=t",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args),
        )
        .unwrap()
    };
    git(&["commit", "--allow-empty", "-qm", "root"]);
    git(&["checkout", "-qb", "pr"]);
    fs::write(root.join("mine.md"), "m").unwrap();
    git(&["add", "mine.md"]);
    git(&["commit", "-qm", "pr"]);
    git(&["checkout", "-q", "main"]);
    fs::write(root.join("theirs.txt"), "t").unwrap();
    git(&["add", "theirs.txt"]);
    git(&["commit", "-qm", "base moved"]);
    let actual = output(Command::new(BIN).current_dir(root).args([
        "affected",
        "--root",
        ".",
        "--base",
        "main",
        "--head",
        "pr",
        "--github-output",
        "out",
        "--summary",
        "report",
    ]))
    .unwrap();
    assert!(actual.contains("affected_crates=none\n"));
    assert_eq!(fs::read_to_string(root.join("out")).unwrap(), actual);
    assert!(fs::read_to_string(root.join("report"))
        .unwrap()
        .contains("1 changed file(s)"));
}

fn unit(affected: &str, shard: &str) -> Command {
    let mut cmd = Command::new("bash");
    cmd.current_dir(ROOT)
        .arg("scripts/ci-unit-tests.sh")
        .env("GE_DRY_RUN", "1")
        .env_remove("GE_AFFECTED_CRATES")
        .env_remove("GE_SHARD");
    if !affected.is_empty() {
        cmd.env("GE_AFFECTED_CRATES", affected);
    }
    if !shard.is_empty() {
        cmd.env("GE_SHARD", shard);
    }
    cmd
}

fn plan(affected: &str, shard: &str) -> Vec<String> {
    output(&mut unit(affected, shard))
        .unwrap()
        .lines()
        .filter_map(|s| s.strip_prefix("+ ").map(String::from))
        .collect()
}

#[test]
fn shard_partition_applies_to_all_suites_but_only_one_runs_doctests() {
    for affected in ["", "all"] {
        let lines = plan(affected, "");
        assert_eq!(lines.len(), 4);
        assert!(lines[0].contains("--partition hash:1/1"));
        assert!(lines[0].contains("--workspace -E"));
        assert!(lines[1].contains("--cargo-profile release -p genos-restir-ref"));
        assert!(lines[2].contains("binary(=cone_stability)"));
        assert!(lines[3].contains("cargo test --locked --doc --workspace --exclude genos-render"));
        assert!(!lines
            .iter()
            .any(|l| l.contains("noise_gate") || l.contains("fog_")));
    }
    for shard in ["1/3", "2/3", "3/3"] {
        let lines = plan("all", shard);
        let nextest: Vec<_> = lines
            .iter()
            .filter(|l| l.starts_with("cargo nextest"))
            .collect();
        assert_eq!(nextest.len(), 3);
        for line in nextest {
            assert!(line.contains(&format!("--partition hash:{shard}")));
        }
        assert_eq!(
            lines.iter().filter(|l| l.contains("--doc")).count(),
            usize::from(shard == "1/3")
        );
    }
    for shard in ["4/3", "0/3", "1", "a/b"] {
        assert_eq!(unit("all", shard).output().unwrap().status.code(), Some(2));
    }
}

#[test]
fn selected_crates_choose_gpu_checks_and_doctests() {
    assert!(plan("none", "").is_empty());
    let mesh = plan("genos-meshkernel genos-scene-program", "");
    assert_eq!(mesh.len(), 2);
    assert!(mesh[0].contains("-p genos-meshkernel -p genos-scene-program -E"));
    assert!(
        mesh[1].contains("cargo test --locked --doc -p genos-meshkernel -p genos-scene-program")
    );
    assert!(!mesh.join("\n").contains("-p genos-render"));
    let gpu = plan("genos-render", "").join("\n");
    assert!(gpu.contains("binary(=cone_stability)"));
    assert!(gpu.contains("binary(=instance_stride)"));
    assert!(!gpu.contains("--doc"));
}

#[test]
fn rerun_only_posts_for_stranded_attempts() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Temp::new();
    let gh = dir.0.join("gh");
    fs::write(
        &gh,
        r#"#!/bin/sh
echo "$*" >> calls
if [ "$3" = GET ]; then echo "$JOBS"; fi
"#,
    )
    .unwrap();
    fs::set_permissions(gh, fs::Permissions::from_mode(0o755)).unwrap();
    let stranded = r#"{"name":"smoke","conclusion":"cancelled","runner_name":"","steps":[]}"#;
    let success = r#"{"name":"changes","conclusion":"success","runner_name":"GitHub Actions 1","steps":[{}]}"#;
    let failed =
        r#"{"name":"smoke","conclusion":"failure","runner_name":"GitHub Actions 2","steps":[{}]}"#;
    let timed_out = r#"{"name":"smoke","conclusion":"timed_out","runner_name":"GitHub Actions 2","steps":[{}]}"#;
    let started = r#"{"name":"smoke","conclusion":"cancelled","runner_name":"","steps":[{}]}"#;
    for (first, second, attempt, dry, expected, post) in [
        (
            success,
            stranded,
            "1",
            false,
            "rerun: not acquired: smoke",
            true,
        ),
        (
            success,
            stranded,
            "1",
            true,
            "dry-run: rerun: not acquired: smoke",
            false,
        ),
        (
            success,
            stranded,
            "4",
            false,
            "skip: attempt 4 reached --max-attempts 4",
            false,
        ),
        (
            success,
            failed,
            "1",
            false,
            "skip: every job got a runner",
            false,
        ),
        (
            stranded,
            timed_out,
            "1",
            false,
            "skip: a job failed on a runner: smoke",
            false,
        ),
        (
            stranded,
            failed,
            "1",
            false,
            "skip: a job failed on a runner: smoke",
            false,
        ),
        (
            success,
            success,
            "2",
            false,
            "skip: every job got a runner",
            false,
        ),
        (
            success,
            started,
            "1",
            false,
            "skip: every job got a runner",
            false,
        ),
    ] {
        let calls = dir.0.join("calls");
        fs::write(&calls, "").unwrap();
        let mut cmd = Command::new(BIN);
        cmd.current_dir(&dir.0)
            .env("PATH", &dir.0)
            .env("JOBS", format!(r#"{{"jobs":[{first},{second}]}}"#))
            .args([
                "rerun-unacquired",
                "--repo",
                "a/b",
                "--run-id",
                "123",
                "--attempt",
                attempt,
                "--max-attempts",
                "4",
            ]);
        if dry {
            cmd.arg("--dry-run");
        }
        assert_eq!(output(&mut cmd).unwrap().trim(), expected);
        let mut want = format!(
            "api --method GET repos/a/b/actions/runs/123/attempts/{attempt}/jobs?per_page=100\n"
        );
        if post {
            want += "api --method POST repos/a/b/actions/runs/123/rerun-failed-jobs\n";
        }
        assert_eq!(fs::read_to_string(calls).unwrap(), want);
    }
}
