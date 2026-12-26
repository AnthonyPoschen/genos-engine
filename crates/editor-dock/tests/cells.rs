//! Mark terrain cells for Ask and `editor.context`.
#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::{Editor, EditorInput};
use genos_json::Value;
use genos_scene::Vec3;

fn demo() -> Editor {
    let mut editor = Editor::workspace();
    editor.open_demo();
    editor.set_scene_name("room");
    editor.set_viewport([1280.0, 720.0]);
    editor.set_camera(Vec3::new(128.0, 0.0, 128.0), 0.0, -0.9, 80.0);
    editor
}

fn context(editor: &mut Editor) -> Value {
    editor
        .agent_context(&genos_json::object([]))
        .expect("editor.context")
}

fn marked(editor: &mut Editor) -> Vec<[i64; 2]> {
    context(editor)
        .get("marked_cells")
        .and_then(|marked| marked.get("cells"))
        .and_then(Value::as_array)
        .expect("marked cells")
        .iter()
        .map(|cell| {
            let pair = cell.as_array().expect("cell pair");
            [pair[0].as_i64().expect("x"), pair[1].as_i64().expect("z")]
        })
        .collect()
}

fn click(editor: &mut Editor, x: f32, y: f32, height: &dyn Fn(Vec3) -> Option<f32>) {
    for left in [true, false] {
        editor
            .input_on_terrain(
                &EditorInput {
                    x,
                    y,
                    buttons: [left, false, false],
                    ..EditorInput::default()
                },
                height,
            )
            .expect("pointer");
    }
}

#[test]
fn drive_marks_appear_in_context_and_ask_snapshots() -> Result<(), String> {
    let mut editor = demo();
    editor.set_terrain_cells(Some(256.));
    editor.drive(r#"{"do":"cells","mark":[0,0]}"#)?;
    editor.drive(r#"{"do":"cells","at":[300,10]}"#)?;
    assert_eq!(marked(&mut editor), [[0, 0], [1, 0]]);
    assert_eq!(
        context(&mut editor)
            .get("marked_cells")
            .and_then(|marked| marked.get("cell_m"))
            .and_then(Value::as_f64),
        Some(256.)
    );
    editor.drive(r#"{"do":"ask","text":"raise this ridge"}"#)?;
    let request = context(&mut editor)
        .get("requests")
        .and_then(Value::as_array)
        .and_then(|rows| rows.first())
        .cloned()
        .expect("queued request");
    let snap = request
        .get("marked_cells")
        .and_then(|marked| marked.get("cells"))
        .and_then(Value::as_array)
        .expect("request marks");
    assert_eq!(snap.len(), 2);
    editor.drive(r#"{"do":"cells","mark":[0,0]}"#)?;
    assert_eq!(marked(&mut editor), [[1, 0]]);
    editor.drive(r#"{"do":"cells","clear":true}"#)?;
    assert_eq!(marked(&mut editor), Vec::<[i64; 2]>::new());
    Ok(())
}

#[test]
fn a_ground_click_marks_the_cell_under_the_pointer() {
    let mut editor = demo();
    editor.set_terrain_cells(Some(256.));
    editor.drive(r#"{"do":"cells"}"#).expect("open cells");
    let height = |_: Vec3| Some(0.);
    let [x, y] = editor
        .project(Vec3::new(128.0, 0.0, 128.0))
        .expect("cell centre on screen");
    click(&mut editor, x, y, &height);
    assert_eq!(marked(&mut editor), [[0, 0]]);
    click(&mut editor, x, y, &height);
    assert_eq!(marked(&mut editor), Vec::<[i64; 2]>::new());
}

#[test]
fn marks_need_terrain_and_clear_when_the_scene_changes() -> Result<(), String> {
    let mut editor = demo();
    assert!(editor.drive(r#"{"do":"cells","mark":[0,0]}"#).is_err());
    editor.drive(r#"{"do":"cells"}"#)?;
    let [x, y] = editor
        .project(Vec3::new(128.0, 0.0, 128.0))
        .expect("cell centre on screen");
    click(&mut editor, x, y, &|_| None);
    assert_eq!(marked(&mut editor), Vec::<[i64; 2]>::new());
    editor.set_terrain_cells(Some(256.));
    editor.drive(r#"{"do":"cells","mark":[2,3]}"#)?;
    assert_eq!(marked(&mut editor), [[2, 3]]);
    editor.open_scene(editor.scene().clone());
    editor.set_terrain_cells(Some(256.));
    assert_eq!(marked(&mut editor), Vec::<[i64; 2]>::new());
    Ok(())
}

#[test]
fn marked_cells_draw_on_the_terrain() -> Result<(), String> {
    let mut editor = demo();
    editor.set_terrain_cells(Some(256.));
    editor.drive(r#"{"do":"cells","mark":[0,0]}"#)?;
    let height = |_: Vec3| Some(0.);
    let paint = editor.paint_on_terrain(&height);
    let mark = [1.0f32, 0.78, 0.2].map(f32::to_bits);
    assert!(paint
        .strokes
        .iter()
        .any(|stroke| stroke.color.map(f32::to_bits) == mark));
    Ok(())
}
