#![expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")]

use crate::json::{self, Value};
use crate::{ProjectScene, ProjectSession, SCENE_URI};
use std::{fs, io::Write, path::PathBuf};

const FILE: &str = "name workshop
kind rhai
rhai absent.rhai
checkpoint open 0 1.7 8 look 0 1 0
check open mean 8
solid 7:3 2 0 0 0.3 1 4
# Keep the original formatting.
model 4294967295:1 1 0 0 0 0 0 1 1 1 1 crate.glb Box A
material wood 0 0.50
slot albedo wood.png
solid   5:1 0 0 3 0 2.00 3
";

struct Fixture(PathBuf);

impl Fixture {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("genos-{name}-{}.scene", std::process::id()));
        fs::File::create_new(&path)
            .unwrap()
            .write_all(FILE.as_bytes())
            .unwrap();
        Self(path)
    }

    fn open(&self) -> ProjectScene {
        ProjectScene::open(&self.0).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn call(session: &ProjectSession, name: &str, args: &str) -> Value {
    let params = json::object([
        ("name", json::string(name)),
        ("arguments", json::parse(args).unwrap()),
    ]);
    session.dispatch("tools/call", &params).unwrap()
}

#[test]
fn save_preserves_handles_yaw_and_unrelated_rows_and_allocates_a_new_handle() {
    let file = Fixture::new("preserve");
    let scene = file.open();
    let session = scene.connect();
    call(
        &session,
        "set_object",
        r#"{"handle":"solid:1","position":[4,2,9]}"#,
    );
    call(
        &session,
        "spawn_object",
        r#"{"kind":"solid","size":6,"height":3}"#,
    );
    assert_eq!(fs::read_to_string(&file.0).unwrap(), FILE);
    assert!(scene.dirty());
    call(&session, "scene.save", "{}");
    assert!(!scene.dirty());
    let saved = fs::read_to_string(&file.0).unwrap();
    assert!(saved.starts_with(&FILE.replace("7:3 2 0 0", "7:3 4 2 9")));
    let entry = genos_scene_lib::parse_str(&saved).unwrap();
    assert_eq!(entry.saved.solids.len(), 3);
    assert!(![0, 5, 7, u32::MAX].contains(&entry.saved.solids[2].handle.0));

    let resource = file
        .open()
        .connect()
        .dispatch(
            "resources/read",
            &json::object([("uri", json::string(SCENE_URI))]),
        )
        .unwrap();
    let text = resource.get("contents").unwrap().as_array().unwrap()[0]
        .get("text")
        .unwrap()
        .as_str()
        .unwrap();
    let loaded = json::parse(text).unwrap();
    let solids = loaded.get("solids").unwrap().as_array().unwrap();
    assert_eq!(solids[2].get("size").and_then(Value::as_f64), Some(6.0));
}

#[test]
fn conflict_preserves_disk_and_unsaved_changes_until_retry() {
    let file = Fixture::new("conflict");
    let scene = file.open();
    let session = scene.connect();
    call(&session, "set_object", r#"{"handle":"solid:1","height":8}"#);
    let external = format!("{FILE}# edited elsewhere\n");
    fs::write(&file.0, &external).unwrap();
    let failed = call(&session, "scene.save", "{}");
    assert_eq!(failed.get("isError"), Some(&json::bool(true)));
    assert_eq!(fs::read_to_string(&file.0).unwrap(), external);
    assert!(scene.dirty());
    fs::write(&file.0, FILE).unwrap();
    call(&session, "scene.save", "{}");
    assert_eq!(
        fs::read_to_string(&file.0).unwrap(),
        FILE.replace("0.3 1 4", "0.3 1 8")
    );
}

#[test]
fn headless_dispatch_rejects_frame_commands_and_unsavable_edits() {
    let file = Fixture::new("unsupported");
    let scene = file.open();
    let session = scene.connect();
    let shot = json::object([("name", json::string("screenshot"))]);
    assert!(matches!(
        session.dispatch("tools/call", &shot),
        Err((-32602, _))
    ));
    for (name, args) in [
        (
            "set_object",
            r#"{"handle":"solid:1","size":8,"color":[1,0,0]}"#,
        ),
        ("set_object", r#"{"handle":"floor","position":[1,0,0]}"#),
        ("spawn_object", r#"{"kind":"wall"}"#),
        ("scene.save", r#"{"path":"elsewhere.scene"}"#),
    ] {
        let rejected = call(&session, name, args);
        assert_eq!(
            rejected.get("isError"),
            Some(&json::bool(true)),
            "{rejected:?}"
        );
    }
    assert!(!scene.dirty());
}
