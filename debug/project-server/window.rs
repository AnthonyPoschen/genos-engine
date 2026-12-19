//! Exercise the real launcher with the display available only to the author.
use super::{
    at_revision, captures, connect, context, process, project, resize, revision, text, Sandbox,
};
use genos_json as json;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn ask_registration_requires_selection_and_belongs_to_the_connection() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "ask", 2);
    let (mut a, selection) = connect(&sandbox, &root);
    let (mut b, other) = connect(&sandbox, &root);
    let register = |selection: &str| {
        json::object([
            ("selection_id", json::string(selection)),
            ("register", json::string("author's assistant")),
        ])
    };
    a.call("editor.context", register(&other)).unwrap_err();
    let registered = a.call("editor.context", register(&selection)).unwrap();
    let agent = text(&registered, "agent");
    let poll = |selection: &str| {
        json::object([
            ("selection_id", json::string(selection)),
            ("agent", json::string(agent)),
        ])
    };
    b.call("editor.context", poll(&other)).unwrap_err();
    a.call("editor.context", poll(&selection)).unwrap();
    assert_eq!(
        sandbox.status(&root).get("ask_listeners"),
        Some(&json::int(1))
    );
    a.disconnect();
    sandbox.wait_for_status(&root, |s| s.get("ask_listeners") == Some(&json::int(0)));
    assert_eq!(
        context(&mut b).get("requests"),
        Some(&json::array(Vec::new()))
    );
    b.disconnect();
    sandbox.stop(&root).unwrap();
}

struct Display(Child);
impl Drop for Display {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "requires Weston and Vulkan with Wayland presentation support"]
fn close_edit_capture_and_reopen_in_same_worker() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "native", 2);
    let (mut client, token) = connect(&sandbox, &root);
    let initial = context(&mut client);
    captures::capture(&mut client, &initial, "before-window");
    let before = sandbox.status(&root);
    let mut display = Display(
        Command::new("weston")
            .env_clear()
            .env("XDG_RUNTIME_DIR", &sandbox.dir)
            .args([
                "--backend=headless",
                "--socket=private",
                "--idle-time=0",
                "--no-config",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let start = Instant::now();
    while !sandbox.dir.join("private").exists() {
        assert!(display.0.try_wait().unwrap().is_none());
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::park_timeout(Duration::from_millis(25));
    }
    let open = || {
        process::run(
            sandbox
                .command(&root)
                .env("WAYLAND_DISPLAY", "private")
                .args(["editor", "--size", "640x360"]),
        )
        .unwrap();
        let state = sandbox.status(&root);
        assert_eq!(state.get("window_open"), Some(&json::bool(true)));
        assert_eq!(state.get("clients"), Some(&json::int(2)));
        assert_eq!(state.get("instance"), before.get("instance"));
        state
    };
    let close = || {
        process::run(sandbox.command(&root).args(["editor", "--close"])).unwrap();
        let state = sandbox.status(&root);
        assert_eq!(state.get("window_open"), Some(&json::bool(false)));
        assert_eq!(state.get("clients"), Some(&json::int(1)));
        state
    };
    let first = open();
    let closed = close();
    std::thread::park_timeout(Duration::from_millis(200));
    assert_eq!(
        closed.get("frame_count"),
        sandbox.status(&root).get("frame_count")
    );
    client
        .call("set_object", resize(&token, revision(&initial), 3))
        .unwrap();
    let changed = context(&mut client);
    captures::capture(&mut client, &changed, "after-window");
    let reopened = open();
    assert_eq!(first.get("author_camera"), reopened.get("author_camera"));
    assert_eq!(revision(&context(&mut client)), revision(&initial) + 1);
    close();
    client
        .call("scene.save", at_revision(&token, revision(&changed)))
        .unwrap();
    client.disconnect();
    sandbox.stop(&root).unwrap();
}
