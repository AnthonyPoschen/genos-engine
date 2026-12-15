//! Replay the native seat callbacks without moving the user's desktop focus.

#![cfg(target_os = "linux")]

use std::path::Path;
use std::process::Command;

#[test]
fn wayland_focus_replaces_held_keys() -> std::io::Result<()> {
    let out = Path::new(env!("OUT_DIR"));
    let replay = out.join("wayland-focus");
    let built = Command::new("cc")
        .arg("tests/wayland_focus.c")
        .arg("-I")
        .arg(out)
        .arg(out.join("libgenos_wayland.a"))
        .args(["-lwayland-client", "-lxkbcommon", "-o"])
        .arg(&replay)
        .status()?;
    assert!(built.success(), "failed to compile Wayland seat replay");
    assert!(Command::new(replay).status()?.success());
    Ok(())
}
