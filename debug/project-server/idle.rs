//! Real stdio and supervisor processes. Use a short grace period and keep the
//! status trace separate from the temporary project's recovery journal.
use super::{at_revision, connect, project, read, revision, sizes, text, Sandbox, SCENE};
use genos_json::{self as json, Value};
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

#[test]
fn a_lost_reply_can_be_resolved_after_an_idle_checkpoint_without_repeating_the_edit() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "idle", 3);
    let original = fs::read(root.join(SCENE)).unwrap();
    let _backend = sandbox.backend_with_args(&root, &["--idle-seconds", "3"]);
    let (mut author, token) = connect(&sandbox, &root);
    let (mut observer, _) = connect(&sandbox, &root);
    let initial = sandbox.status(&root);
    assert_eq!(initial.get("idle_remaining_ms"), Some(&Value::Null));
    let before = read(&mut observer);
    let base = revision(&before);
    let landed = |scene: &Value| revision(scene) == base + 1 && sizes(scene) == [3, 11];
    // Negative control. A successful read alone must not count as an edit.
    assert!(!landed(&before));

    let spawn = |selection: &str, rev: i64| {
        json::object([
            ("kind", json::string("solid")),
            ("size", json::int(11)),
            ("selection_id", json::string(selection)),
            ("expected_revision", json::int(rev)),
            ("request_id", json::string("one-solid")),
        ])
    };
    // Ignore the author's reply. The observer independently checks the outcome.
    author.send_tool("spawn_object", spawn(&token, base));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !landed(&read(&mut observer)) {
        assert!(
            Instant::now() < deadline,
            "observer did not see the committed edit"
        );
        std::thread::park_timeout(Duration::from_millis(10));
    }
    drop(author);
    observer.disconnect();
    sandbox.wait_for_disconnect(&root);
    let grace = sandbox.status(&root);
    assert!(grace.get("idle_remaining_ms").unwrap().as_u64().unwrap() <= 3000);
    let (mut returning, _) = connect(&sandbox, &root);
    let attached = sandbox.status(&root);
    assert_eq!(text(&attached, "instance"), text(&initial, "instance"));
    assert_eq!(attached.get("idle_remaining_ms"), Some(&Value::Null));
    assert!(landed(&read(&mut returning)));
    returning.disconnect();
    // Polling status at the shutdown boundary must not reset the deadline
    // or expose a connection reset from the retiring listener.
    let await_exit =
        || sandbox.wait_for_status(&root, |s| s.get("running") == Some(&json::bool(false)));
    let stopped = std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(await_exit);
        }
        await_exit()
    });
    assert_eq!(fs::read(root.join(SCENE)).unwrap(), original);
    let (mut next, token) = connect(&sandbox, &root);
    let restarted = sandbox.status(&root);
    assert_ne!(text(&initial, "instance"), text(&restarted, "instance"));
    let receipt = next
        .call(
            "scene.request_status",
            json::object([("request_id", json::string("one-solid"))]),
        )
        .unwrap();
    assert_eq!(text(&receipt, "outcome"), "committed");
    assert_eq!(revision(&receipt), base + 1);
    let duplicate = next
        .call("spawn_object", spawn(&token, base + 1))
        .unwrap_err();
    assert_eq!(json::parse(&duplicate).unwrap(), receipt);
    assert!(landed(&read(&mut next)));
    next.call("scene.save", at_revision(&token, base + 1))
        .unwrap();
    next.disconnect();
    sandbox.stop(&root).unwrap();
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../genos-debug/project-server");
    fs::create_dir_all(&out).unwrap();
    let trace = json::object([
        ("initial", initial),
        ("grace", grace),
        ("reattached", attached),
        ("stopped", stopped),
        ("restarted", restarted),
        ("receipt", receipt),
    ]);
    fs::write(out.join("idle.json"), json::encode(&trace)).unwrap();
}
