//! The dressed soldier in the editor's mesh viewer, through the scene
//! program's real documents: its Clips drawer lists the production animator,
//! the animator plays on, a slider drives it, and the weapon slot holds the
//! rifle or the pistol.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::{Editor, EditorInput, MeshSource};
use genos_json::Value;
use genos_scene::{Floor, Scene, Vec3};

const VIEW: [f32; 2] = [1280.0, 720.0];
const SOLDIER: &str = "assets/source/soldier/dressed_cage.gmesh";

const SOURCE: MeshSource = MeshSource {
    names: genos_scene_program::mesh_view_names,
    revision: genos_scene_program::mesh_view_revision,
    snapshot: genos_scene_program::mesh_view_snapshot,
    pose: genos_scene_program::mesh_view_pose,
    files: genos_scene_program::mesh_view_files,
    open_file: genos_scene_program::mesh_view_open_file,
    checkpoint: genos_scene_program::mesh_view_checkpoint,
    anim: genos_scene_program::mesh_view_anim,
    wear: genos_scene_program::mesh_view_wear,
    weapon: genos_scene_program::mesh_view_weapon,
};

fn viewer(editor: &Editor) -> Value {
    genos_json::parse(&editor.inspect()).expect("json").get("viewer").expect("viewer").clone()
}

fn input(editor: &mut Editor, at: [f32; 2], left: bool, wheel: f32) {
    editor.input(&EditorInput { x: at[0], y: at[1], buttons: [left, false, false], wheel, ..EditorInput::default() }).expect("input");
}

fn click(editor: &mut Editor, at: [f32; 2]) {
    input(editor, at, true, 0.0);
    input(editor, at, false, 0.0);
}

/// The simulated frame step: a debug build paints slowly, so the clip
/// moves on by frames of `DT`, not by real time.
const DT: f32 = 1.0 / 30.0;

/// Play `seconds` of simulated frames of `DT`, then paint once.
fn play(editor: &mut Editor, seconds: f32) {
    let frames = (seconds / DT).round();
    let mut done = 0.0;
    while done < frames {
        editor.advance_viewer(DT);
        done += 1.0;
    }
    let _ = editor.paint();
}

/// Scroll the drawer down until a row with `label` shows.
fn row_of(editor: &mut Editor, label: &str) -> Option<[f32; 2]> {
    for _ in 0..80 {
        if let Some(at) = editor.viewer_row_pixel(label) {
            return Some(at);
        }
        let drawer = editor.viewer_row_pixel("animator").or_else(|| editor.viewer_row_pixel("s")).expect("a drawer row");
        input(editor, drawer, false, -1.0);
    }
    None
}

fn param(name: &str) -> f32 {
    genos_scene_program::mesh_view_anim("dressed_cage", None).into_iter().find(|(p, ..)| p == name).map(|(_, v, ..)| v).expect(name)
}

fn held(state: &Value) -> String {
    let checks = state.get("checks").and_then(Value::as_array).expect("checks");
    let check = checks.iter().find(|c| c.get("name").and_then(Value::as_str) == Some("held")).expect("a held check");
    assert_eq!(check.get("ok").and_then(Value::as_bool), Some(true), "{check:?}");
    check.get("detail").and_then(Value::as_str).unwrap_or_default().to_owned()
}

fn wearing(state: &Value, slot: &str) -> Option<String> {
    let slots = state.get("slots").and_then(Value::as_array).expect("slots");
    let found = slots.iter().find(|s| s.get("name").and_then(Value::as_str) == Some(slot))?;
    found.get("wearing").and_then(Value::as_str).map(str::to_owned)
}

#[test]
fn the_dressed_soldiers_clips_drawer_lists_the_production_animator_and_plays_it() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(SOLDIER);
    if std::fs::read(&file).map_or(true, |bytes| bytes.starts_with(b"version https://git-lfs")) {
        return; // A clone without the LFS bytes has no soldier.
    }
    let floor = Floor { position: Vec3::ZERO, half_x: 6.0, half_z: 6.0, color: [0.6; 3] };
    let mut editor = Editor::new();
    editor.open_scene(Scene::from_lists(floor, Vec::new(), Vec::new(), Vec::new()));
    editor.set_viewport(VIEW);
    editor.set_mesh_source(SOURCE);
    editor.open_file(SOLDIER).expect("the soldier opens");
    assert_eq!(editor.viewer_document(), Some("dressed_cage"));
    let state = viewer(&editor);
    assert!(held(&state).contains("held by socket"), "the rifle is held by the weapon socket");
    assert_eq!(wearing(&state, "weapon").as_deref(), Some("m4_rifle"));

    editor.drive(r#"{"do":"viewer_view","drawer":"clips"}"#).expect("drawer");
    let rows: Vec<String> = viewer(&editor).get("rows").and_then(Value::as_array).expect("rows").iter().filter_map(Value::as_str).map(str::to_owned).collect();
    assert!(rows.get(1).is_some_and(|r| r.contains("animator")), "the animator is the first clip: {:?}", &rows[..rows.len().min(4)]);
    for clip in ["carry", "aim_idle", "walk_f", "aim_walk_f", "crouch_idle", "reload"] {
        assert!(rows.iter().any(|r| r.split_whitespace().nth(1) == Some(clip)), "the production clip sets give {clip}");
    }
    let rest_y = viewer(&editor).get("shown_centre").and_then(Value::as_array).and_then(|c| c.get(1)).and_then(Value::as_f64).expect("centre");

    let animator = editor.viewer_row_pixel("animator").expect("the animator's row");
    click(&mut editor, animator);
    play(&mut editor, 1.0);
    let state = viewer(&editor);
    assert_eq!(state.get("clip").and_then(Value::as_str), Some("animator"));
    assert_eq!(state.get("playing").and_then(Value::as_bool), Some(true));
    assert!(state.get("time").and_then(Value::as_f64).is_some_and(|t| t > 0.5), "the animator plays on: {:?}", state.get("time"));
    assert_eq!(state.get("error"), Some(&Value::Null));

    let crouch = row_of(&mut editor, "crouch 0.00").expect("the crouch slider row");
    click(&mut editor, [crouch[0] + 120.0, crouch[1]]);
    assert!(param("crouch") > 0.8, "pressed near the slider's end the crouch is near full: {}", param("crouch"));
    play(&mut editor, 1.5);
    let crouched_y = viewer(&editor).get("shown_centre").and_then(Value::as_array).and_then(|c| c.get(1)).and_then(Value::as_f64).expect("centre");
    assert!(crouched_y < rest_y - 0.05, "the crouch lowers the soldier: {crouched_y} against {rest_y} at rest");

    editor.drive(r#"{"do":"viewer_view","wear":{"weapon":"pistol"}}"#).expect("wear the pistol");
    play(&mut editor, 0.5);
    let state = viewer(&editor);
    assert_eq!(wearing(&state, "weapon").as_deref(), Some("pistol"));
    assert!(held(&state).contains("held by socket"), "the pistol is held by the weapon socket");
    assert_eq!(state.get("playing").and_then(Value::as_bool), Some(true), "the animator plays on with the pistol");
    assert_eq!(state.get("error"), Some(&Value::Null));
}

#[test]
fn a_saved_mesh_opens_from_the_drawer_on_a_background_frame() {
    const PATH: &str = "crates/meshkernel/tests/fixtures/base_head_2026-12-08.json";
    let mut editor = Editor::new();
    // Isolate the drawer list from other tests sharing the document store.
    editor.set_mesh_source(MeshSource {
        names: Vec::new,
        files: || vec![PATH.to_owned()],
        revision: genos_scene_program::mesh_gpu_revision,
        snapshot: genos_scene_program::mesh_gpu_snapshot,
        ..SOURCE
    });
    editor.prepare_mesh_on_open(|state| (std::thread::current().id(), state.snapshot.faces.len()));
    editor.set_mesh_checks(genos_scene_program::mesh_gpu_checks);
    editor.set_viewer_gpu(true);
    editor.open_browser().expect("drawer");
    let at = editor.viewer_row_pixel(PATH).expect("saved fixture");
    click(&mut editor, at);
    assert_eq!(viewer(&editor).get("loading").and_then(Value::as_str), Some(PATH));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while viewer(&editor).get("loading").and_then(Value::as_str).is_some() {
        assert!(std::time::Instant::now() < deadline, "saved mesh did not open");
        let _ = editor.paint();
        std::thread::yield_now();
    }
    let state = viewer(&editor);
    assert_eq!(state.get("load_error"), Some(&Value::Null));
    let (worker, faces) = editor.take_prepared_mesh::<(std::thread::ThreadId, usize)>().expect("prepared draw");
    assert_ne!(worker, std::thread::current().id());
    assert_eq!(Some(faces), editor.viewer_state().map(|s| s.snapshot.faces.len()));
    assert!(editor.take_prepared_mesh::<(std::thread::ThreadId, usize)>().is_none());
    assert_eq!(editor.viewer_document(), Some("base_head_2026-12-08"));
    assert!(state.get("shown_faces").and_then(Value::as_i64).is_some_and(|n| n > 0));
    assert_eq!(state.get("checks_status").and_then(Value::as_str), Some("deferred"));
    assert_eq!(state.get("checks").and_then(Value::as_array).expect("checks"), []);
    let request = genos_json::parse(r#"{"do":"viewer_view","checks":true}"#).expect("checks request");
    let mut reply = editor.viewer_call(&request).expect("begin checks");
    assert_eq!(reply.get("checks_status").and_then(Value::as_str), Some("pending"));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while reply.get("checks_status").and_then(Value::as_str) == Some("pending") {
        assert!(std::time::Instant::now() < deadline, "checker did not finish");
        let _ = editor.paint();
        reply = editor.viewer_call(&Value::Null).expect("read checks");
    }
    assert_eq!(reply.get("checks_error"), Some(&Value::Null));
    assert_eq!(reply.get("checks_status").and_then(Value::as_str), Some("ready"));
    let rows = reply.get("checks").and_then(Value::as_array).expect("results");
    let names: Vec<_> = rows.iter().filter_map(|row| row.get("name")?.as_str()).collect();
    assert_eq!(names, ["topology", "uv", "skin", "pose", "budget"]);
}
