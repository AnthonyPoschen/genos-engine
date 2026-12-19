use super::{
    at_revision, connect, context, current, project, read, resize, revision, select, size, sizes,
    spawn, text, Sandbox, SCENE,
};
use genos_json::{self as json, Value};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;

fn use_candidate(sandbox: &mut Sandbox, change: Option<(&str, &str)>) {
    let mut artifact = fs::read(env!("CARGO_BIN_EXE_genos-engine")).unwrap();
    if let Some((original, replacement)) = change {
        assert_eq!(original.len(), replacement.len());
        let mut rest = artifact.as_mut_slice();
        let mut changed = false;
        while let Some(start) = rest
            .windows(original.len())
            .position(|bytes| bytes == original.as_bytes())
        {
            let (found, tail) = rest[start..].split_at_mut(original.len());
            found.copy_from_slice(replacement.as_bytes());
            changed = true;
            rest = tail;
        }
        assert!(changed, "missing {original:?} in the candidate executable");
    } else {
        artifact.extend_from_slice(b"build B");
    }
    sandbox.executable = sandbox.dir.join("candidate");
    let next = sandbox.dir.join("next");
    fs::write(&next, artifact).unwrap();
    fs::set_permissions(&next, fs::Permissions::from_mode(0o700)).unwrap();
    fs::rename(&next, &sandbox.executable).unwrap();
}

fn read_description(catalog: &Value) -> &str {
    let tools = catalog.get("tools").unwrap().as_array().unwrap();
    let read = tools
        .iter()
        .find(|row| text(row, "name") == "read_scene")
        .unwrap();
    text(read, "description")
}

fn assert_restart(before: &Value, after: &Value) {
    assert_eq!(after.get("writer"), Some(&json::bool(true)));
    assert_eq!(
        text(after, "running_build"),
        text(before, "requested_build")
    );
    assert_eq!(after.get("pending_build"), Some(&Value::Null));
    assert_eq!(after.get("last_error"), Some(&Value::Null));
    assert_eq!(after.get("pid"), before.get("pid"));
    assert_ne!(after.get("worker_pid"), before.get("worker_pid"));
    assert_ne!(text(after, "instance"), text(before, "instance"));
}

fn assert_upgrade(before: &Value, after: &Value) {
    assert_ne!(
        text(before, "running_build"),
        text(before, "requested_build")
    );
    assert_restart(before, after);
}

#[test]
fn confirmed_upgrade_keeps_both_agents_private_views_unsaved_edits_and_undo() {
    let mut sandbox = Sandbox::new();
    let root = project(&sandbox, "main", 3);
    let original = fs::read(root.join(SCENE)).unwrap();
    let _backend = sandbox.backend(&root);
    let (mut author, token) = connect(&sandbox, &root);
    let mut observer = sandbox.serve(&root);
    let init = observer.initialize();
    let tools = init.get("capabilities").unwrap().get("tools").unwrap();
    assert_eq!(tools.get("listChanged"), Some(&json::bool(true)));
    let other = select(&mut observer, &root);
    let catalog = author.tools();
    assert_eq!(observer.tools(), catalog);
    let base = revision(&read(&mut author));
    let edit = author
        .call("spawn_object", spawn(&token, base, 11))
        .unwrap();
    let request_id = text(&edit, "request_id");
    let handle = text(&edit, "handle");
    let selection = json::object([
        ("selection_id", json::string(&token)),
        ("handle", json::string(handle)),
    ]);
    author.call("editor.select", selection).unwrap();

    let description = read_description(&catalog);
    let replacement = "B".repeat(description.len());
    use_candidate(&mut sandbox, Some((description, &replacement)));
    let before = sandbox.status(&root);
    let refusal = sandbox.run(&root, &["restart"]).unwrap_err();
    for detail in ["2 client", "0 job", "--confirm"] {
        assert!(refusal.contains(detail), "{refusal}");
    }
    assert_eq!(
        text(&current(&mut author), "instance"),
        text(&before, "instance")
    );
    sandbox.run(&root, &["restart", "--confirm"]).unwrap();
    author.expect_tools_changed();
    observer.expect_tools_changed();
    let after = sandbox.status(&root);
    assert_upgrade(&before, &after);
    assert_eq!(after.get("clients"), Some(&json::int(2)));
    assert_eq!(after.get("jobs"), Some(&json::int(0)));
    assert_eq!(after.get("dirty"), Some(&json::bool(true)));
    let documents = after.get("documents").unwrap().as_array().unwrap();
    assert_eq!(revision(&documents[0]), base + 1);
    assert_ne!(
        text(&after, "catalog_digest"),
        text(&before, "catalog_digest")
    );
    for client in [&mut author, &mut observer] {
        let stale = current(client);
        assert_eq!(text(&stale, "instance"), text(&after, "instance"));
        assert_eq!(stale.get("reload_required"), Some(&json::bool(true)));
        assert_eq!(read_description(&client.tools()), replacement);
        assert_eq!(
            current(client).get("reload_required"),
            Some(&json::bool(false))
        );
    }
    let mut fresh = sandbox.serve(&root);
    fresh.initialize();
    assert_eq!(fresh.tools(), author.tools());
    assert_eq!(sizes(&read(&mut fresh)), [3, 11]);
    fresh.disconnect();

    assert_eq!(text(&context(&mut author), "selection"), handle);
    let shared = read(&mut observer);
    assert_eq!(shared.get("selection"), Some(&Value::Null));
    assert_eq!(revision(&shared), base + 1);
    assert_eq!(sizes(&shared), [3, 11]);
    assert_eq!(fs::read(root.join(SCENE)).unwrap(), original);
    observer
        .call("scene.undo", at_revision(&other, base + 1))
        .unwrap_err();
    let undone = author
        .call("scene.undo", at_revision(&token, base + 1))
        .unwrap();
    assert_eq!(revision(&undone), base + 2);
    let query = json::object([("request_id", json::string(request_id))]);
    let receipt = author.call("scene.request_status", query).unwrap();
    assert_eq!(text(&receipt, "outcome"), "committed");
    assert_eq!(revision(&receipt), base + 1);
    assert_eq!(text(&receipt, "handle"), handle);
    let conflict = observer
        .call("spawn_object", spawn(&other, base + 1, 19))
        .unwrap_err();
    assert_eq!(revision(&json::parse(&conflict).unwrap()), base + 2);
    assert_eq!(sizes(&read(&mut observer)), [3]);
    observer
        .call("scene.save", at_revision(&other, base + 2))
        .unwrap();
    author.disconnect();
    observer.disconnect();
    sandbox.stop(&root).unwrap();
}

#[test]
fn attach_to_an_idle_owner_automatically_activates_the_rebuilt_engine() {
    let mut sandbox = Sandbox::new();
    let root = project(&sandbox, "main", 3);
    let _backend = sandbox.backend(&root);
    let (mut author, token) = connect(&sandbox, &root);
    let base = revision(&read(&mut author));
    author.call("set_object", resize(&token, base, 7)).unwrap();
    author.disconnect();
    sandbox.wait_for_disconnect(&root);
    use_candidate(&mut sandbox, None);
    let before = sandbox.status(&root);
    let (mut resumed, token) = connect(&sandbox, &root);
    let after = sandbox.status(&root);
    assert_upgrade(&before, &after);
    assert_eq!(
        text(&current(&mut resumed), "instance"),
        text(&after, "instance")
    );
    assert_eq!(size(&mut resumed), 7);
    resumed
        .call("scene.save", at_revision(&token, base + 1))
        .unwrap();
    resumed.disconnect();
    sandbox.stop(&root).unwrap();
}

#[test]
fn compatible_attach_uses_the_busy_owner_until_the_queued_restart() {
    let mut sandbox = Sandbox::new();
    let root = project(&sandbox, "main", 3);
    let _backend = sandbox.backend(&root);
    let (mut author, token) = connect(&sandbox, &root);
    let base = revision(&read(&mut author));
    use_candidate(&mut sandbox, None);
    let before = sandbox.status(&root);
    let mut second = sandbox.serve(&root);
    second.initialize();
    let attached = current(&mut second);
    assert_eq!(text(&attached, "instance"), text(&before, "instance"));
    assert_eq!(
        text(&attached, "pending_build"),
        text(&before, "requested_build")
    );
    sandbox.run(&root, &["restart", "--when-idle"]).unwrap();
    author.call("set_object", resize(&token, base, 17)).unwrap();
    author.disconnect();
    assert_eq!(size(&mut second), 17);
    assert_eq!(
        text(&current(&mut second), "instance"),
        text(&before, "instance")
    );
    second.disconnect();
    let after = sandbox.wait_for_status(&root, |s| s.get("instance") != before.get("instance"));
    assert_upgrade(&before, &after);
    let (mut resumed, token) = connect(&sandbox, &root);
    assert_eq!(size(&mut resumed), 17);
    resumed
        .call("scene.save", at_revision(&token, base + 1))
        .unwrap();
    resumed.disconnect();
    sandbox.stop(&root).unwrap();
}

#[test]
fn idle_restart_rejects_a_changed_artifact_at_the_pinned_path() {
    let mut sandbox = Sandbox::new();
    let root = project(&sandbox, "main", 3);
    let _backend = sandbox.backend(&root);
    let (client, _) = connect(&sandbox, &root);
    use_candidate(&mut sandbox, None);
    let before = sandbox.status(&root);
    sandbox.run(&root, &["restart", "--when-idle"]).unwrap();
    let queued = sandbox.status(&root);
    assert_eq!(
        text(&queued, "pending_build"),
        text(&before, "requested_build")
    );
    fs::OpenOptions::new()
        .append(true)
        .open(&sandbox.executable)
        .unwrap()
        .write_all(b"build C")
        .unwrap();
    client.disconnect();
    let blocked = sandbox.wait_for_status(&root, |s| {
        s.get("last_error").and_then(Value::as_str).is_some()
    });
    assert!(
        text(&blocked, "last_error").contains("changed"),
        "{blocked:?}"
    );
    assert_eq!(text(&blocked, "instance"), text(&before, "instance"));
    assert_eq!(
        text(&blocked, "running_build"),
        text(&before, "running_build")
    );
    assert_ne!(
        text(&blocked, "requested_build"),
        text(&queued, "pending_build")
    );
    sandbox.run(&root, &["restart"]).unwrap();
    assert_upgrade(&blocked, &sandbox.status(&root));
    sandbox.stop(&root).unwrap();
}

#[test]
fn failures_during_checkpoint_recovery_or_activation_keep_the_original_writer_available() {
    let mut sandbox = Sandbox::new();
    let root = project(&sandbox, "main", 3);
    let original = fs::read(root.join(SCENE)).unwrap();
    let _backend = sandbox.backend(&root);
    let (mut author, token) = connect(&sandbox, &root);
    let (mut observer, _) = connect(&sandbox, &root);
    let base = revision(&read(&mut author));
    author
        .call("spawn_object", spawn(&token, base, 11))
        .unwrap();
    let before = sandbox.status(&root);
    let catalog = observer.tools();
    let mut check_failure = |sandbox: &Sandbox, failure: &str, error: &str| {
        assert!(error.contains(failure), "{error}");
        let failed = sandbox.status(&root);
        assert!(text(&failed, "last_error").contains(failure), "{failed:?}");
        assert_eq!(failed.get("writer"), Some(&json::bool(true)));
        assert_eq!(failed.get("worker_pid"), before.get("worker_pid"));
        assert_eq!(text(&failed, "instance"), text(&before, "instance"));
        assert_eq!(
            text(&failed, "running_build"),
            text(&before, "running_build")
        );
        assert_eq!(failed.get("clients"), Some(&json::int(2)));
        assert_eq!(observer.tools(), catalog);
        assert_eq!(sizes(&read(&mut observer)), [3, 11]);
        assert_eq!(revision(&read(&mut author)), base + 1);
        assert_eq!(fs::read(root.join(SCENE)).unwrap(), original);
    };

    let initial = sandbox.executable.clone();
    use_candidate(&mut sandbox, None);
    let journal = root.join("genos-debug/project-server");
    let backup = sandbox.dir.join("journal");
    fs::rename(&journal, &backup).unwrap();
    fs::write(&journal, "not a directory").unwrap();
    let checkpoint = sandbox.run(&root, &["restart", "--confirm"]).unwrap_err();
    fs::remove_file(&journal).unwrap();
    fs::rename(&backup, &journal).unwrap();
    check_failure(&sandbox, "checkpoint", &checkpoint);

    use_candidate(&mut sandbox, Some(("base_sha256", "next_sha256")));
    let rejected = sandbox.run(&root, &["restart", "--confirm"]).unwrap_err();
    check_failure(&sandbox, "candidate rejected", &rejected);

    use_candidate(&mut sandbox, Some(("activate", "disabled")));
    let rollback = sandbox.run(&root, &["restart", "--confirm"]).unwrap_err();
    check_failure(&sandbox, "activation failed", &rollback);
    author
        .call("scene.undo", at_revision(&token, base + 1))
        .unwrap();
    assert_eq!(sizes(&read(&mut observer)), [3]);

    sandbox.executable = initial;
    let restarted = sandbox
        .run(&root, &["restart", "--confirm", "--json"])
        .unwrap();
    let after = json::parse(&restarted).unwrap();
    assert_restart(&before, &after);
    assert_eq!(
        text(&after, "running_build"),
        text(&before, "running_build")
    );
    assert_eq!(
        text(&current(&mut observer), "instance"),
        text(&after, "instance")
    );
    author
        .call("scene.save", at_revision(&token, base + 2))
        .unwrap();
    author.disconnect();
    observer.disconnect();
    sandbox.stop(&root).unwrap();
}
