#![cfg(target_os = "linux")]
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "a failed fixture or protocol exchange aborts the test"
)]

#[path = "../../../debug/project-server/captures.rs"]
mod captures;
#[path = "project_server/edits.rs"]
mod edits;
#[path = "project_server/terrain.rs"]
mod terrain;
#[path = "project_server/history.rs"]
mod history;
#[path = "project_server/mesh.rs"]
mod mesh;
#[path = "../../../debug/project-server/idle.rs"]
mod idle;
#[path = "project_server/process.rs"]
mod process;
#[path = "project_server/upgrades.rs"]
mod upgrades;
#[path = "../../../debug/project-server/window.rs"]
mod window;

use genos_json::{self as json, Value};
use process::{Client, Sandbox};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

const SCENE: &str = "assets/scenes/main.scene";

fn project(sandbox: &Sandbox, name: &str, size: u32) -> PathBuf {
    let root = sandbox.dir.join(name);
    fs::create_dir_all(root.join(".genos")).unwrap();
    fs::create_dir_all(root.join("assets/scenes")).unwrap();
    fs::write(
        root.join(".genos/project.toml"),
        format!("scene = \"{SCENE}\"\n"),
    )
    .unwrap();
    let scene = format!(
        "name yard
kind stress
checkpoint open 0 1.7 8 look 0 1 0
check open mean 8
solid 1:1 2 0 0 0 {size} 4
"
    );
    fs::write(root.join(SCENE), scene).unwrap();
    root
}

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .env_clear()
        .current_dir(root)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn repository(sandbox: &Sandbox) -> PathBuf {
    let root = project(sandbox, "main", 3);
    git(&root, &["init", "-b", "main"]);
    git(&root, &["add", "."]);
    git(&root, &["commit", "-m", "yard"]);
    root
}

fn text<'a>(object: &'a Value, key: &str) -> &'a str {
    let value = object.get(key).and_then(Value::as_str).unwrap_or_default();
    assert!(!value.is_empty(), "{object:?} lacks {key}");
    value
}

fn path(root: &Path) -> Value {
    json::object([("path", json::string(root.to_str().unwrap()))])
}

fn current(client: &mut Client) -> Value {
    client.call("worktree.current", json::object([])).unwrap()
}

fn select(client: &mut Client, root: &Path) -> String {
    let result = client.call("worktree.select", path(root)).unwrap();
    assert_eq!(Path::new(text(&result, "root")), root);
    let context = client.call("editor.context", json::object([])).unwrap();
    assert_eq!(text(&context, "scene"), "yard");
    assert_eq!(Path::new(text(&context, "path")), root.join(SCENE));
    text(&result, "selection_id").to_owned()
}

fn read(client: &mut Client) -> Value {
    client.call("read_scene", json::object([])).unwrap()
}

fn revision(result: &Value) -> i64 {
    result
        .get("revision")
        .and_then(Value::as_i64)
        .expect("revision")
}

fn size(client: &mut Client) -> i64 {
    let scene = read(client);
    let solid = &scene.get("solids").unwrap().as_array().unwrap()[0];
    assert_eq!(text(solid, "handle"), "solid:1");
    solid.get("size").unwrap().as_i64().unwrap()
}

fn resize(token: &str, expected: i64, size: i64) -> Value {
    json::object([
        ("selection_id", json::string(token)),
        ("expected_revision", json::int(expected)),
        ("handle", json::string("solid:1")),
        ("size", json::int(size)),
    ])
}

fn at_revision(token: &str, expected: i64) -> Value {
    json::object([
        ("selection_id", json::string(token)),
        ("expected_revision", json::int(expected)),
    ])
}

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
fn two_cold_starts_share_one_backend_and_a_second_project_has_its_own_scene() {
    let sandbox = Sandbox::new();
    fs::create_dir_all(sandbox.dir.join("genos/mcp")).unwrap();
    let main = project(&sandbox, "main", 3);
    let other = project(&sandbox, "other", 29);
    let alias = sandbox.dir.join("alias");
    symlink(&main, &alias).unwrap();
    assert_eq!(
        sandbox.status(&main).get("running"),
        Some(&json::bool(false))
    );

    let mut first = sandbox.serve(&main);
    let mut second = sandbox.serve(&alias.join("assets"));
    first.initialize();
    second.initialize();
    let a = current(&mut first);
    let b = current(&mut second);
    assert_eq!(Path::new(text(&b, "root")), main);
    assert_eq!(text(&a, "instance"), text(&b, "instance"));
    assert_ne!(text(&a, "client"), text(&b, "client"));
    let status = sandbox.status(&main);
    assert_eq!(status.get("clients"), Some(&json::int(2)));
    assert_eq!(text(&status, "instance"), text(&a, "instance"));
    assert!(sandbox
        .run(&main, &["stop"])
        .unwrap_err()
        .contains("active clients"));
    first.disconnect();
    assert_eq!(size(&mut second), 3);
    assert_eq!(
        text(&current(&mut second), "instance"),
        text(&b, "instance")
    );

    let mut third = sandbox.serve(&other);
    third.initialize();
    assert_ne!(text(&current(&mut third), "instance"), text(&b, "instance"));
    assert_eq!(size(&mut third), 29);
    second.call("worktree.select", path(&other)).unwrap_err();
    assert_eq!(size(&mut second), 3);
    second.disconnect();
    third.disconnect();
    sandbox.stop(&main).unwrap();
    sandbox.stop(&other).unwrap();
}

#[test]
fn an_idle_clean_backend_reloads_a_scene_changed_on_disk() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "main", 3);
    let mut client = sandbox.serve(&root);
    client.initialize();
    let before = current(&mut client);
    assert_eq!(size(&mut client), 3);
    client.disconnect();
    sandbox.wait_for_disconnect(&root);
    project(&sandbox, "main", 19);
    let mut next = sandbox.serve(&root);
    next.initialize();
    assert_eq!(
        text(&current(&mut next), "instance"),
        text(&before, "instance")
    );
    assert_eq!(size(&mut next), 19);
    next.disconnect();
    sandbox.stop(&root).unwrap();
}

#[test]
fn save_then_switch_only_edits_the_selected_worktree() {
    let sandbox = Sandbox::new();
    let main = repository(&sandbox);
    git(&main, &["worktree", "add", "-b", "river", "../river"]);
    git(&main, &["worktree", "add", "--detach", "../detached"]);
    let original = fs::read(main.join(SCENE)).unwrap();

    let mut editor = sandbox.serve(&main);
    let mut observer = sandbox.serve(&main);
    editor.initialize();
    observer.initialize();
    let observer_token = select(&mut observer, &main);
    let mut token = select(&mut editor, &main);
    let base = revision(&read(&mut editor));
    editor
        .call("set_object", resize(&observer_token, base, 37))
        .unwrap_err();
    assert_eq!(size(&mut editor), 3);
    let listed = editor.call("worktree.list", json::object([])).unwrap();
    let worktrees = listed.get("worktrees").unwrap().as_array().unwrap();

    for (name, detached) in [("river", false), ("detached", true)] {
        let target = sandbox.dir.join(name);
        let row = worktrees
            .iter()
            .find(|row| Path::new(text(row, "root")) == target)
            .unwrap();
        assert_eq!(row.get("detached"), Some(&json::bool(detached)));
        assert_eq!(
            sandbox.status(&target).get("running"),
            Some(&json::bool(false))
        );
        let linked = select(&mut editor, &target);
        let initial = revision(&read(&mut editor));
        editor
            .call("set_object", resize(&token, initial, 37))
            .unwrap_err();
        assert_eq!(size(&mut editor), 3);
        let edited = editor
            .call("set_object", resize(&linked, initial, 37))
            .unwrap();
        assert_eq!(size(&mut editor), 37);
        assert_eq!(size(&mut observer), 3);
        editor
            .call("scene.save", at_revision(&token, revision(&edited)))
            .unwrap_err();
        assert_eq!(fs::read(target.join(SCENE)).unwrap(), original);

        let saving = editor.send_tool("scene.save", at_revision(&linked, revision(&edited)));
        let switching = editor.send_tool("worktree.select", path(&main));
        let receipt = editor.tool_reply(saving).unwrap();
        assert_eq!(Path::new(text(&receipt, "path")), target.join(SCENE));
        let back = editor.tool_reply(switching).unwrap();
        assert_eq!(Path::new(text(&back, "root")), main);
        editor
            .call("set_object", resize(&token, base, 37))
            .unwrap_err();
        token = text(&back, "selection_id").to_owned();
        assert_eq!(size(&mut editor), 3);
        assert_eq!(
            text(&current(&mut observer), "selection_id"),
            observer_token
        );
        assert_eq!(size(&mut observer), 3);
        assert_eq!(fs::read(main.join(SCENE)).unwrap(), original);
        let saved = genos_scene_lib::parse_path(&target.join(SCENE)).unwrap();
        assert!((saved.saved.solids[0].size - 37.0).abs() < f32::EPSILON);

        let mut reader = sandbox.serve(&target);
        reader.initialize();
        assert_eq!(size(&mut reader), 37);
        reader.disconnect();
        sandbox.stop(&target).unwrap();
    }
    observer.disconnect();
    editor.disconnect();
    sandbox.stop(&main).unwrap();
}

#[test]
fn a_failed_attach_leaves_the_previous_view_read_only_until_reselected() {
    let sandbox = Sandbox::new();
    let main = repository(&sandbox);
    git(&main, &["worktree", "add", "--detach", "../broken"]);
    let broken = sandbox.dir.join("broken");
    fs::write(broken.join(SCENE), "invalid scene\n").unwrap();

    let mut client = sandbox.serve(&broken);
    client.initialize();
    let startup = current(&mut client);
    assert_eq!(startup.get("selection_id"), Some(&Value::Null));
    assert!(text(&startup, "error").contains(".log"));
    let list = client.call("worktree.list", json::object([])).unwrap();
    assert!(list
        .get("worktrees")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .any(|row| Path::new(text(row, "root")) == main));
    let tools = client.tools();
    let tools = tools.get("tools").unwrap().as_array().unwrap();
    for name in ["set_object", "spawn_object", "scene.save", "scene.undo"] {
        let tool = tools.iter().find(|t| text(t, "name") == name).unwrap();
        let schema = tool.get("inputSchema").unwrap();
        let props = schema.get("properties").unwrap();
        let required = schema.get("required").unwrap().as_array().unwrap();
        for (field, kind) in [("selection_id", "string"), ("expected_revision", "integer")] {
            assert_eq!(text(props.get(field).unwrap(), "type"), kind, "{name}");
            assert!(
                required.contains(&json::string(field)),
                "{name} needs {field}"
            );
        }
    }

    let first = select(&mut client, &main);
    let base = revision(&read(&mut client));
    let missing_selection = json::object([
        ("handle", json::string("solid:1")),
        ("size", json::int(37)),
        ("expected_revision", json::int(base)),
    ]);
    client.call("set_object", missing_selection).unwrap_err();
    let missing_revision = json::object([
        ("handle", json::string("solid:1")),
        ("size", json::int(37)),
        ("selection_id", json::string(&first)),
    ]);
    client.call("set_object", missing_revision).unwrap_err();
    client.call("worktree.select", path(&broken)).unwrap_err();
    client
        .call("set_object", resize(&first, base, 37))
        .unwrap_err();
    assert_eq!(size(&mut client), 3);
    let valid = select(&mut client, &main);
    let edited = client.call("set_object", resize(&valid, base, 37)).unwrap();
    client
        .call("scene.save", at_revision(&valid, revision(&edited)))
        .unwrap();
    assert_eq!(size(&mut client), 37);
    client.disconnect();
    sandbox.stop(&main).unwrap();
}

fn field<'a>(value: &'a Value, path: &str) -> &'a Value {
    path.split('.').try_fold(value, Value::get).expect(path)
}

#[test]
fn native_controls_are_discoverable_and_writes_need_the_active_selection() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "controls", 2);
    let (mut client, stale) = connect(&sandbox, &root);
    let current = select(&mut client, &root);
    let catalog = client.tools();
    let tools = catalog.get("tools").unwrap().as_array().unwrap();
    let schema = |name| {
        tools
            .iter()
            .find(|tool| text(tool, "name") == name)
            .unwrap()
            .get("inputSchema")
            .unwrap()
    };
    let ui = schema("editor.ui").get("properties").unwrap();
    for property in ["selection_id", "expected_revision", "binding", "patch"] {
        assert!(ui.get(property).is_some(), "{property}");
    }
    let patch = field(ui, "patch.properties");
    let preset = field(patch, "tools.additionalProperties");
    let scene = field(patch, "objects.additionalProperties");
    let labels = field(scene, "additionalProperties");
    for schema in [
        preset,
        field(preset, "properties.enabled"),
        scene,
        labels,
        field(labels, "properties.tags"),
    ] {
        assert!(field(schema, "type")
            .as_array()
            .unwrap()
            .contains(&json::string("null")));
    }
    let tool = schema("editor.tool");
    let required = field(tool, "required").as_array().unwrap();
    for key in ["selection_id", "name", "sliders"] {
        assert!(required.contains(&json::string(key)), "{key}");
    }
    let options = field(tool, "oneOf").as_array().unwrap();
    for key in ["targets", "when"] {
        assert!(!required.contains(&json::string(key)), "{key}");
        assert!(
            options.iter().any(|choice| {
                field(choice, "required").as_array() == Some(&[json::string(key)][..])
            }),
            "{key}"
        );
    }
    let selector = field(tool, "properties.when.properties");
    for key in ["scene", "kind", "objects", "groups", "tags", "components"] {
        assert!(selector.get(key).is_some(), "{key}");
    }
    assert_eq!(field(tool, "properties.enabled.default"), &json::bool(true));
    let scopes = field(tool, "properties.scope.enum").as_array().unwrap();
    for scope in ["session", "project", "system"] {
        assert!(scopes.contains(&json::string(scope)), "{scope}");
    }
    for action in ["apply", "save", "reload", "write"] {
        let args = json::object([
            ("selection_id", json::string(&stale)),
            ("action", json::string(action)),
        ]);
        assert!(client
            .call("editor.ui", args)
            .unwrap_err()
            .contains("selection_id"));
    }
    assert!(client
        .call("editor.tool", json::object([]))
        .unwrap_err()
        .contains("selection_id"));
    let args = json::object([
        ("action", json::string("write")),
        ("binding", json::string("selection.y")),
        ("value", json::int(2)),
        ("selection_id", json::string(current)),
    ]);
    assert!(client
        .call("editor.ui", args)
        .unwrap_err()
        .contains("expected_revision"));
    client.disconnect();
    sandbox.stop(&root).unwrap();
}

fn height_sliders() -> Value {
    json::parse(r#"[{"label":"Height","field":"height","min":1,"max":8}]"#).unwrap()
}

#[test]
fn inspector_offers_reach_the_author_without_changing_the_scene() {
    let sandbox = Sandbox::new();
    let root = project(&sandbox, "offer", 2);
    let mut client = sandbox.serve(&root);
    client.initialize();
    let probe = json::object([
        ("action", json::string("read")),
        ("binding", json::string("scene.name")),
    ]);
    assert_eq!(
        text(&client.call("editor.ui", probe).unwrap(), "value"),
        "yard"
    );
    let selection = select(&mut client, &root);
    let initial = read(&mut client);
    for (name, targets) in [
        ("Adjust height", r#"[{"name":"Solid 1"}]"#),
        ("Adjust by handle", r#"[{"handle":"solid:1"}]"#),
    ] {
        let offer = json::object([
            ("selection_id", json::string(&selection)),
            ("scene", json::string("yard")),
            ("name", json::string(name)),
            ("targets", json::parse(targets).unwrap()),
            ("sliders", height_sliders()),
        ]);
        let reply = client.call("editor.tool", offer).unwrap();
        let tools = field(&reply, "registered").as_array().unwrap();
        let tool = tools.iter().find(|t| text(t, "name") == name).unwrap();
        let targets = field(tool, "targets").as_array().unwrap();
        assert_eq!(text(&targets[0], "name"), "Solid 1");
        assert_eq!(text(&targets[0], "handle"), "solid:1");
    }
    assert_eq!(read(&mut client), initial);
    client.disconnect();
    sandbox.stop(&root).unwrap();
}

#[test]
fn project_tool_survives_restart_without_the_session_override() {
    fn check_raise(client: &mut Client, enabled: bool) {
        let ui = client.call("editor.ui", json::object([])).unwrap();
        let raise = field(&ui, "effective.tools.Raise");
        assert_eq!(raise.get("enabled"), Some(&json::bool(enabled)));
        assert_eq!(text(field(raise, "when"), "kind"), "solid");
        let sliders = field(raise, "sliders").as_array().unwrap();
        assert_eq!(text(&sliders[0], "field"), "height");
    }

    let sandbox = Sandbox::new();
    let root = project(&sandbox, "presets", 2);
    let (mut client, selection) = connect(&sandbox, &root);
    let preset = json::object([
        ("selection_id", json::string(&selection)),
        ("name", json::string("Raise")),
        ("scope", json::string("project")),
        ("enabled", json::bool(false)),
        ("when", json::object([("kind", json::string("solid"))])),
        ("sliders", height_sliders()),
    ]);
    client.call("editor.tool", preset).unwrap();
    check_raise(&mut client, false);
    let enable = json::object([
        ("selection_id", json::string(selection)),
        ("action", json::string("apply")),
        ("scope", json::string("session")),
        (
            "patch",
            json::parse(r#"{"tools":{"Raise":{"enabled":true}}}"#).unwrap(),
        ),
    ]);
    client.call("editor.ui", enable).unwrap();
    check_raise(&mut client, true);

    sandbox.run(&root, &["restart", "--confirm"]).unwrap();
    check_raise(&mut client, false);
    client.disconnect();
    sandbox.stop(&root).unwrap();
}

#[test]
fn a_branch_change_revokes_write_access_and_a_dirty_scene_survives_disconnect() {
    let sandbox = Sandbox::new();
    let main = repository(&sandbox);
    let original = fs::read(main.join(SCENE)).unwrap();
    let mut client = sandbox.serve(&main);
    client.initialize();
    let base = revision(&read(&mut client));
    client
        .call("set_object", resize("unselected", base, 37))
        .unwrap_err();
    let first = select(&mut client, &main);
    git(&main, &["switch", "-c", "changed"]);
    client
        .call("set_object", resize(&first, base, 37))
        .unwrap_err();
    assert_eq!(size(&mut client), 3);
    let next = select(&mut client, &main);
    assert_eq!(text(&current(&mut client), "branch"), "changed");
    let edited = client.call("set_object", resize(&next, base, 37)).unwrap();
    client.disconnect();
    assert!(sandbox.stop(&main).unwrap_err().contains("unsaved"));
    assert_eq!(fs::read(main.join(SCENE)).unwrap(), original);
    let mut resumed = sandbox.serve(&main);
    resumed.initialize();
    assert_eq!(size(&mut resumed), 37);
    let token = select(&mut resumed, &main);
    resumed
        .call("scene.save", at_revision(&token, revision(&edited)))
        .unwrap();
    resumed.disconnect();
    sandbox.stop(&main).unwrap();
}

#[test]
fn cell_plan_batches_are_previewed_scoped_and_visible_to_other_agents() {
    let sandbox = Sandbox::new();
    let root = repository(&sandbox);
    let dir = root.join(".genos/cell-groups");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("yard.json");
    let original = r#"[{"name":"Airfield","marks":{"cell_m":5120,"cells":[[0,0]],"detail_cell_m":256,"detail_cells":[]}}]"#;
    fs::write(&path, original).unwrap();
    let (mut editor, token) = connect(&sandbox, &root);
    let (mut other, second) = connect(&sandbox, &root);
    let tool = "editor.cell_plan";
    let changes = json::parse(r#"[{"name":"Apron","parent":"Airfield","cell_m":64,"cells":[[0,0]]},{"name":"Tower","parent":"Apron","cell_m":16,"cells":[[2,2]],"notes":[{"cell_m":16,"cell":[2,2],"text":"ATC"}]}]"#).unwrap();
    let request = |id: &str, action: &str, preview: &str| {
        json::object([
            ("scene", json::string("yard")),
            ("selection_id", json::string(id)),
            ("action", json::string(action)),
            ("changes", changes.clone()),
            ("preview", json::string(preview)),
        ])
    };
    assert!(editor.call(tool, request(&second, "preview", "")).is_err());
    let check = editor.call(tool, request(&token, "preview", "")).unwrap();
    let preview = text(&check, "preview");
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    assert!(editor.call(tool, request(&token, "apply", "wrong")).is_err());
    let saved = editor.call(tool, request(&token, "apply", preview)).unwrap();
    assert_eq!(saved.get("groups"), check.get("groups"));
    let read = other.call(tool, request(&second, "read", "")).unwrap();
    assert_eq!(read.get("groups").unwrap().as_array().unwrap().len(), 3);
    assert!(other.call(tool, request(&second, "apply", preview)).is_err());
}
