use super::{
    at_revision, current, project, read, resize, revision, select, size, text, Client, Sandbox,
    SCENE,
};
use genos_json::{self as json, Value};
use std::fs;
use std::path::Path;

fn connect(sandbox: &Sandbox, root: &Path) -> (Client, String) {
    let mut client = sandbox.serve(root);
    client.initialize();
    let token = select(&mut client, root);
    (client, token)
}

fn context(client: &mut Client) -> Value {
    client.call("editor.context", json::object([])).unwrap()
}

fn spawn(token: &str, expected: i64, size: i64) -> Value {
    json::object([
        ("selection_id", json::string(token)),
        ("expected_revision", json::int(expected)),
        ("kind", json::string("solid")),
        ("size", json::int(size)),
    ])
}

fn sizes(scene: &Value) -> Vec<i64> {
    scene
        .get("solids")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|solid| solid.get("size").unwrap().as_i64().unwrap())
        .collect()
}

#[test]
fn only_one_concurrent_spawn_commits_and_it_survives_a_crash_exactly_once() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "main", 3);
    let file = root.join(SCENE);
    let original = fs::read(&file).unwrap();
    let backend = sandbox.backend(&root);
    let (mut a, first) = connect(&sandbox, &root);
    let (mut b, second) = connect(&sandbox, &root);
    let scene = read(&mut a);
    let view = context(&mut b);
    let base = revision(&scene);
    assert_eq!(revision(&view), base);
    assert_eq!(text(&scene, "client"), text(&current(&mut a), "client"));
    assert_eq!(text(&view, "client"), text(&current(&mut b), "client"));
    assert_ne!(text(&scene, "client"), text(&view, "client"));

    let left = a.send_tool("spawn_object", spawn(&first, base, 11));
    let right = b.send_tool("spawn_object", spawn(&second, base, 22));
    let left = a.tool_reply(left);
    let right = b.tool_reply(right);
    backend.crash();
    a.disconnect();
    b.disconnect();
    assert_ne!(left.is_ok(), right.is_ok(), "{left:?}, {right:?}");
    let (accepted, stale, winner, loser, added) = if let Ok(edit) = left {
        (edit, right.unwrap_err(), scene, view, 11)
    } else {
        (right.unwrap(), left.unwrap_err(), view, scene, 22)
    };
    let expected = [3, i64::from(added)];
    let committed = revision(&accepted);
    assert_eq!(committed, base + 1);
    assert_eq!(text(&accepted, "client"), text(&winner, "client"));
    let stale = json::parse(&stale).unwrap();
    assert_eq!(revision(&stale), committed);
    assert_eq!(text(&stale, "client"), text(&loser, "client"));
    let changed = stale.get("changed_targets").unwrap().as_array().unwrap();
    assert_eq!(changed, [json::string(text(&accepted, "handle"))]);
    assert_eq!(fs::read(&file).unwrap(), original);

    let (mut reopened, token) = connect(&sandbox, &root);
    let recovered = read(&mut reopened);
    assert_eq!(revision(&recovered), committed);
    assert_eq!(sizes(&recovered), expected);
    assert_eq!(context(&mut reopened).get("dirty"), Some(&json::bool(true)));
    reopened
        .call("scene.save", at_revision(&token, base))
        .unwrap_err();
    assert_eq!(fs::read(&file).unwrap(), original);
    let saved = reopened
        .call("scene.save", at_revision(&token, committed))
        .unwrap();
    assert_eq!(revision(&saved), committed);
    assert_eq!(saved.get("dirty"), Some(&json::bool(false)));
    let entry = genos_scene_lib::parse_path(&file).unwrap();
    assert_eq!(entry.saved.solids.len(), 2);
    assert!((f64::from(entry.saved.solids[1].size) - f64::from(added)).abs() < f64::EPSILON);
    reopened.disconnect();
    sandbox.stop(&root).unwrap();

    let (mut clean, _) = connect(&sandbox, &root);
    let scene = read(&mut clean);
    assert_eq!(sizes(&scene), expected);
    assert_eq!(revision(&scene), committed);
    clean.disconnect();
    sandbox.stop(&root).unwrap();
}

#[test]
fn external_change_blocks_replay_and_preserves_both_versions() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "main", 3);
    let file = root.join(SCENE);
    let original = fs::read(&file).unwrap();
    let backend = sandbox.backend(&root);
    let (mut editor, token) = connect(&sandbox, &root);
    let base = revision(&read(&mut editor));
    let edit = editor.call("set_object", resize(&token, base, 21)).unwrap();
    backend.crash();
    editor.disconnect();

    project(&sandbox, "main", 7);
    let external = fs::read(&file).unwrap();
    let mut blocked = sandbox.serve(&root);
    blocked.initialize();
    let status = current(&mut blocked);
    let error = text(&status, "error");
    let log = error.split_once("; see ").expect("backend log path").1;
    let reason = fs::read_to_string(log).unwrap();
    assert!(reason.contains("conflict"), "{reason}");
    assert_eq!(fs::read(&file).unwrap(), external);
    blocked.disconnect();

    fs::write(&file, original).unwrap();
    let (mut recovered, token) = connect(&sandbox, &root);
    assert_eq!(size(&mut recovered), 21);
    recovered
        .call("scene.save", at_revision(&token, revision(&edit)))
        .unwrap();
    recovered.disconnect();
    sandbox.stop(&root).unwrap();
}

#[test]
fn undo_keeps_another_clients_independent_edit_and_rejects_overlapping_changes() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "main", 3);
    let (mut a, first) = connect(&sandbox, &root);
    let (mut b, second) = connect(&sandbox, &root);
    let base = revision(&read(&mut a));
    let changed = a.call("set_object", resize(&first, base, 8)).unwrap();
    let raise = json::object([
        ("selection_id", json::string(&second)),
        ("expected_revision", json::int(revision(&changed))),
        ("handle", json::string("solid:1")),
        ("height", json::int(11)),
    ]);
    let raised = b.call("set_object", raise).unwrap();
    a.call("scene.undo", at_revision(&first, revision(&changed)))
        .unwrap_err();
    let undone = a
        .call("scene.undo", at_revision(&first, revision(&raised)))
        .unwrap();
    assert_eq!(revision(&undone), revision(&raised) + 1);
    assert_eq!(text(&undone, "client"), text(&current(&mut a), "client"));
    let scene = read(&mut b);
    assert_eq!(sizes(&scene), [3]);
    let solid = &scene.get("solids").unwrap().as_array().unwrap()[0];
    assert_eq!(solid.get("height").unwrap().as_i64(), Some(11));
    a.call("scene.undo", at_revision(&first, revision(&undone)))
        .unwrap_err();

    let earlier = a
        .call("set_object", resize(&first, revision(&undone), 19))
        .unwrap();
    let later = b
        .call("set_object", resize(&second, revision(&earlier), 23))
        .unwrap();
    let conflict = a
        .call("scene.undo", at_revision(&first, revision(&later)))
        .unwrap_err();
    assert!(conflict.contains("solid:1"), "{conflict}");
    let shared = read(&mut a);
    assert_eq!(sizes(&shared), [23]);
    assert_eq!(revision(&shared), revision(&later));
    b.call("scene.save", at_revision(&second, revision(&later)))
        .unwrap();
    a.disconnect();
    b.disconnect();
    sandbox.stop(&root).unwrap();
}

#[test]
fn views_are_private_and_background_edits_reach_the_same_document() {
    const OTHER: &str = "assets/scenes/river.scene";
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "main", 3);
    let river = fs::read_to_string(root.join(SCENE))
        .unwrap()
        .replace("name yard", "name river");
    fs::write(root.join(OTHER), &river).unwrap();
    let (mut a, first) = connect(&sandbox, &root);
    let (mut b, second) = connect(&sandbox, &root);
    let before = context(&mut b);
    let base = revision(&before);
    let camera = json::object([
        ("selection_id", json::string(&first)),
        (
            "position",
            json::array(vec![json::int(5), json::int(2), json::int(9)]),
        ),
    ]);
    a.call("set_camera", camera).unwrap();
    let selection = json::object([
        ("selection_id", json::string(&first)),
        ("handle", json::string("solid:1")),
    ]);
    a.call("editor.select", selection).unwrap();
    let view = context(&mut a);
    let eye = view
        .get("camera")
        .unwrap()
        .get("position")
        .unwrap()
        .as_array()
        .unwrap();
    assert_eq!(
        eye.iter().map(|v| v.as_i64().unwrap()).collect::<Vec<_>>(),
        [5, 2, 9]
    );
    assert_eq!(text(&view, "selection"), "solid:1");
    assert_ne!(text(&view, "capture_dir"), text(&before, "capture_dir"));
    assert_eq!(revision(&view), base);
    let observer = read(&mut b);
    assert_eq!(
        observer.get("camera").unwrap(),
        before.get("camera").unwrap()
    );
    assert_eq!(observer.get("selection"), Some(&Value::Null));

    let open = json::object([
        ("selection_id", json::string(&first)),
        ("path", json::string(OTHER)),
    ]);
    a.call("scene.open", open).unwrap();
    let active = context(&mut a);
    assert_eq!(text(&active, "scene"), "river");
    assert_eq!(text(&context(&mut b), "scene"), "yard");
    let background = json::object([
        ("scene", json::string(SCENE)),
        ("selection_id", json::string(&first)),
        ("expected_revision", json::int(base)),
        ("handle", json::string("solid:1")),
        ("size", json::int(13)),
    ]);
    let edit = a.call("set_object", background).unwrap();
    assert_eq!(size(&mut b), 13);
    let yard = a
        .call("read_scene", json::object([("scene", json::string(SCENE))]))
        .unwrap();
    assert_eq!(sizes(&yard), [13]);
    assert_eq!(revision(&yard), revision(&edit));
    assert_eq!(size(&mut a), 3);
    assert_eq!(revision(&context(&mut a)), revision(&active));
    b.call("scene.save", at_revision(&second, revision(&edit)))
        .unwrap();
    assert_eq!(fs::read_to_string(root.join(OTHER)).unwrap(), river);
    a.disconnect();
    b.disconnect();
    sandbox.stop(&root).unwrap();
}

#[test]
fn a_private_preview_expires_when_another_client_commits() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "main", 3);
    let (mut a, first) = connect(&sandbox, &root);
    let (mut b, second) = connect(&sandbox, &root);
    let base = revision(&read(&mut b));
    let patch = json::object([
        ("selection_id", json::string(&first)),
        ("handle", json::string("solid:1")),
        ("size", json::int(16)),
    ]);
    let preview = a.call("editor.preview", patch).unwrap();
    assert_eq!(sizes(&preview), [16]);
    assert_eq!(preview.get("dirty"), Some(&json::bool(false)));
    assert_eq!(revision(&preview), base);
    assert_eq!(size(&mut a), 16);
    assert_eq!(size(&mut b), 3);

    let edit = b.call("set_object", resize(&second, base, 9)).unwrap();
    let updated = read(&mut a);
    assert_eq!(updated.get("preview"), Some(&json::bool(false)));
    assert_eq!(sizes(&updated), [9]);
    a.call("scene.save", at_revision(&first, revision(&edit)))
        .unwrap();
    a.disconnect();
    b.disconnect();
    sandbox.stop(&root).unwrap();
}

#[test]
fn reselecting_preserves_authorship_and_undo_keeps_a_later_spawn_addressable() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "main", 3);
    let (mut a, first) = connect(&sandbox, &root);
    let (mut b, second) = connect(&sandbox, &root);
    let base = revision(&read(&mut a));
    let mine = a.call("spawn_object", spawn(&first, base, 8)).unwrap();
    let theirs = b
        .call("spawn_object", spawn(&second, revision(&mine), 11))
        .unwrap();
    let fresh = select(&mut a, &root);
    assert_ne!(first, fresh);
    let undone = a
        .call("scene.undo", at_revision(&fresh, revision(&theirs)))
        .unwrap();
    assert_eq!(text(&undone, "client"), text(&mine, "client"));
    let saved = b
        .call("scene.save", at_revision(&second, revision(&undone)))
        .unwrap();
    a.disconnect();
    b.disconnect();
    sandbox.stop(&root).unwrap();

    let (mut again, token) = connect(&sandbox, &root);
    let scene = read(&mut again);
    assert_eq!(sizes(&scene), [3, 11]);
    let rows = scene.get("solids").unwrap().as_array().unwrap();
    assert_eq!(text(&rows[1], "handle"), text(&theirs, "handle"));
    let changed = again
        .call(
            "set_object",
            json::object([
                ("expected_revision", json::int(revision(&saved))),
                ("selection_id", json::string(&token)),
                ("handle", json::string(text(&theirs, "handle"))),
                ("size", json::int(14)),
            ]),
        )
        .unwrap();
    assert_eq!(sizes(&read(&mut again)), [3, 14]);
    again
        .call("scene.save", at_revision(&token, revision(&changed)))
        .unwrap();
    again.disconnect();
    sandbox.stop(&root).unwrap();
}

#[test]
fn a_new_client_sees_external_updates_to_clean_background_scenes() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "main", 3);
    let file = root.join("background.scene");
    let initial = fs::read_to_string(root.join(SCENE)).unwrap();
    fs::write(&file, &initial).unwrap();
    let args = json::object([("scene", json::string("background.scene"))]);
    let (mut first, _) = connect(&sandbox, &root);
    assert_eq!(sizes(&first.call("read_scene", args.clone()).unwrap()), [3]);
    first.disconnect();
    sandbox.wait_for_disconnect(&root);
    fs::write(&file, initial.replace(" 3 4", " 8 4")).unwrap();
    let (mut second, _) = connect(&sandbox, &root);
    let updated = second.call("read_scene", args).unwrap();
    second.disconnect();
    sandbox.stop(&root).unwrap();
    assert_eq!(sizes(&updated), [8]);
}
