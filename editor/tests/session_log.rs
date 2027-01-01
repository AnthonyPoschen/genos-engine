#![cfg(unix)]

#[path = "../../tests/scratch.rs"]
mod scratch;

use std::{fs, io, path::Path, process::Command};

fn failed_launch(out: &Path, scene: &str) -> io::Result<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_genos-editor"))
        .args(["--headless", "--scene", scene, "--out"])
        .arg(out)
        .output()?;
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!("genos-editor: unknown scene {scene}")),
        "{stderr}"
    );
    Ok(stderr.into_owned())
}

#[test]
fn failed_launches_keep_separate_errors_after_process_exit() -> io::Result<()> {
    let out = scratch::unique_temp_dir();
    failed_launch(&out, "missing-first")?;
    failed_launch(&out, "missing-second")?;
    let files = fs::read_dir(out.join("sessions"))?
        .map(|entry| fs::read_to_string(entry?.path()))
        .collect::<io::Result<Vec<_>>>()?;
    assert_eq!(files.len(), 2);
    for scene in ["missing-first", "missing-second"] {
        assert!(
            files.iter().any(|text| {
                text.contains(&format!("scene={scene}"))
                    && text.contains(&format!("genos-editor: unknown scene {scene}"))
                    && text.ends_with("exit=1\n")
            }),
            "{files:?}"
        );
    }
    Ok(())
}

#[test]
fn blocked_sessions_directory_preserves_the_editor_error() -> io::Result<()> {
    let out = scratch::unique_temp_dir();
    fs::write(out.join("sessions"), "keep")?;
    assert!(failed_launch(&out, "missing-fallback")?.contains("session log unavailable"));
    assert_eq!(fs::read_to_string(out.join("sessions"))?, "keep");
    Ok(())
}

#[test]
fn retention_skips_active_and_unrelated_files() -> io::Result<()> {
    let out = scratch::unique_temp_dir();
    let sessions = out.join("sessions");
    fs::create_dir(&sessions)?;
    let locked = sessions.join("editor-1000-1.log");
    let active = fs::File::create(&locked)?;
    active.lock()?;
    active.set_modified(std::time::UNIX_EPOCH)?;
    let old = sessions.join("editor-1000-2.log");
    fs::File::create(&old)?.set_modified(std::time::UNIX_EPOCH)?;
    let notes = sessions.join("editor-my-notes.log");
    fs::File::create(&notes)?.set_modified(std::time::UNIX_EPOCH)?;
    failed_launch(&out, "missing-retention")?;
    assert!(!old.exists());
    assert!(locked.exists() && notes.exists());
    for pid in 3..=25 {
        fs::write(sessions.join(format!("editor-1000-{pid}.log")), "")?;
    }
    failed_launch(&out, "missing-count")?;
    assert_eq!(fs::read_dir(sessions)?.count(), 22);
    Ok(())
}

#[test]
#[ignore = "requires a Vulkan renderer"]
fn named_setups_leave_the_normal_viewport_untouched() -> Result<(), Box<dyn std::error::Error>> {
    let root = scratch::unique_temp_dir();
    let run = |args: &[&str]| -> io::Result<()> {
        let output = Command::new(env!("CARGO_BIN_EXE_genos-editor"))
            .env("XDG_CONFIG_HOME", &root)
            .env_remove("GENOS_FPS_COUNTER")
            .args(["--resume", "--headless", "--mcp-port", "0", "--frames", "65", "--size", "960x600", "--out"])
            .arg(&root)
            .args(args)
            .output()?;
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        Ok(())
    };
    // Open Settings, enable the counter, and hide the handles.
    run(&["--default-scene", "camera", "--press", "331,36", "--press", "318,136", "--press", "318,175"])?;
    let file = fs::read_dir(root.join("genos/editor-sessions"))?
        .next().ok_or("missing saved view")??.path();
    // Settings → Rendering → Anti-aliasing → TAA 4x.
    run(&["--press", "331,36", "--press", "120,253", "--press", "120,136", "--press", "120,253"])?;
    let original = fs::read_to_string(&file)?;
    let view = genos_json::parse(&original)?;
    assert_eq!(view.get("scene").and_then(genos_json::Value::as_str), Some("camera"));
    assert_eq!(view.get("fps"), Some(&genos_json::bool(true)));
    assert_eq!(view.get("antialias").and_then(genos_json::Value::as_str), Some("taa4x"));
    run(&["--aa", "fxaa"])?;
    assert_eq!(fs::read_to_string(&file)?, original);
    assert_eq!(view.get("light_gizmos"), Some(&genos_json::bool(false)));
    run(&["--scene", "room"])?;
    assert_eq!(fs::read_to_string(&file)?, original);
    run(&["--drive", r#"{"do":"camera","target":[1,2,3],"distance":4}"#])?;
    assert_eq!(fs::read_to_string(&file)?, original);
    run(&["--default-scene", "room"])?;
    assert_eq!(fs::read_to_string(&file)?, original);
    Ok(())
}
