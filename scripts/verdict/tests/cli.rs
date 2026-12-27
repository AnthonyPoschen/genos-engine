use serde_json::Value;
use std::{fs, path::Path, process::Command};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;
const BIN: &str = env!("CARGO_BIN_EXE_genos-verdict");
const BANDS: &str = "bands top 0.35 mid 0.16 bottom 0.18 left 0.27 right 0.19\n";
const ENERGY: &str = "fill energy: frame 400 sRGB luma all 127.74 mid 107.35\n";

fn cli(dir: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(BIN);
    cmd.current_dir(dir).args(args).args(["--out", "out"]);
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy()
            .starts_with(concat!("GENOS_", "VERDICT_"))
        {
            cmd.env_remove(k);
        }
    }
    cmd
}
fn check(cmd: &mut Command, code: i32) -> std::result::Result<String, Box<dyn std::error::Error>> {
    let output = cmd.output()?;
    let text = String::from_utf8(output.stdout)?;
    assert_eq!(
        output.status.code(),
        Some(code),
        "{text} {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        text.lines()
            .last()
            .is_some_and(|line| line.starts_with(match code {
                0 => "PASS ",
                1 => "FAIL ",
                2 => "UNSURE ",
                _ => "ERROR ",
            })),
        "{text}"
    );
    Ok(text)
}

#[test]
fn rtx4070() -> Result {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    for path in ["run", "pin"] {
        let p = dir.join(path);
        fs::create_dir(&p)?;
        fs::write(p.join("bands"), BANDS)?;
        fs::write(p.join("energy"), ENERGY)?;
        fs::write(p.join("profile.csv"), "frame,lighting_span_ms\n3,8.2\n")?;
    }
    let score = || cli(dir, &["rtx4070", "run", "--reference", "pin"]);
    let text = check(score().env("GENOS_VERDICT_4070_REFERENCE", "missing"), 0)?;
    assert_eq!(text, fs::read_to_string(dir.join("out/verdict.txt"))?);
    let default = check(&mut cli(dir, &["rtx4070", "run"]), 2)?;
    assert!(default.contains("528754908f83b9dd016687d2493b723155028529"));
    fs::write(
        dir.join("run/energy"),
        "fill energy: frame 400 sRGB luma all 174.9 mid 174.7\n",
    )?;
    assert!(check(&mut score(), 1)?.contains("long_run_energy outside tolerance"));
    fs::remove_file(dir.join("run/energy"))?;
    assert!(check(&mut score(), 2)?.contains("missing candidate"));
    fs::write(dir.join("run/energy"), ENERGY)?;
    fs::write(dir.join("run/profile.csv"), "lighting_span_ms\n8.2\n9.5\n")?;
    assert!(check(&mut score(), 2)?.contains("noise band crosses"));
    fs::write(dir.join("run/profile.csv"), "lighting_span_ms\n8.2\n")?;
    let gpu = "GPU_MS frames=30 size=2560x1440 gbuffer=1.2 lighting=10.0 fps=105\n";
    fs::write(dir.join("run/fps"), gpu)?;
    assert!(check(&mut score(), 2)?.contains("profile-passes and GPU_MS disagree"));
    fs::write(dir.join("pin/fps"), gpu.replace("2560", "1920"))?;
    assert!(check(&mut score(), 2)?.contains("picture size differs"));
    fs::remove_file(dir.join("run/profile.csv"))?;
    fs::write(dir.join("run/fps"), "LIGHTING_MS total=8.2\n")?;
    assert!(check(&mut score(), 2)?.contains("lighting_ms missing candidate"));
    Ok(())
}

#[test]
fn image_and_repeat_spreads() -> Result {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let pose = || cli(dir, &["pose-diff", "--fixture", "."]);
    let frame = b"P6\n2 1 255\nabcdef";
    fs::write(dir.join("after.png"), frame)?;
    assert!(check(&mut pose(), 2)?.contains("no previous pose"));
    fs::copy(dir.join("out/pose.png"), dir.join("before.png"))?;
    assert!(check(&mut pose(), 0)?.contains("mean_abs=0 flip=0 blur=0"));
    fs::write(dir.join("after.png"), b"P6\n2 1 255\n000000")?;
    check(&mut pose(), 1)?;
    assert!(dir.join("out/diff.png").is_file());
    let noise = || {
        cli(
            dir,
            &[
                "noise-floor",
                "--fixture",
                ".",
                "--repeats",
                "2",
                "--sha",
                "test",
            ],
        )
    };
    let data="repeat,frame_ms,settled,settle_frames,image\n1,10,true,599,before.png\n2,11,1,600,after.png\n";
    fs::write(dir.join("repeats.csv"), data)?;
    check(&mut noise(), 0)?;
    let spread: Value = serde_json::from_slice(&fs::read(dir.join("out/spread.json"))?)?;
    assert_eq!(spread["frame_ms"]["spread"], 1.0);
    assert!(spread["flip_mean"]["spread"]
        .as_f64()
        .is_some_and(|x| x > 0.1));
    fs::write(dir.join("repeats.csv"), data.replace("600", "601"))?;
    check(&mut noise(), 2)?;
    fs::write(
        dir.join("repeats.csv"),
        data.lines().take(2).collect::<Vec<_>>().join("\n"),
    )?;
    check(
        &mut cli(
            dir,
            &[
                "noise-floor",
                "--fixture",
                ".",
                "--repeats",
                "1",
                "--sha",
                "test",
            ],
        ),
        2,
    )?;
    Ok(())
}

#[test]
fn checkpoint_and_ab_boundaries() -> Result {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let cp = || cli(dir, &["checkpoint-catalog", "--fixture", "."]);
    for (values, code) in [
        ("a,b,0,0", 2),
        ("a,b,0,0\na,b,0,0", 0),
        ("a,b,0,0\na,b,0.12,0", 2),
        ("a,b,0,0\na,b,0,0.5", 1),
    ] {
        fs::write(
            dir.join("repeats.csv"),
            format!("scene,checkpoint,blur_rel,flip_mean\n{values}\n"),
        )?;
        check(&mut cp(), code)?;
        assert!(!dir.join("out/reference").exists());
    }
    fs::write(
        dir.join("spread.json"),
        r#"{"frame_ms":{"spread":1},"flip_mean":{"spread":0.1}}"#,
    )?;
    for (ms, picture, code) in [
        (11., "0.1", 0),
        (11.5, "0.1", 2),
        (12., "0.1", 1),
        (10., "", 2),
        (10., "0.2", 1),
    ] {
        fs::write(
            dir.join("views.csv"),
            format!("scene,checkpoint,base_ms,head_ms,flip_mean\na,b,10,{ms},{picture}\n"),
        )?;
        check(
            &mut cli(dir, &["ab-verdict", "a", "b", "--fixture", "."]),
            code,
        )?;
        assert!(dir.join("out/scenes.csv").is_file());
    }
    Ok(())
}

#[test]
fn watcher_and_dry_run() -> Result {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let watch = || {
        cli(
            dir,
            &["pr-watch", "--state", "state.json", "--prs-file", "prs"],
        )
    };
    for (sha, code) in [("a", 0), ("a", 0), ("b", 2)] {
        fs::write(
            dir.join("prs"),
            format!(r#"[{{"number":7,"head":"{sha}"}}]"#),
        )?;
        check(&mut watch(), code)?;
    }
    assert_eq!(fs::read_to_string(dir.join("out/new-heads.txt"))?, "7 b\n");
    let pre = || cli(dir, &["precheck", "--dry-run"]);
    check(&mut pre(), 3)?;
    check(
        pre()
            .env("GENOS_VERDICT_BASE", "main")
            .env("GENOS_VERDICT_DISPLAY", "DP-3"),
        3,
    )?;
    let text = check(
        pre()
            .env("GENOS_VERDICT_BASE", "main")
            .env("GENOS_VERDICT_DISPLAY", "HDMI-A-2")
            .args(["--display", "wayland-1"]),
        0,
    )?;
    assert_eq!(text, fs::read_to_string(dir.join("out/verdict.txt"))?);
    assert!(text.contains(dir.join("out").to_str().ok_or("invalid path")?));
    Ok(())
}

fn git(root: &Path, args: &[&str]) -> std::result::Result<String, Box<dyn std::error::Error>> {
    let out = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=test@example.org",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()?;
    assert!(out.status.success(), "{out:?}");
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}

fn init(root: &Path) -> Result {
    git(root, &["init", "-q", "-b", "main"])?;
    fs::write(root.join("example"), "root")?;
    git(root, &["add", "example"])?;
    git(root, &["commit", "-qm", "root"])?;
    fs::write(root.join("processes"), "idle")?;
    fs::write(root.join("gpu"), "4")?;
    Ok(())
}

#[test]
fn precheck_follows_origin_and_stops_for_busy_or_conflicting_runs() -> Result {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    init(root)?;
    let clone = root.join("clone");
    git(root, &["clone", "-q", ".", "clone"])?;
    fs::write(root.join("example"), "main")?;
    git(root, &["commit", "-qam", "main"])?;
    let latest = git(root, &["rev-parse", "HEAD"])?;
    let pre = |base: &str| {
        cli(
            root,
            &[
                "precheck",
                "--repo",
                "clone",
                "--base",
                base,
                "--process-file",
                "processes",
                "--gpu-util-file",
                "gpu",
            ],
        )
    };
    assert!(check(&mut pre("main"), 0)?.contains(&latest));
    assert!(check(&mut pre("refs/heads/main"), 3)?.contains("is behind"));
    fs::write(root.join("gpu"), "65")?;
    assert!(check(&mut pre("main"), 2)?.contains("busy gpu"));
    fs::write(root.join("processes"), "/tmp/genos-stress")?;
    assert!(check(&mut pre("main"), 2)?.contains("busy genos-stress"));
    fs::write(clone.join("example"), "divergent")?;
    git(&clone, &["commit", "-qam", "different"])?;
    assert!(check(&mut pre("main"), 1)?.contains("merge conflict"));
    assert!(check(
        &mut cli(
            root,
            &[
                "ab-verdict",
                "main",
                "HEAD",
                "--repo",
                "clone",
                "--live",
                "--display",
                "wayland-test"
            ]
        ),
        1
    )?
    .contains("merge conflict"));
    assert!(!root.join("out/build-base.log").exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn live_floor_captures_before_head_and_cache_skips_the_next_build() -> Result {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    init(dir)?;
    let binary = dir.join("lighting");
    let build = Command::new("rustc")
        .args(["--edition=2021", "tests/fixtures/lighting.rs", "-o"])
        .arg(&binary)
        .output()?;
    assert!(build.status.success(), "{build:?}");
    let script = dir.join("cargo");
    fs::write(
        &script,
        r#"#!/bin/sh
set -eu
if [ "$(basename "$PWD")" = head ]; then
  test -f ../../noise-floor/spread.json
fi
mkdir -p target/release
cp "$LIGHTING" target/release/genos-lighting
echo built >> "$LIGHTING.builds"
"#,
    )?;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
    let run = || {
        let mut cmd = cli(
            dir,
            &[
                "ab-verdict",
                "main",
                "HEAD",
                "--repo",
                ".",
                "--live",
                "--display",
                "wayland-test",
                "--process-file",
                "processes",
                "--gpu-util-file",
                "gpu",
                "--input",
                "example",
                "--key",
                "repeat",
            ],
        );
        cmd.env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
            .env("LIGHTING", &binary)
            .env("DISPLAY", ":1");
        cmd
    };
    let result = check(&mut run(), 0)?;
    assert!(result.contains("5 scenes within noise"));
    assert_eq!(
        fs::read_to_string(dir.join("out/views.csv"))?
            .lines()
            .count(),
        9
    );
    assert!(dir.join("out/noise-floor/run-3/quit").exists());
    assert!(dir.join("out/head/bounce-corner-corner/quit").exists());
    assert!(!dir.join("genos-debug/verdict/gpu.lock").exists());
    assert!(check(&mut run(), 0)?.contains("cached"));
    assert_eq!(
        fs::read_to_string(dir.join("lighting.builds"))?
            .lines()
            .count(),
        2
    );
    Ok(())
}
