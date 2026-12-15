//! The window path: a click through the orbit camera picks, and a gizmo
//! drag writes one undo step that undo puts back.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::{Editor, EditorInput};
use genos_json::Value;
use genos_scene::Vec3;

fn report(editor: &Editor) -> Value {
    genos_json::parse(&editor.inspect()).expect("json")
}

fn click(editor: &mut Editor, at: [f32; 2]) {
    for left in [false, true, false] {
        editor
            .input(&EditorInput {
                x: at[0],
                y: at[1],
                buttons: [left, false, false],
                ..EditorInput::default()
            })
            .expect("input");
    }
}

#[test]
fn a_click_on_the_light_through_the_orbit_camera_selects_it() {
    let mut editor = Editor::new();
    editor.open_demo();
    editor.set_viewport([1280.0, 720.0]);
    let at = editor.project(Vec3::new(0.0, 2.0, 0.0)).expect("light in view");
    click(&mut editor, at);
    let value = report(&editor);
    assert_eq!(value.get("selection_kind").and_then(Value::as_str), Some("light"), "{at:?}");
}

#[test]
fn a_gizmo_drag_is_one_undo_step() {
    let mut editor = Editor::new();
    editor.open_demo();
    editor.set_viewport([1280.0, 720.0]);
    editor.drive(r#"{"do":"select_name","name":"Light 1"}"#).expect("select");
    editor.drive(r#"{"do":"gizmo","mode":"translate"}"#).expect("move");
    let mut reopened = editor.scene().clone();
    assert!(editor.take_scene_edits().is_empty());
    let before = editor.scene().local_transform(editor_handle(&editor)).translation;
    let from = editor.gizmo_handle_pixel("translate.x").expect("x handle on screen");
    editor.drag_gizmo(from, [from[0] + 60.0, from[1]]).expect("drag");
    let after = editor.scene().local_transform(editor_handle(&editor)).translation;
    assert!((after.x - before.x).abs() > 0.05, "x moved {before:?} -> {after:?}");
    assert!((after.y - before.y).abs() < 1e-4 && (after.z - before.z).abs() < 1e-4);
    assert_eq!(report(&editor).get("undo_len").and_then(Value::as_i64), Some(1));
    let edits = editor.take_scene_edits();
    assert_eq!(edits.lines(), [format!("override light 0 x {}", after.x)]);
    edits.apply(&mut reopened).expect("reload drag");
    assert_eq!(reopened.local_transform(editor_handle(&editor)).translation, after);
    editor.run("undo").expect("undo");
    let back = editor.scene().local_transform(editor_handle(&editor)).translation;
    assert_eq!(back.x.to_bits(), before.x.to_bits());
    editor.take_scene_edits().apply(&mut reopened).expect("reload undo");
    assert_eq!(reopened.local_transform(editor_handle(&editor)).translation, before);
    editor.run("redo").expect("redo");
    editor.take_scene_edits().apply(&mut reopened).expect("reload redo");
    assert_eq!(reopened.local_transform(editor_handle(&editor)).translation, after);
    assert!(!editor.paint().rects.is_empty());
}

fn editor_handle(editor: &Editor) -> genos_scene::SceneHandle {
    editor.scene().light_handle(0).expect("light")
}
