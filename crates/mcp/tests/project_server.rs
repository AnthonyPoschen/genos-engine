#![cfg(target_os = "linux")]
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "a failed fixture or protocol exchange aborts the test"
)]

#[path = "project_server/process.rs"]
mod process;

use genos_json::{self as json, Value};
use process::{Client, Sandbox};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

const SCENE: &str = "assets/scenes/main.scene";

fn project(sandbox: &Sandbox, name: &str, size: u32) -> PathBuf {
    let root = sandbox.0.join(name);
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
    let value = object.get(key).and_then(Value::as_str).unwrap();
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

fn size(client: &mut Client) -> i64 {
    let scene = client.call("read_scene", json::object([])).unwrap();
    let solid = &scene.get("solids").unwrap().as_array().unwrap()[0];
    assert_eq!(text(solid, "handle"), "solid:1");
    solid.get("size").unwrap().as_i64().unwrap()
}

fn resize(token: &str) -> Value {
    json::object([
        ("selection_id", json::string(token)),
        ("handle", json::string("solid:1")),
        ("size", json::int(37)),
    ])
}

fn save(token: &str) -> Value {
    json::object([("selection_id", json::string(token))])
}

#[test]
fn two_cold_starts_share_one_backend_and_a_second_project_has_its_own_scene() {
    let sandbox = Sandbox::new();
    fs::create_dir_all(sandbox.0.join("genos/mcp")).unwrap();
    let main = project(&sandbox, "main", 3);
    let other = project(&sandbox, "other", 29);
    let alias = sandbox.0.join("alias");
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
    editor
        .call("set_object", resize(&observer_token))
        .unwrap_err();
    assert_eq!(size(&mut editor), 3);
    let listed = editor.call("worktree.list", json::object([])).unwrap();
    let worktrees = listed.get("worktrees").unwrap().as_array().unwrap();

    for (name, detached) in [("river", false), ("detached", true)] {
        let target = sandbox.0.join(name);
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
        editor.call("set_object", resize(&token)).unwrap_err();
        assert_eq!(size(&mut editor), 3);
        editor.call("set_object", resize(&linked)).unwrap();
        assert_eq!(size(&mut editor), 37);
        assert_eq!(size(&mut observer), 3);
        editor.call("scene.save", save(&token)).unwrap_err();
        assert_eq!(fs::read(target.join(SCENE)).unwrap(), original);

        let saving = editor.send_tool("scene.save", save(&linked));
        let switching = editor.send_tool("worktree.select", path(&main));
        let receipt = editor.tool_reply(saving).unwrap();
        assert_eq!(Path::new(text(&receipt, "path")), target.join(SCENE));
        let back = editor.tool_reply(switching).unwrap();
        assert_eq!(Path::new(text(&back, "root")), main);
        editor.call("set_object", resize(&token)).unwrap_err();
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
    let broken = sandbox.0.join("broken");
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
    for name in ["set_object", "scene.save"] {
        let tool = tools.iter().find(|t| text(t, "name") == name).unwrap();
        assert!(tool
            .get("inputSchema")
            .unwrap()
            .get("properties")
            .unwrap()
            .get("selection_id")
            .is_some());
    }
    let missing = json::object([("handle", json::string("solid:1")), ("size", json::int(37))]);

    let first = select(&mut client, &main);
    client.call("set_object", missing).unwrap_err();
    client.call("worktree.select", path(&broken)).unwrap_err();
    client.call("set_object", resize(&first)).unwrap_err();
    assert_eq!(size(&mut client), 3);
    let valid = select(&mut client, &main);
    client.call("set_object", resize(&valid)).unwrap();
    client.call("scene.save", save(&valid)).unwrap();
    assert_eq!(size(&mut client), 37);
    client.disconnect();
    sandbox.stop(&main).unwrap();
}

#[test]
fn a_branch_change_revokes_write_access_and_a_dirty_scene_survives_disconnect() {
    let sandbox = Sandbox::new();
    let main = repository(&sandbox);
    let original = fs::read(main.join(SCENE)).unwrap();
    let mut client = sandbox.serve(&main);
    client.initialize();
    client.call("set_object", resize("unselected")).unwrap_err();
    let first = select(&mut client, &main);
    git(&main, &["switch", "-c", "changed"]);
    client.call("set_object", resize(&first)).unwrap_err();
    assert_eq!(size(&mut client), 3);
    let next = select(&mut client, &main);
    assert_eq!(text(&current(&mut client), "branch"), "changed");
    client.call("set_object", resize(&next)).unwrap();
    client.disconnect();
    assert!(sandbox.stop(&main).unwrap_err().contains("unsaved"));
    assert_eq!(fs::read(main.join(SCENE)).unwrap(), original);
    let mut resumed = sandbox.serve(&main);
    resumed.initialize();
    assert_eq!(size(&mut resumed), 37);
    let token = select(&mut resumed, &main);
    resumed.call("scene.save", save(&token)).unwrap();
    resumed.disconnect();
    sandbox.stop(&main).unwrap();
}
