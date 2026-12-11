//! Cocoa smoke. There is no libtest harness, so `main` is the process main thread.
//!
//! A `#[test]` in the library runs on a worker. Sync-dispatching that worker
//! onto the main queue deadlocks, because libtest's main is blocked joining it.
//!
//! A watchdog thread stops the process when the smoke does not finish in
//! `WATCHDOG`. It prints the stage that did not finish, so a hang on CI fails
//! with a log instead of a cancelled job.

use std::sync::{mpsc, Mutex};
use std::time::Duration;

const WATCHDOG: Duration = Duration::from_secs(120);

static STAGE: Mutex<&str> = Mutex::new("start");

fn stage(name: &'static str) {
    eprintln!("cocoa smoke: {name}");
    if let Ok(mut current) = STAGE.lock() {
        *current = name;
    }
}

/// Returns the sender that keeps the watchdog armed. Dropping it disarms it.
fn start_watchdog() -> mpsc::Sender<()> {
    let (armed, wait) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        if wait.recv_timeout(WATCHDOG) != Err(mpsc::RecvTimeoutError::Timeout) {
            return;
        }
        let current = STAGE.lock().map_or("unknown", |current| *current);
        eprintln!(
            "cocoa smoke: watchdog: stage `{current}` did not finish in {} s",
            WATCHDOG.as_secs()
        );
        std::process::exit(101);
    });
    armed
}

#[cfg_attr(
    not(target_os = "macos"),
    expect(
        clippy::unnecessary_wraps,
        reason = "the macOS path returns the window error"
    )
)]
fn main() -> Result<(), String> {
    // The libtest list protocol (cargo-nextest asks for it): this binary is one
    // test, `cocoa_smoke`, and it is not ignored.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--list") {
        if !args.iter().any(|arg| arg == "--ignored") {
            println!("cocoa_smoke: test");
        }
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--ignored") {
        return Ok(());
    }
    let _armed = start_watchdog();
    stage("smoke start");
    #[cfg(target_os = "macos")]
    open_cocoa()?;
    #[cfg(not(target_os = "macos"))]
    println!("cocoa smoke skipped: not macOS");
    Ok(())
}

#[cfg(target_os = "macos")]
fn open_cocoa() -> Result<(), String> {
    use genos_window::{Window, WindowMode};

    unsafe extern "C" {
        fn pthread_main_np() -> i32;
    }

    // SAFETY: `pthread_main_np` is the libSystem main-thread check. A non-zero
    // result is the process main thread, which this binary is.
    if unsafe { pthread_main_np() } == 0 {
        return Err("cocoa smoke is not the process main thread".into());
    }
    stage("open window");
    let mut window = Window::open(320, 200).map_err(|err| format!("cocoa window: {err}"))?;
    stage("first pump");
    let frame = window.pump();
    if frame.width < 200 {
        return Err(format!("client width {}", frame.width));
    }
    if frame.height < 100 {
        return Err(format!("client height {}", frame.height));
    }
    if window.display.is_null() {
        return Err("CAMetalLayer".into());
    }
    if window.display != window.surface {
        return Err("display and surface differ".into());
    }
    stage("fullscreen");
    window
        .set_mode(WindowMode::Fullscreen)
        .map_err(|err| format!("fullscreen: {err}"))?;
    let fullscreen = window.pump();
    if fullscreen.mode != WindowMode::Fullscreen {
        return Err("fullscreen was not accepted".into());
    }
    stage("windowed");
    window
        .set_mode(WindowMode::Windowed)
        .map_err(|err| format!("windowed: {err}"))?;
    let windowed = window.pump();
    if windowed.mode != WindowMode::Windowed {
        return Err("windowed was not accepted".into());
    }
    stage("lock cursor");
    window
        .lock_cursor()
        .map_err(|err| format!("capture: {err}"))?;
    let locked = window.pump();
    if !locked.pointer_locked {
        return Err("pointer was not captured".into());
    }
    stage("unlock cursor");
    window
        .unlock_cursor()
        .map_err(|err| format!("release: {err}"))?;
    let free = window.pump();
    if free.pointer_locked {
        return Err("pointer stayed captured".into());
    }
    stage("set title");
    window.set_title("Genos smoke");
    stage("close window");
    drop(window);
    println!("cocoa smoke ok");
    Ok(())
}
