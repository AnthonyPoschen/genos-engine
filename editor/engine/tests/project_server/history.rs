use super::{
    at_revision, connect, field, project, read, resize, revision, select, size, text, Client,
    Sandbox, SCENE,
};
use genos_json::{self as json, Value};
use std::fs;

fn history(client: &mut Client) -> Value {
    client.call("project.history", json::object([])).unwrap()
}

fn update(client: &mut Client, token: &str, patch: Value) -> Result<Value, String> {
    client.call(
        "project.history",
        json::object([("selection_id", json::string(token)), ("patch", patch)]),
    )
}

fn receipt(client: &mut Client, edit: &Value) -> Value {
    let query = json::object([("request_id", json::string(text(edit, "request_id")))]);
    client.call("scene.request_status", query).unwrap()
}

#[test]
fn history_reads_need_no_selection_and_invalid_patches_leave_all_limits_intact() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "history", 3);
    let mut client = sandbox.serve(&root);
    client.initialize();
    let catalog = client.tools();
    let tool = field(&catalog, "tools")
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| text(tool, "name") == "project.history")
        .expect("project.history is discoverable");
    let schema = field(tool, "inputSchema.properties");
    assert_eq!(text(field(schema, "selection_id"), "type"), "string");
    let limits = field(schema, "patch.properties");
    let defaults = history(&mut client);
    let settings = field(&defaults, "settings");
    let patch = || json::object([("undo_limit", json::int(5))]);
    let stale = select(&mut client, &root);
    let token = select(&mut client, &root);
    let missing = json::object([("patch", patch())]);
    for error in [
        client.call("project.history", missing).unwrap_err(),
        update(&mut client, &stale, patch()).unwrap_err(),
    ] {
        assert!(error.contains("selection_id"), "{error}");
    }
    for (key, default, max) in [
        ("undo_limit", 200, 10_000),
        ("history_mib", 32, 512),
        ("receipt_limit", 4096, 65_536),
        ("activity_minutes", 60, 1440),
        ("disconnected_minutes", 30, 1440),
        ("idle_minutes", 10, 1440),
    ] {
        assert_eq!(field(settings, key), &json::int(default));
        let property = field(limits, key);
        assert_eq!(text(property, "type"), "integer");
        assert_eq!(field(property, "minimum"), &json::int(1));
        assert_eq!(field(property, "maximum"), &json::int(max));
        for value in [0, max + 1] {
            let invalid = json::object([(key, json::int(value))]);
            update(&mut client, &token, invalid).unwrap_err();
        }
    }
    for invalid in [
        json::object([]),
        json::object([("undo_limit", json::int(2)), ("typo", json::int(7))]),
        json::object([("undo_limit", json::float(1.5))]),
    ] {
        update(&mut client, &token, invalid).unwrap_err();
    }

    let manifest = root.join(".genos/project.toml");
    let original = fs::read(&manifest).unwrap();
    fs::copy(root.join(SCENE), root.join("other.scene")).unwrap();
    fs::write(&manifest, "scene = \"other.scene\"\n").unwrap();
    let error = update(&mut client, &token, patch()).unwrap_err();
    assert!(error.contains("Select the worktree again"), "{error}");
    fs::write(&manifest, original).unwrap();
    assert_eq!(history(&mut client), defaults);
    client.disconnect();
    sandbox.stop(&root).unwrap();
}

fn assert_recovery_status(status: &Value, document: &Value) {
    // Protocol 3 supervisors compare these rows verbatim during a live upgrade.
    let restored = field(status, "documents")
        .as_array()
        .unwrap()
        .iter()
        .find(|row| text(row, "scene") == "yard")
        .unwrap();
    let identity = ["scene", "path", "revision", "saved_revision", "dirty"];
    assert_eq!(
        restored,
        &json::object(identity.map(|key| (key, field(document, key).clone())))
    );
}

#[test]
fn history_limits_trim_undo_and_receipts_independently_and_survive_restart() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "history", 3);
    let (mut editor, token) = connect(&sandbox, &root);
    let (mut observer, other) = connect(&sandbox, &root);
    let river = fs::read_to_string(root.join(SCENE))
        .unwrap()
        .replace("name yard", "name river");
    fs::write(root.join("river.scene"), river).unwrap();
    let background = json::object([("scene", json::string("river.scene"))]);
    observer.call("read_scene", background).unwrap();
    let base = revision(&read(&mut editor));
    let first = editor.call("set_object", resize(&token, base, 4)).unwrap();
    let second = editor
        .call("set_object", resize(&token, base + 1, 5))
        .unwrap();
    let third = editor
        .call("set_object", resize(&token, base + 2, 6))
        .unwrap();
    let latest = revision(&third);
    let limits = json::object([
        ("undo_limit", json::int(1)),
        ("receipt_limit", json::int(2)),
    ]);
    let result = update(&mut observer, &other, limits).unwrap();
    let documents = field(&result, "documents").as_array().unwrap();
    assert!(documents.iter().any(|row| text(row, "scene") == "river"));
    let document = documents
        .iter()
        .find(|row| text(row, "scene") == "yard")
        .unwrap();
    assert_eq!(
        std::path::Path::new(text(document, "path")),
        root.join(SCENE)
    );
    assert_eq!(revision(document), latest);
    assert_eq!(field(document, "dirty"), &json::bool(true));
    assert_eq!(field(document, "undo_count"), &json::int(1));
    assert_eq!(field(document, "oldest_revision"), &json::int(latest));
    assert!(field(document, "history_bytes").as_i64().unwrap() > 0);
    assert_eq!(field(document, "receipt_count"), &json::int(2));
    assert_recovery_status(&sandbox.status(&root), document);
    assert_eq!(text(&receipt(&mut editor, &first), "outcome"), "unknown");
    assert_eq!(revision(&receipt(&mut editor, &second)), base + 2);
    let summary = observer
        .call("project.history", json::object([("limit", json::int(0))]))
        .unwrap();
    assert_eq!(field(&summary, "activity_count"), &json::int(3));
    assert_eq!(field(&summary, "activity"), &json::array(vec![]));
    let page = observer
        .call(
            "project.history",
            json::object([("offset", json::int(1)), ("limit", json::int(1))]),
        )
        .unwrap();
    let entries = field(&page, "activity").as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(revision(&entries[0]), base + 2);
    let activity = &field(&result, "activity").as_array().unwrap()[0];
    assert_eq!(revision(activity), latest);
    assert_eq!(text(activity, "scene"), "yard");
    assert_eq!(text(activity, "action"), "edit");
    assert_eq!(text(activity, "client"), text(&third, "client"));
    assert_eq!(text(activity, "target"), "solid:1");
    assert_eq!(field(activity, "connected"), &json::bool(true));

    let undo = editor
        .call("scene.undo", at_revision(&token, latest))
        .unwrap();
    assert_eq!(size(&mut observer), 5);
    let error = editor
        .call("scene.undo", at_revision(&token, revision(&undo)))
        .unwrap_err();
    assert!(error.contains("no edit"), "{error}");
    editor.disconnect();
    sandbox.wait_for_status(&root, |s| s.get("clients") == Some(&json::int(1)));
    let disconnected = history(&mut observer);
    let last = &field(&disconnected, "activity").as_array().unwrap()[0];
    assert_eq!(revision(last), revision(&undo));
    assert_eq!(text(last, "action"), "undo");
    assert_eq!(text(last, "client"), text(&third, "client"));
    assert_eq!(field(last, "connected"), &json::bool(false));
    observer
        .call("scene.save", at_revision(&other, revision(&undo)))
        .unwrap();
    observer.disconnect();
    sandbox.stop(&root).unwrap();

    let (mut reader, _) = connect(&sandbox, &root);
    let restored = history(&mut reader);
    assert_eq!(field(&restored, "settings.undo_limit"), &json::int(1));
    assert_eq!(field(&restored, "settings.receipt_limit"), &json::int(2));
    assert_eq!(field(&restored, "settings.history_mib"), &json::int(32));
    assert_eq!(revision(&read(&mut reader)), revision(&undo));
    let recent = &field(&restored, "activity").as_array().unwrap()[0];
    assert_eq!(revision(recent), revision(&undo));
    assert_eq!(field(recent, "connected"), &json::bool(false));
    assert_eq!(text(&receipt(&mut reader, &second), "outcome"), "unknown");
    assert_eq!(revision(&receipt(&mut reader, &third)), latest);
    reader.disconnect();
    sandbox.stop(&root).unwrap();
}
