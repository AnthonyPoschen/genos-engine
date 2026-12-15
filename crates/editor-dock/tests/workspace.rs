//! Mouse and keyboard paths through the full-window editor.
#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::{Editor, EditorInput, EditorKey};
use genos_json::{parse, Value};
use genos_scene::Vec3;

fn demo() -> Editor {
    let mut editor = Editor::workspace();
    editor.open_demo();
    editor.set_scene_name("room");
    editor.set_viewport([1280.0, 720.0]);
    editor.set_camera(Vec3::new(0.0, 2.0, 0.0), 0.0, 0.0, 5.0);
    keys(&mut editor, vec![EditorKey::Clear]);
    editor
}

fn click(editor: &mut Editor, x: f32, y: f32) {
    for left in [true, false] {
        editor
            .input(&EditorInput {
                x,
                y,
                buttons: [left, false, false],
                ..EditorInput::default()
            })
            .expect("pointer");
    }
}

fn keys(editor: &mut Editor, keys: Vec<EditorKey>) {
    editor
        .input(&EditorInput {
            keys,
            ..EditorInput::default()
        })
        .expect("keys");
}

fn state(editor: &mut Editor) -> Value {
    editor
        .agent_context(&genos_json::object([]))
        .expect("editor.context")
}

fn panel(editor: &mut Editor, name: &str) {
    assert_eq!(state(editor).get("panel").and_then(Value::as_str), Some(name));
}

#[test]
fn select_inspect_drag_and_return_to_a_clear_view() -> Result<(), String> {
    let mut editor = demo();
    let window = editor.paint().viewport;
    assert_eq!(
        [window.x, window.y, window.w, window.h],
        [0.0, 0.0, 1280.0, 720.0]
    );
    let light = editor.scene().light_handle(0).expect("lamp");
    click(&mut editor, 640.0, 360.0);
    assert_eq!(editor.selection(), [light]);
    click(&mut editor, 330.0, 370.0);
    panel(&mut editor, "inspect");
    keys(&mut editor, vec![EditorKey::Clear]);
    click(&mut editor, 425.0, 370.0);
    panel(&mut editor, "move");
    let before = editor.scene().light_translation(0);
    let from = editor.gizmo_handle_pixel("translate.x").expect("x handle");
    editor.drag_gizmo(from, [from[0] + 55.0, from[1]])?;
    assert!((editor.scene().light_translation(0).x - before.x).abs() > 0.05);
    click(&mut editor, 730.0, 679.0);
    assert_eq!(editor.scene().light_translation(0), before);
    click(&mut editor, 816.0, 679.0);
    panel(&mut editor, "viewport");
    assert_eq!(editor.selection(), [light]);
    keys(&mut editor, vec![EditorKey::Clear]);
    assert_eq!(editor.selection(), Vec::<genos_scene::SceneHandle>::new());
    Ok(())
}

#[test]
fn typing_and_changing_scope_keep_the_camera_still() -> Result<(), String> {
    let mut editor = demo();
    let root = std::env::temp_dir().join(format!("genos-search-scope-{}", std::process::id()));
    std::fs::create_dir_all(root.join("assets")).expect("library");
    std::fs::write(root.join("assets/wall.glb"), "").expect("unused file");
    editor.set_assets_root(&root);
    let before = editor.camera();
    click(&mut editor, 153.0, 36.0);
    panel(&mut editor, "find");
    click(&mut editor, 332.0, 164.0);
    let mut input = vec![EditorKey::Move];
    input.extend("wall".chars().map(EditorKey::Char));
    input.push(EditorKey::Right);
    editor.input(&EditorInput {
        keys: input,
        walk: [1.0, 0.0, 0.0],
        now_ms: 100,
        ..EditorInput::default()
    })?;
    let library = state(&mut editor);
    let find = library.get("find").expect("asset search");
    assert_eq!(find.get("scope").and_then(Value::as_str), Some("assets"));
    assert_eq!(find.get("total").and_then(Value::as_i64), Some(1));
    keys(&mut editor, vec![EditorKey::Enter]);
    panel(&mut editor, "inspect");
    assert_eq!(editor.selection(), Vec::<genos_scene::SceneHandle>::new());
    assert_eq!(
        state(&mut editor).get("asset").and_then(Value::as_str),
        Some("assets/wall.glb")
    );
    keys(&mut editor, vec![EditorKey::Find]);
    keys(&mut editor, vec![EditorKey::Left]);
    assert_eq!(editor.camera(), before);
    let scene = state(&mut editor);
    let find = scene.get("find").expect("scene search");
    assert_eq!(find.get("radius").and_then(Value::as_i64), Some(10));
    assert_eq!(find.get("query").and_then(Value::as_str), Some("wall"));
    keys(&mut editor, vec![EditorKey::Enter]);
    assert_eq!(editor.selection(), [editor.scene().wall_handle(0).expect("wall")]);
    assert!(editor.gliding());
    assert_eq!(state(&mut editor).get("asset"), Some(&Value::Null));
    std::fs::remove_dir_all(root).expect("clean up");
    Ok(())
}

#[test]
fn requests_snapshot_the_subject_and_are_taken_by_id() -> Result<(), String> {
    let mut editor = demo();
    click(&mut editor, 640.0, 360.0);
    click(&mut editor, 530.0, 370.0);
    panel(&mut editor, "ask");
    let mut request = vec![EditorKey::Move, EditorKey::Rotate, EditorKey::Delete];
    request.extend("warmer".chars().map(EditorKey::Char));
    keys(&mut editor, request);
    assert!(editor.drive(r#"{"do":"select_name","name":"Wall 1"}"#).is_err());
    keys(&mut editor, vec![EditorKey::Enter]);
    panel(&mut editor, "viewport");
    let snapshot = state(&mut editor);
    editor.drive(r#"{"do":"select_name","name":"Wall 1"}"#)?;
    let later = state(&mut editor);
    let requests = later.get("requests").and_then(Value::as_array).expect("queue");
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].get("selection"), snapshot.get("selection"));
    assert_ne!(requests[0].get("selection"), later.get("selection"));
    assert_eq!(requests[0].get("text").and_then(Value::as_str), Some("warmer"));
    let ack = parse(r#"{"ack":1}"#)?;
    let cleared = editor.agent_context(&ack)?;
    assert_eq!(cleared.get("requests"), Some(&genos_json::array(vec![])));
    assert!(editor.agent_context(&ack).is_err());
    Ok(())
}

#[test]
fn a_sun_is_searchable_but_never_a_nearby_lamp() -> Result<(), String> {
    let mut editor = demo();
    let mut scene = editor.scene().clone();
    scene.light_at_mut(0).expect("lamp").direction = Vec3::new(0.0, -1.0, 0.0);
    editor.open_scene(scene);
    editor.drive(r#"{"do":"find","query":"sun"}"#)?;
    let context = state(&mut editor);
    let results = context
        .get("find")
        .expect("find")
        .get("rows")
        .and_then(Value::as_array)
        .expect("rows");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].get("meters"), Some(&Value::Null));
    editor.drive(r#"{"do":"find","query":"light","radius":50}"#)?;
    assert_eq!(
        state(&mut editor)
            .get("find")
            .and_then(|f| f.get("total"))
            .and_then(Value::as_i64),
        Some(0)
    );
    Ok(())
}

#[test]
fn agent_control_opens_on_its_target_and_keeps_one_undo_step() -> Result<(), String> {
    let mut editor = demo();
    let before = editor.scene().light_at(0).expect("light").color;
    editor.agent_tool(&parse(
        r#"{"name":"Lamp","scene":"room","targets":[{"name":"Light 1"}],
        "sliders":[{"field":"brightness","label":"Brightness","min":0,"max":4}]}"#,
    )?)?;
    assert_eq!(editor.selection(), Vec::<genos_scene::SceneHandle>::new());
    click(&mut editor, 640.0, 360.0);
    click(&mut editor, 370.0, 384.0);
    panel(&mut editor, "preview");
    assert!(editor.drive(r#"{"do":"ask","text":"do not enqueue"}"#).is_err());
    assert_eq!(
        state(&mut editor).get("requests"),
        Some(&genos_json::array(vec![]))
    );
    click(&mut editor, 188.0, 356.0);
    let preview = editor.scene().light_at(0).expect("preview").color;
    assert_eq!(preview, before.map(|v| v * 2.0));
    click(&mut editor, 109.0, 397.0);
    assert_eq!(editor.scene().light_at(0).expect("before").color, before);
    click(&mut editor, 268.0, 397.0);
    assert_eq!(editor.scene().light_at(0).expect("after").color, preview);
    click(&mut editor, 269.0, 468.0);
    panel(&mut editor, "viewport");
    assert_eq!(editor.scene().light_at(0).expect("kept").color, preview);
    keys(&mut editor, vec![EditorKey::Undo]);
    assert_eq!(editor.scene().light_at(0).expect("undone").color, before);
    Ok(())
}
