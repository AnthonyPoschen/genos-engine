//! Live tuning: an agent exposes values, anyone changes them, and the session
//! ends by lock-in (one recorded change) or discard (the scene as it was).

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::{Editor, EditorInput};
use genos_json::Value;
use genos_scene::{set_parent, Floor, Light, Scene, Shape, Solid, Vec3, Wall};

const VIEW: [f32; 2] = [1280.0, 720.0];

fn solid(x: f32, z: f32, size: f32, height: f32) -> Solid {
    Solid {
        shape: Shape::Square,
        position: Vec3::new(x, 0.0, z),
        size,
        height,
        color: [0.2, 0.6, 0.3],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    }
}

/// Solid 0 and 1 stand on the floor. Solid 2 is a child of the wall.
fn demo() -> Editor {
    let wall = Wall {
        position: Vec3::new(2.0, 0.0, 0.0),
        half_x: 0.2,
        half_z: 2.0,
        height: 3.0,
        base: 0.0,
        color: [0.8, 0.8, 0.8],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    };
    let light = Light {
        position: Vec3::new(0.0, 2.0, 0.0),
        color: [1.0; 3],
        direction: Vec3::ZERO,
    };
    let floor = Floor {
        position: Vec3::ZERO,
        half_x: 4.0,
        half_z: 4.0,
        color: [0.6; 3],
    };
    let mut scene = Scene::from_lists(
        floor,
        vec![wall],
        vec![
            solid(-1.0, 1.0, 1.0, 2.0),
            solid(-1.5, -1.5, 1.0, 1.0),
            solid(0.0, 1.0, 1.0, 1.0),
        ],
        vec![light],
    );
    let parent = scene.wall_handle(0).expect("wall");
    let child = scene.solid_handle(2).expect("child");
    set_parent(&mut scene, child, parent).expect("parent");
    let mut editor = Editor::new();
    editor.open_scene(scene);
    editor.set_viewport(VIEW);
    editor
}


fn field(editor: &Editor, name: &str, field: &str) -> String {
    let handle = editor.scene().solid_handle(name.trim_start_matches("Solid ").parse::<usize>().expect("index") - 1);
    editor.scene().get_field(handle.expect("solid"), field).expect("field")
}

fn undo_len(editor: &Editor) -> i64 {
    let report = genos_json::parse(&editor.inspect()).expect("json");
    report.get("undo_len").and_then(Value::as_i64).expect("undo_len")
}

fn open(editor: &mut Editor) {
    editor
        .drive(
            r#"{"do":"tune_open","name":"push","values":[{"object":"Solid 1","field":"x"},{"object":"Solid 2","field":"color"}]}"#,
        )
        .expect("open");
}

fn tune(editor: &mut Editor, object: &str, field: &str, value: &str) {
    editor
        .drive(&format!(r#"{{"do":"tune_set","name":"push","object":"{object}","field":"{field}","value":"{value}"}}"#))
        .expect("tune");
}

#[test]
fn discard_leaves_the_scene_as_it_was_and_the_record_empty() {
    let mut editor = demo();
    let x = field(&editor, "Solid 1", "x");
    let color = field(&editor, "Solid 2", "color");
    open(&mut editor);
    tune(&mut editor, "Solid 1", "x", "2.5");
    tune(&mut editor, "Solid 1", "x", "-0.75");
    tune(&mut editor, "Solid 2", "color", "0.1 0.2 0.9");
    assert_ne!(field(&editor, "Solid 1", "x"), x, "the value follows the tuning");
    assert_eq!(undo_len(&editor), 3);
    editor.drive(r#"{"do":"tune_discard","name":"push"}"#).expect("discard");
    assert_eq!(field(&editor, "Solid 1", "x"), x);
    assert_eq!(field(&editor, "Solid 2", "color"), color);
    assert_eq!(undo_len(&editor), 0, "a discarded session leaves nothing to undo");
    assert!(editor.drive(r#"{"do":"tune_discard","name":"push"}"#).is_err(), "the session is closed");
}

#[test]
fn lock_in_is_one_recorded_change_and_one_undo_reverses_it() {
    let mut editor = demo();
    let x = field(&editor, "Solid 1", "x");
    let color = field(&editor, "Solid 2", "color");
    open(&mut editor);
    tune(&mut editor, "Solid 1", "x", "2.5");
    tune(&mut editor, "Solid 1", "x", "-0.75");
    tune(&mut editor, "Solid 2", "color", "0.1 0.2 0.9");
    let tuned = field(&editor, "Solid 1", "x");
    editor.drive(r#"{"do":"tune_lock","name":"push"}"#).expect("lock");
    assert_eq!(undo_len(&editor), 1, "the whole session is one change");
    assert_eq!(field(&editor, "Solid 1", "x"), tuned, "locked values stay");
    editor.drive(r#"{"do":"command","id":"undo"}"#).expect("undo");
    assert_eq!(field(&editor, "Solid 1", "x"), x);
    assert_eq!(field(&editor, "Solid 2", "color"), color);
}

#[test]
fn the_session_names_who_changed_each_value() {
    let mut editor = demo();
    open(&mut editor);
    editor.tune_set("push", "Solid 1", "x", "1.5").expect("a person tunes");
    tune(&mut editor, "Solid 2", "color", "0.1 0.2 0.9");
    let report = genos_json::parse(&editor.inspect()).expect("json");
    let session = &report.get("tuning").and_then(Value::as_array).expect("tuning")[0];
    let by: Vec<(String, String)> = session
        .get("values")
        .and_then(Value::as_array)
        .expect("values")
        .iter()
        .map(|v| {
            let text = |key: &str| v.get(key).and_then(Value::as_str).expect("text").to_string();
            (text("field"), text("by"))
        })
        .collect();
    assert_eq!(by, [("x".to_string(), "you".to_string()), ("color".to_string(), "an agent".to_string())]);
}

#[test]
fn a_value_not_in_the_session_or_a_bad_field_is_refused() {
    let mut editor = demo();
    open(&mut editor);
    assert!(editor.tune_set("push", "Solid 3", "x", "1").is_err());
    assert!(editor.tune_set("later", "Solid 1", "x", "1").is_err());
    assert!(editor
        .drive(r#"{"do":"tune_open","name":"bad","values":[{"object":"Solid 1","field":"nope"}]}"#)
        .is_err());
}

fn pointer(editor: &mut Editor, at: [f32; 2], down: bool) {
    editor
        .input(&EditorInput { x: at[0], y: at[1], buttons: [down, false, false], ..EditorInput::default() })
        .expect("input");
}

#[test]
fn a_person_drags_a_tuned_value_in_the_panel_and_locks_it_in() {
    let mut editor = demo();
    editor.set_viewport(VIEW);
    let x = field(&editor, "Solid 1", "x");
    editor
        .tune_open("push", &[("Solid 1".to_string(), "x".to_string())])
        .expect("open");
    let rows: Vec<String> = {
        let report = genos_json::parse(&editor.inspect()).expect("json");
        report
            .get("bill")
            .and_then(Value::as_array)
            .expect("bill")
            .iter()
            .filter_map(|row| row.get("label").and_then(Value::as_str).map(str::to_string))
            .collect()
    };
    assert_eq!(rows, ["Tune", "x", "Lock in", "Discard"], "the panel leads the selection panel");
    editor.run("inspect").expect("inspect");
    let at = editor.bill_pixel("x").expect("value row");
    let mut reopened = editor.scene().clone();
    pointer(&mut editor, at, false);
    pointer(&mut editor, at, true);
    pointer(&mut editor, [at[0] + 50.0, at[1]], true);
    assert!(editor.take_scene_edits().is_empty(), "still dragging");
    pointer(&mut editor, [at[0] + 50.0, at[1]], false);
    editor.take_scene_edits().apply(&mut reopened).expect("reload tuning");
    assert_eq!(reopened.solid(0).position, editor.scene().solid(0).position);
    let moved: f64 = field(&editor, "Solid 1", "x").parse().expect("number");
    let before: f64 = x.parse().expect("number");
    assert!((moved - before - 1.0).abs() < 0.01, "50 px moved the value 1.0: {before} to {moved}");
    let by: Vec<String> = {
        let report = genos_json::parse(&editor.inspect()).expect("json");
        let session = &report.get("tuning").and_then(Value::as_array).expect("tuning")[0];
        session
            .get("values")
            .and_then(Value::as_array)
            .expect("values")
            .iter()
            .filter_map(|v| v.get("by").and_then(Value::as_str).map(str::to_string))
            .collect()
    };
    assert_eq!(by, ["you"]);
    let lock = editor.bill_pixel("Lock in").expect("lock row");
    pointer(&mut editor, lock, false);
    pointer(&mut editor, lock, true);
    pointer(&mut editor, lock, false);
    assert_eq!(undo_len(&editor), 1, "the lock folded the drag into one change");
    let at = editor.bill_pixel("Tune");
    assert!(at.is_none(), "the panel goes with the session");
}
