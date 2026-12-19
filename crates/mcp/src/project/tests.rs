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
        let dir = std::env::temp_dir().join(format!("genos-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("workshop.scene");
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
        let _ = fs::remove_dir_all(self.0.parent().unwrap());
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
        r#"{"expected_revision":1,"handle":"solid:1","position":[4,2,9]}"#,
    );
    call(
        &session,
        "spawn_object",
        r#"{"expected_revision":2,"kind":"solid","size":6,"height":3}"#,
    );
    assert_eq!(fs::read_to_string(&file.0).unwrap(), FILE);
    assert!(scene.dirty());
    call(&session, "scene.save", r#"{"expected_revision":3}"#);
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
    call(
        &session,
        "set_object",
        r#"{"expected_revision":1,"handle":"solid:1","height":8}"#,
    );
    let external = format!("{FILE}# edited elsewhere\n");
    fs::write(&file.0, &external).unwrap();
    let failed = call(&session, "scene.save", r#"{"expected_revision":2}"#);
    assert_eq!(failed.get("isError"), Some(&json::bool(true)));
    assert_eq!(fs::read_to_string(&file.0).unwrap(), external);
    assert!(scene.dirty());
    fs::write(&file.0, FILE).unwrap();
    call(&session, "scene.save", r#"{"expected_revision":2}"#);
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
            r#"{"expected_revision":1,"handle":"solid:1","size":8,"color":[1,0,0]}"#,
        ),
        (
            "set_object",
            r#"{"expected_revision":1,"handle":"floor","position":[1,0,0]}"#,
        ),
        ("spawn_object", r#"{"expected_revision":1,"kind":"wall"}"#),
        (
            "scene.save",
            r#"{"expected_revision":1,"path":"elsewhere.scene"}"#,
        ),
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

#[test]
fn a_rejected_journal_write_cannot_publish_a_partial_edit() {
    let fixture = Fixture::new("blocked");
    let project = fixture.open();
    let session = project.connect();
    let journal = fixture
        .0
        .parent()
        .unwrap()
        .join("genos-debug/project-server");
    fs::remove_dir(&journal).unwrap();
    fs::write(&journal, "blocked").unwrap();
    let patch = r#"{"expected_revision":1,"handle":"solid:1","size":9}"#;
    let rejected = call(&session, "set_object", patch);
    assert_eq!(rejected.get("isError"), Some(&json::bool(true)));
    assert!(!project.dirty());
    assert_eq!(fs::read_to_string(&fixture.0).unwrap(), FILE);
    let read = session.execute("read_scene", &json::object([])).unwrap();
    assert_eq!(read.get("revision"), Some(&json::int(1)));
    let solids = read.get("solids").unwrap().as_array().unwrap();
    assert_eq!(solids[0].get("size").and_then(Value::as_f64), Some(1.0));
}

#[test]
fn a_failed_scene_switch_keeps_the_original_view() {
    let first = Fixture::new("inside");
    let other = Fixture::new("outside");
    let project = first.open();
    let session = project.connect();
    let root = first.0.parent().unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&other.0, root.join("link.scene")).unwrap();
    for path in ["link.scene", "../other.scene", other.0.to_str().unwrap()] {
        assert!(session
            .execute("scene.open", &json::object([("path", json::string(path))]))
            .is_err());
    }
    let view = session
        .execute("editor.context", &json::object([]))
        .unwrap();
    assert_eq!(
        view.get("path").and_then(Value::as_str),
        first.0.canonicalize().unwrap().to_str()
    );
}

fn transfer(value: &Value) -> Value {
    json::parse(&json::encode(value)).unwrap()
}

#[test]
fn replacement_keeps_unsaved_background_edits_and_private_views() {
    let file = Fixture::new("replacement");
    let root = file.0.parent().unwrap();
    fs::write(
        root.join("garage.scene"),
        FILE.replace("workshop", "garage"),
    )
    .unwrap();
    let owner = file.open();
    let session = owner.connect_as("artist".into());
    for (tool, args) in [
        ("set_camera", r#"{"position":[4,2,1],"yaw":0.5}"#),
        ("editor.select", r#"{"handle":"solid:1"}"#),
        ("scene.open", r#"{"path":"garage.scene"}"#),
        ("set_camera", r#"{"position":[9,3,2],"pitch":0.25}"#),
        ("editor.select", r#"{"handle":"solid:2"}"#),
        ("editor.preview", r#"{"handle":"solid:1","size":8}"#),
        (
            "set_object",
            r#"{"scene":"workshop.scene","expected_revision":1,"handle":"solid:1","height":7}"#,
        ),
    ] {
        session.execute(tool, &json::parse(args).unwrap()).unwrap();
    }
    let manifest = transfer(&owner.checkpoint().unwrap());
    let state = transfer(&session.snapshot());
    let resumed = ProjectScene::resume(root, &file.0, &manifest).unwrap();
    assert!(resumed.dirty());
    assert_eq!(fs::read_to_string(&file.0).unwrap(), FILE);
    let client = resumed.connect_as("artist".into());
    client.restore(&state).unwrap();
    let active = client.execute("read_scene", &json::object([])).unwrap();
    assert_eq!(active.get("scene"), Some(&json::string("garage")));
    assert_eq!(active.get("selection"), Some(&json::string("solid:2")));
    assert_eq!(
        active
            .get("camera")
            .unwrap()
            .get("pitch")
            .and_then(Value::as_f64),
        Some(0.25)
    );
    let size = |scene: &Value| {
        scene.get("solids").unwrap().as_array().unwrap()[0]
            .get("size")
            .and_then(Value::as_f64)
    };
    assert_eq!(size(&active), Some(8.0));
    let shared = resumed
        .connect()
        .execute(
            "read_scene",
            &json::parse(r#"{"scene":"garage.scene"}"#).unwrap(),
        )
        .unwrap();
    assert_eq!(size(&shared), Some(1.0));
    let background = client
        .execute(
            "read_scene",
            &json::parse(r#"{"scene":"workshop.scene"}"#).unwrap(),
        )
        .unwrap();
    assert_eq!(background.get("selection"), Some(&json::string("solid:1")));
    assert_eq!(
        background
            .get("camera")
            .unwrap()
            .get("yaw")
            .and_then(Value::as_f64),
        Some(0.5)
    );
    assert_eq!(background.get("revision"), Some(&json::int(2)));
    assert_eq!(
        background.get("solids").unwrap().as_array().unwrap()[0]
            .get("height")
            .and_then(Value::as_f64),
        Some(7.0)
    );
    let invalid = json::encode(&state).replace("workshop.scene", "unknown.scene");
    assert!(client.restore(&json::parse(&invalid).unwrap()).is_err());
    assert_eq!(
        client.execute("read_scene", &json::object([])).unwrap(),
        active
    );
}

fn journal_path(manifest: &Value) -> PathBuf {
    PathBuf::from(
        manifest.as_array().unwrap()[0]
            .get("journal")
            .unwrap()
            .as_str()
            .unwrap(),
    )
}

#[test]
fn a_view_cannot_replay_a_preview_after_another_clients_edit() {
    let file = Fixture::new("stale-view");
    let project = file.open();
    let viewer = project.connect();
    let preview = json::parse(r#"{"handle":"solid:1","size":7}"#).unwrap();
    viewer.execute("editor.preview", &preview).unwrap();
    let stale = viewer.snapshot();
    let edit = json::parse(r#"{"expected_revision":1,"handle":"solid:1","size":9}"#).unwrap();
    project.connect().execute("set_object", &edit).unwrap();
    let next = project.connect();
    assert!(next.restore(&stale).is_err());
    next.restore(&viewer.snapshot()).unwrap();
    let view = next.execute("read_scene", &json::object([])).unwrap();
    assert_eq!(view.get("preview"), Some(&json::bool(false)));
    assert_eq!(
        view.get("solids").unwrap().as_array().unwrap()[0]
            .get("size")
            .and_then(Value::as_f64),
        Some(9.0)
    );
}

#[test]
fn neither_writer_nor_candidate_accepts_other_contents_at_the_same_revision() {
    let file = Fixture::new("mismatched");
    let root = file.0.parent().unwrap();
    let edited = |size| {
        let project = file.open();
        let args = json::object([
            ("expected_revision", json::int(1)),
            ("handle", json::string("solid:1")),
            ("size", json::int(size)),
        ]);
        project.connect().execute("set_object", &args).unwrap();
        project
    };
    let owner = edited(8);
    let manifest = owner.checkpoint().unwrap();
    let path = journal_path(&manifest);
    fs::remove_file(&path).unwrap();
    assert!(owner.checkpoint().is_err());
    assert!(ProjectScene::resume(root, &file.0, &manifest).is_err());
    let other = edited(4).checkpoint().unwrap();
    let alternate = fs::read(&path).unwrap();
    assert!(ProjectScene::resume(root, &file.0, &other).is_ok());
    assert!(ProjectScene::resume(root, &file.0, &manifest).is_err());
    assert!(owner.checkpoint().is_err());
    assert_eq!(fs::read(&path).unwrap(), alternate);
}

#[test]
fn clean_checkpoint_requires_writable_storage_and_preflight_cannot_rebase_it() {
    let file = Fixture::new("preflight");
    let root = file.0.parent().unwrap();
    let owner = file.open();
    let manifest = owner.checkpoint().unwrap();
    let path = journal_path(&manifest);
    let clean = fs::read(&path).unwrap();
    let blocked = path.with_extension("tmp");
    fs::create_dir(&blocked).unwrap();
    assert!(owner.checkpoint().is_err());
    fs::remove_dir(&blocked).unwrap();
    fs::write(&file.0, format!("{FILE}# changed externally\n")).unwrap();
    assert!(owner.checkpoint().is_err());
    assert!(ProjectScene::resume(root, &file.0, &manifest).is_err());
    assert_eq!(fs::read(&path).unwrap(), clean);
    let reopened = file
        .open()
        .connect()
        .execute("read_scene", &json::object([]))
        .unwrap();
    assert_eq!(reopened.get("revision"), Some(&json::int(2)));
}

#[cfg(unix)]
#[test]
fn checkpoint_rechecks_private_storage_before_replacing_a_journal() {
    use std::os::unix::fs::PermissionsExt;

    let file = Fixture::new("storage");
    let owner = file.open();
    let path = journal_path(&owner.checkpoint().unwrap());
    let parent = path.parent().unwrap();
    fs::set_permissions(parent, fs::Permissions::from_mode(0o750)).unwrap();
    assert!(owner.checkpoint().is_err());
    fs::set_permissions(parent, fs::Permissions::from_mode(0o700)).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();
    assert!(owner.checkpoint().is_err());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    owner.checkpoint().unwrap();
}
