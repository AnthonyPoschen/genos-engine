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
