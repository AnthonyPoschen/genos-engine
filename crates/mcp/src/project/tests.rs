#![expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")]

use crate::json::{self, Value};
use crate::{ProjectScene, ProjectSession, SCENE_URI};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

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

fn copy_scene(source: &Path, name: &str) -> ProjectSession {
    let copy = source.with_file_name(format!("{name}.scene"));
    fs::copy(source, &copy).unwrap();
    ProjectScene::open(&copy).unwrap().connect()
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

fn at(revision: i64) -> Value {
    json::object([("expected_revision", json::int(revision))])
}

#[test]
fn native_history_preserves_other_fields_and_refuses_conflicting_changes() -> Result<(), String> {
    let file = Fixture::new("native-changes");
    let project = file.open();
    let author = project.connect_as("author".into());
    let agent = project.connect();
    let set = |session: &ProjectSession, revision, field, value| {
        session.execute(
            "set_object",
            &json::object([
                ("expected_revision", json::int(revision)),
                ("handle", json::string("solid:1")),
                (field, json::int(value)),
            ]),
        )
    };
    set(&agent, 1, "height", 5)?;
    set(&author, 2, "size", 8)?;
    for name in ["scene.undo_agent", "scene.redo"] {
        let params = json::object([("name", json::string(name)), ("arguments", at(3))]);
        assert!(matches!(
            author.dispatch("tools/call", &params),
            Err((-32602, _))
        ));
        assert!(agent.execute(name, &at(3)).unwrap_err().contains("author"));
        assert!(author
            .execute(name, &at(2))
            .unwrap_err()
            .contains("stale revision"));
    }
    author.execute("scene.undo_agent", &at(3))?;
    assert!(author.execute("scene.redo", &at(4)).is_err());
    assert!(agent.execute("scene.undo", &at(4)).is_err());
    author.execute("scene.save", &at(4))?;
    assert_eq!(
        fs::read_to_string(&file.0).unwrap(),
        FILE.replace("0.3 1 4", "0.3 8 4")
    );

    author.execute("scene.undo", &at(4))?;
    set(&agent, 5, "height", 9)?;
    author.execute("scene.redo", &at(6))?;
    author.execute("scene.save", &at(7))?;
    assert_eq!(
        fs::read_to_string(&file.0).unwrap(),
        FILE.replace("0.3 1 4", "0.3 8 9")
    );
    author.execute("scene.undo", &at(7))?;
    set(&agent, 8, "size", 6)?;
    assert!(author
        .execute("scene.redo", &at(9))
        .unwrap_err()
        .contains("solid:1"));
    set(&author, 9, "size", 3)?;
    assert!(author
        .execute("scene.undo_agent", &at(10))
        .unwrap_err()
        .contains("solid:1"));
    assert!(author.execute("scene.redo", &at(10)).is_err());
    author.execute("scene.save", &at(10))?;
    assert_eq!(
        fs::read_to_string(&file.0).unwrap(),
        FILE.replace("0.3 1 4", "0.3 3 9")
    );
    Ok(())
}

#[test]
fn native_redo_recovers_spawn_and_edit_without_renumbering_other_solids() -> Result<(), String> {
    let file = Fixture::new("native-redo");
    let project = file.open();
    let author = project.connect_as("author".into());
    author.execute(
        "spawn_object",
        &json::parse(r#"{"kind":"solid","expected_revision":1,"position":[2,3,4],"height":7}"#)
            .unwrap(),
    )?;
    author.execute(
        "set_object",
        &json::parse(r#"{"handle":"solid:3","expected_revision":2,"size":6}"#).unwrap(),
    )?;
    project.connect().execute(
        "spawn_object",
        &json::parse(r#"{"kind":"solid","expected_revision":3,"size":11}"#).unwrap(),
    )?;
    author.execute("scene.save", &at(4))?;
    let saved = fs::read_to_string(&file.0).unwrap();
    author.execute("scene.undo", &at(4))?;
    author.execute("scene.undo", &at(5))?;
    assert_eq!(&*author.picture(None)?.solid_ids, &[1, 2, 4]);

    let opened = file.open();
    opened.connect().execute(
        "spawn_object",
        &json::parse(r#"{"kind":"solid","expected_revision":6,"size":13}"#).unwrap(),
    )?;
    let recovered = opened.connect_as("author".into());
    recovered.execute("scene.redo", &at(7))?;
    assert_eq!(&*recovered.picture(None)?.solid_ids, &[1, 2, 3, 4, 5]);
    let recovered = file.open().connect_as("author".into());
    recovered.execute("scene.redo", &at(8))?;
    assert!(recovered.execute("scene.redo", &at(9)).is_err());
    recovered.execute("scene.undo_agent", &at(9))?;
    assert_eq!(&*recovered.picture(None)?.solid_ids, &[1, 2, 3, 4]);
    recovered.execute("scene.save", &at(10))?;
    let copy = copy_scene(&file.0, "without-history");
    copy.execute(
        "spawn_object",
        &json::parse(r#"{"kind":"solid","expected_revision":1}"#).unwrap(),
    )?;
    assert_eq!(&*copy.picture(None)?.solid_ids, &[1, 2, 3, 4, 6]);
    let final_text = fs::read_to_string(&file.0).unwrap();
    assert_eq!(
        final_text.rsplit_once("# genos-solid-ids ").unwrap().0,
        saved
    );
    Ok(())
}

#[test]
fn inspector_gesture_reopens_and_undo_keeps_another_clients_edit() -> Result<(), String> {
    use genos_scene::{saved::Overrides, Quat, Vec3};
    let file = Fixture::new("inspector-gesture");
    let source = format!("{FILE}override model 0 name Packing box\noverride solid 0 x 8\n");
    fs::write(&file.0, &source).unwrap();
    let scene = file.open();
    let author = scene.connect_as("author".into());
    let agent = scene.connect();
    let before = author.picture(None)?;
    let mut after = (*before.scene).clone();
    let h = after.solid_handle(0).unwrap();
    let mut edits = Overrides::default();
    assert_eq!(author.edit_solids(&before, &after, &edits)?, 1);
    let rotation = Quat::from_axis_angle(Vec3::X, 1.25);
    let scale = Vec3::new(2., 3., 4.);
    let color = [0.2, 0.4, 0.6];
    after.set_rotation(h, rotation).unwrap();
    after.set_scale(h, scale).unwrap();
    after.solid_mut(0).color = color;
    after.solid_mut(1).position = Vec3::new(4., 2., 3.);
    edits.rename(&after, h, "Red team")?;
    assert_eq!(author.edit_solids(&before, &after, &edits)?, 2);
    assert!(agent
        .edit_solids(&before, &after, &edits)
        .unwrap_err()
        .contains("solid:2"));
    agent.execute(
        "set_object",
        &json::parse(r#"{"handle":"solid:1","height":9,"expected_revision":2}"#).unwrap(),
    )?;
    author.execute("scene.save", &at(3))?;
    let saved = fs::read_to_string(&file.0).unwrap();
    assert!(saved.contains("override model 0 name Packing box"));
    let recovered = file.open().connect_as("author".into());
    let picture = recovered.picture(None)?;
    let pose = picture.scene.local_transform(h);
    assert!((pose.rotation.x - rotation.x).abs() < 1e-5);
    assert_eq!(pose.scale, scale);
    assert_eq!(
        picture.scene.solid(0).color.map(f32::to_bits),
        color.map(f32::to_bits)
    );
    assert_eq!(
        picture.overrides.instance_names(&picture.scene).next(),
        Some((h, "Red team"))
    );
    recovered.execute("scene.undo", &at(3))?;
    let reverted = recovered.picture(None)?;
    assert_eq!(reverted.scene.solid(0).height.to_bits(), 9f32.to_bits());
    assert_eq!(reverted.scene.solid(0).position, Vec3::new(8., 0., 0.));
    assert_eq!(reverted.scene.solid(1).position, Vec3::new(0., 0., 3.));
    assert_eq!(
        reverted.scene.local_transform(h).scale,
        Vec3::new(1., 1., 1.)
    );
    assert!(reverted
        .overrides
        .instance_names(&reverted.scene)
        .next()
        .is_none());
    recovered.execute("scene.redo", &at(4))?;
    recovered.execute("scene.save", &at(5))?;
    assert_eq!(fs::read_to_string(&file.0).unwrap(), saved);
    Ok(())
}

#[test]
fn deleting_and_duplicating_retargets_only_the_right_overrides() -> Result<(), String> {
    use genos_scene::{saved::Overrides, Vec3};
    let file = Fixture::new("inspector-delete");
    fs::write(&file.0,format!("{FILE}override solid 0 name Box A\noverride solid 1 name Box B\noverride solid 1 scale_y 4\n")).unwrap();
    let scene = file.open();
    let author = scene.connect_as("author".into());
    let agent = scene.connect();
    let before = agent.picture(None)?;
    let mut after = (*before.scene).clone();
    after.remove_solid(0);
    after.push_solid(after.solid(0).clone());
    let changes = Overrides::default();
    assert_eq!(agent.edit_solids(&before, &after, &changes)?, 2);
    let visible = author.picture(None)?;
    assert_eq!(&*visible.solid_ids, &[2, 3]);
    let remaining = visible.scene.solid_handle(0).unwrap();
    assert_eq!(
        visible.scene.local_transform(remaining).scale,
        Vec3::new(1., 4., 1.)
    );
    assert_eq!(
        visible.overrides.instance_names(&visible.scene).next(),
        Some((remaining, "Box B"))
    );
    author.execute("scene.undo_agent", &at(2))?;
    author.execute("scene.save", &at(3))?;
    let restored = file.open().connect().picture(None)?;
    assert_eq!(&*restored.solid_ids, &[1, 2]);
    assert_eq!(
        restored
            .overrides
            .instance_names(&restored.scene)
            .map(|(_, name)| name)
            .collect::<Vec<_>>(),
        ["Box A", "Box B"]
    );
    Ok(())
}

#[test]
fn copied_scene_keeps_solid_targets_and_reserves_ids_even_when_empty() -> Result<(), String> {
    use genos_scene::saved::Overrides;
    let file = Fixture::new("copy-solid-ids");
    let session = file.open().connect();
    let before = session.picture(None)?;
    let mut after = (*before.scene).clone();
    after.remove_solid(0);
    session.edit_solids(&before, &after, &Overrides::default())?;
    session.execute("scene.save", &at(2))?;

    let copy = copy_scene(&file.0, "survivor");
    assert_eq!(&*copy.picture(None)?.solid_ids, &[2]);
    assert!(copy
        .execute(
            "set_object",
            &json::parse(r#"{"expected_revision":1,"handle":"solid:1","height":8}"#).unwrap(),
        )
        .is_err());
    copy.execute(
        "set_object",
        &json::parse(r#"{"expected_revision":1,"handle":"solid:2","height":8}"#).unwrap(),
    )?;
    copy.execute("scene.save", &at(2))?;
    let surviving = copy.picture(None)?;
    let saved = fs::read_to_string(&surviving.path).unwrap();
    assert_eq!(
        saved,
        fs::read_to_string(&file.0)
            .unwrap()
            .replace("solid   5:1 0 0 3 0 2.00 3", "solid 5:1 0 0 3 0 2 8")
    );

    let mut empty = (*surviving.scene).clone();
    empty.remove_solid(0);
    copy.edit_solids(&surviving, &empty, &Overrides::default())?;
    copy.execute("scene.save", &at(3))?;
    let next = copy_scene(&surviving.path, "empty");
    next.execute(
        "spawn_object",
        &json::parse(r#"{"kind":"solid","expected_revision":1}"#).unwrap(),
    )?;
    assert_eq!(&*next.picture(None)?.solid_ids, &[3]);
    Ok(())
}

#[test]
fn stale_or_invalid_saved_ids_cannot_retarget_controls() {
    let file = Fixture::new("invalid-solid-ids");
    for mapping in ["3 5:1=1 7:3=2", "4 7:3=2 5:1=2", "3 7:3=1 5:1=3", "4 7:3=1"] {
        fs::write(&file.0, format!("{FILE}# genos-solid-ids {mapping}\n")).unwrap();
        assert!(ProjectScene::open(&file.0).is_err(), "{mapping}");
    }
}

#[test]
fn saving_an_old_unsaved_journal_carries_its_ids_into_the_scene() -> Result<(), String> {
    use super::journal::{Journal, OpenMode, Record};
    let file = Fixture::new("legacy-journal");
    let journal = Journal::new(file.0.parent().unwrap(), &file.0, OpenMode::Recover)?;
    journal.store(
        FILE,
        &Record {
            revision: 2,
            saved_revision: 1,
            text: FILE.replace("solid 7:3 2 0 0 0.3 1 4\n", ""),
            history: json::parse(r#"{"ids":[2],"next":3,"edits":[]}"#).unwrap(),
        },
    )?;
    let recovered = file.open();
    recovered.checkpoint()?;
    recovered.connect().execute("scene.save", &at(2))?;
    assert_eq!(&*copy_scene(&file.0, "new").picture(None)?.solid_ids, &[2]);
    Ok(())
}

#[test]
fn candidate_keeps_the_old_checkpoint_until_activation_and_migrates_receipts() -> Result<(), String>
{
    use super::journal::{Journal, OpenMode, Record};
    use super::{Document, HistorySettings};
    let file = Fixture::new("legacy-history");
    let root = file.0.parent().unwrap();
    let journal = Journal::new(root, &file.0, OpenMode::Recover)?;
    let record = Record {
        revision: 3,
        saved_revision: 1,
        text: FILE.into(),
        history: json::parse(
            r#"{"ids":[1,2],"next":3,"edits":[
            {"revision":2,"client":"author","target":"solid:1","request_id":"height",
             "inverse":{"handle":"solid:1","height":4},"undo_of":null},
            {"revision":3,"client":"author","target":"solid:1","request_id":"reverse",
             "inverse":{"handle":"solid:1","height":5},"undo_of":2}
        ]}"#,
        )?,
    };
    journal.store(FILE, &record)?;
    let manifest = journal.checkpoint(FILE, &record)?;
    let settings = HistorySettings {
        undo_limit: 1,
        ..HistorySettings::default()
    };
    let mut candidate = Document::open(root, &file.0, OpenMode::Resume(&manifest), settings)?;
    journal.load(FILE, OpenMode::Resume(&manifest))?;
    candidate.set_limits(settings)?;
    drop(candidate);

    let recovered = file.open();
    let author = recovered.connect_as("author".into());
    let status = author.execute("editor.context", &json::object([]))?;
    assert_eq!(status.get("oldest_revision"), Some(&json::int(3)));
    let stale = json::parse(&author.execute("scene.undo", &at(1)).unwrap_err())?;
    assert_eq!(
        stale.get("changed_targets_complete"),
        Some(&json::bool(false))
    );
    assert_eq!(
        stale.get("changed_targets"),
        Some(&json::array(vec![json::string("solid:1")]))
    );
    author.execute("scene.redo", &at(3))?;
    author.execute("scene.save", &at(4))?;
    assert_eq!(
        fs::read_to_string(&file.0).unwrap(),
        FILE.replace("0.3 1 4", "0.3 1 5")
    );
    let retry = json::parse(r#"{"expected_revision":4,"kind":"solid","request_id":"height"}"#)?;
    let error = file
        .open()
        .connect()
        .execute("spawn_object", &retry)
        .unwrap_err();
    let receipt = json::parse(&error)?;
    assert_eq!(receipt.get("revision"), Some(&json::int(2)));
    assert_eq!(receipt.get("handle"), Some(&json::string("solid:1")));
    Ok(())
}

#[cfg(unix)]
#[test]
fn failed_compaction_or_edit_keeps_the_undo_window_and_request_ids() -> Result<(), String> {
    use super::{Document, HistorySettings, OpenMode};
    let file = Fixture::new("history-rollback");
    let root = file.0.parent().unwrap();
    let mut doc = Document::open(root, &file.0, OpenMode::Recover, HistorySettings::default())?;
    let mut view = doc.view();
    let spawn = |rev, id: &str| {
        json::object([
            ("kind", json::string("solid")),
            ("expected_revision", json::int(rev)),
            ("request_id", json::string(id)),
        ])
    };
    doc.execute("agent", &mut view, "spawn_object", &spawn(1, "spawn"))?;
    doc.execute("author", &mut view, "scene.undo_agent", &at(2))?;
    let manifest = doc.checkpoint()?;
    let path = manifest.get("journal").unwrap().as_str().unwrap();
    let permissions = fs::metadata(path).unwrap().permissions();
    let mut readonly = permissions.clone();
    readonly.set_readonly(true);
    fs::set_permissions(path, readonly).unwrap();

    let settings = HistorySettings {
        undo_limit: 1,
        ..HistorySettings::default()
    };
    assert!(doc.set_limits(settings).unwrap_err().contains("read-only"));
    assert!(doc
        .execute("agent", &mut view, "spawn_object", &spawn(3, "retry"))
        .unwrap_err()
        .contains("read-only"));
    fs::set_permissions(path, permissions).unwrap();
    assert_eq!(doc.checkpoint()?, manifest);
    let result = doc.execute("agent", &mut view, "spawn_object", &spawn(3, "retry"))?;
    assert_eq!(result.get("undo_count"), Some(&json::int(3)));
    assert_eq!(result.get("handle"), Some(&json::string("solid:4")));
    doc.set_limits(settings)?;
    let restored = file.open().connect_as("author".into());
    restored.execute("scene.undo_agent", &at(4))?;
    let result = restored.execute("spawn_object", &spawn(5, "next"))?;
    assert_eq!(result.get("handle"), Some(&json::string("solid:5")));
    Ok(())
}

#[test]
fn oversized_gesture_keeps_all_unsaved_changes_and_starts_a_new_undo_window() -> Result<(), String>
{
    use super::{Document, HistorySettings, OpenMode};
    use std::fmt::Write;
    let file = Fixture::new("large-gesture");
    let mut source = FILE.to_owned();
    for index in 10..1034 {
        writeln!(source, "solid {index}:1 2 0 0 0 1 4").unwrap();
    }
    fs::write(&file.0, &source).unwrap();
    let settings = HistorySettings {
        history_mib: 1,
        ..HistorySettings::default()
    };
    let mut doc = Document::open(
        file.0.parent().unwrap(),
        &file.0,
        OpenMode::Recover,
        settings,
    )?;
    let mut view = doc.view();
    let spawn = json::parse(r#"{"expected_revision":1,"kind":"solid","request_id":"first"}"#)?;
    doc.execute("agent", &mut view, "spawn_object", &spawn)?;
    let picture = doc.picture(&mut view);
    let mut edited = (*picture.scene).clone();
    for i in 0..edited.solid_len() {
        edited.solid_mut(i).height = 12.;
    }
    doc.edit_solids(
        "author",
        &picture,
        &edited,
        &genos_scene::saved::Overrides::default(),
    )?;
    assert_eq!(doc.status().get("history_bytes"), Some(&json::int(0)));
    assert_eq!(
        doc.last_edit(),
        Some((
            3,
            "author",
            "solid:1",
            "edit",
            ["height".to_owned()].as_slice()
        ))
    );
    drop(doc);

    assert_eq!(fs::read_to_string(&file.0).unwrap(), source);
    let author = file.open().connect_as("author".into());
    let recovered = author.picture(None)?;
    assert!(recovered.dirty);
    assert_eq!(recovered.scene.solid_len(), 1027);
    assert!((0..1027).all(|i| recovered.scene.solid(i).height.to_bits() == 12f32.to_bits()));
    assert!(author.execute("scene.undo_agent", &at(3)).is_err());
    let patch = json::parse(r#"{"expected_revision":3,"handle":"solid:1","height":7}"#)?;
    let result = author.execute("set_object", &patch)?;
    assert_eq!(result.get("oldest_revision"), Some(&json::int(4)));
    author.execute("scene.undo", &at(4))?;
    assert_eq!(
        author.picture(None)?.scene.solid(0).height.to_bits(),
        12f32.to_bits()
    );
    Ok(())
}
