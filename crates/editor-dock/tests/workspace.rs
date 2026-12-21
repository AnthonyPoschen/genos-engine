//! Mouse and keyboard paths through the full-window editor.
#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::{Editor, EditorInput, EditorKey, PlayMenu};
use genos_json::{parse, Value};
use genos_scene::{Scene, Vec3};

fn demo() -> Editor {
    let mut editor = Editor::workspace();
    editor.open_demo();
    editor.set_scene_name("room");
    editor.set_viewport([1280.0, 720.0]);
    editor.set_camera(Vec3::new(0.0, 2.0, 0.0), 0.0, 0.0, 5.0);
    keys(&mut editor, vec![EditorKey::Clear]);
    editor
}

fn pointer(editor: &mut Editor, x: f32, y: f32, left: bool) {
    editor
        .input(&EditorInput {
            x,
            y,
            buttons: [left, false, false],
            ..EditorInput::default()
        })
        .expect("pointer");
}

fn click(editor: &mut Editor, x: f32, y: f32) {
    pointer(editor, x, y, true);
    pointer(editor, x, y, false);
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
fn play_hides_lamp_and_selection_marks_until_stop() -> Result<(), String> {
    let mut editor = demo();
    editor.set_play_available(true);
    click(&mut editor, 640., 360.);
    let marked = |editor: &mut Editor| {
        let paint = editor.paint();
        let near_lamp = paint.rects.iter().any(|r| (r.x - 640.).abs() < 30. && (r.y - 360.).abs() < 30.);
        (!paint.strokes.is_empty(), near_lamp)
    };
    assert_eq!(marked(&mut editor), (true, true));
    editor.run("play")?;
    assert_eq!(marked(&mut editor), (false, false));
    click(&mut editor, 378., 36.);
    assert_eq!(marked(&mut editor), (true, true));
    Ok(())
}

#[test]
fn play_and_stop_keep_walk_and_block_viewport_edits() -> Result<(), String> {
    let mut editor = demo();
    editor.set_play_available(true);
    editor.drive_on_terrain(r#"{"do":"camera","mode":"walk","speed_mps":20}"#, &|_| Some(10.))?;
    let before = editor.camera();
    click(&mut editor, 378., 36.);
    assert!(editor.playing());
    editor.look_from(Vec3::new(0., 2., 5.), 0., 0.);
    let player = editor.camera();
    click(&mut editor, 640., 360.);
    editor.input(&EditorInput {
        x: 640., y: 360., now_ms: 100, walk: [1., 1., 0.], wheel: 1.,
        ..EditorInput::default()
    })?;
    assert_eq!(editor.selection(), []);
    assert_eq!(editor.camera(), player);
    click(&mut editor, 378., 36.);
    assert_eq!(editor.camera(), before);
    let report = state(&mut editor);
    let camera = report.get("camera").expect("camera");
    assert_eq!(camera.get("mode").and_then(Value::as_str), Some("walk"));
    assert_eq!(camera.get("speed_mps").and_then(Value::as_f64), Some(20.));
    Ok(())
}

#[test]
fn play_owns_right_drags_in_the_viewport_and_yields_escape_to_find() -> Result<(), String> {
    let mut editor = demo();
    click(&mut editor, 640., 360.);
    let selection = editor.selection();
    let before = editor.camera();
    editor.set_play_available(true);
    editor.drive(r#"{"do":"command","id":"play"}"#)?;
    editor.look_from(Vec3::new(1., 3., 5.), 0., 0.);
    let mut drag = EditorInput {
        x: 378., y: 36., buttons: [false, true, false], ..EditorInput::default()
    };
    editor.input(&drag)?;
    assert!(!editor.wants_pointer_lock());
    pointer(&mut editor, 640., 360., false);
    drag.x = 640.;
    drag.y = 360.;
    editor.input(&drag)?;
    assert!(editor.wants_pointer_lock());
    assert_eq!(editor.play_look(), [0.; 2]);
    drag.motion = Some([8., -4.]);
    editor.input(&drag)?;
    let [right, up] = editor.play_look();
    assert!(right > up && up > 0.);
    editor.cancel_play_look();
    assert!(!editor.wants_pointer_lock());
    editor.input(&drag)?;
    assert_eq!(editor.play_look(), [0.; 2]);
    keys(&mut editor, vec![EditorKey::Find]);
    panel(&mut editor, "find");
    keys(&mut editor, vec![EditorKey::Clear]);
    assert!(editor.playing());
    keys(&mut editor, vec![EditorKey::Clear]);
    assert!(editor.playing());
    click(&mut editor, 378., 36.);
    assert!(!editor.playing());
    assert_eq!(editor.selection(), selection);
    assert_eq!(editor.camera(), before);
    Ok(())
}

#[test]
fn play_requires_a_supported_scene_and_a_free_vehicle_camera() -> Result<(), String> {
    let mut editor = demo();
    assert!(editor.run("play").is_err());
    editor.set_play_available(true);
    editor.show_drive(Some((0., true)));
    assert!(editor.run("play").is_err());
    editor.show_drive(None);
    let before = editor.camera();
    editor.run("play")?;
    editor.look_from(Vec3::ZERO, 0., 0.);
    editor.play_failed("Missing terrain".into());
    assert_eq!(editor.camera(), before);
    editor.run("play")?;
    editor.open_scene(editor.scene().clone());
    assert!(!editor.playing());
    assert!(editor.run("play").is_err());
    Ok(())
}

#[test]
fn a_parked_vehicle_prompts_once_and_stays_available_after_the_hint_fades() -> Result<(), String> {
    let mut editor = demo();
    let hint = |editor: &mut Editor| editor.paint().rects.iter().any(|r| r.y > 640.);
    let available = |editor: &mut Editor| {
        state(editor).get("camera").and_then(|c| c.get("vehicle_available")).and_then(Value::as_bool)
    };
    assert_eq!(available(&mut editor), Some(false));
    assert!(!hint(&mut editor));
    editor.set_vehicle_available(true);
    assert!(hint(&mut editor));
    editor.input(&EditorInput { now_ms: 8000, ..EditorInput::default() })?;
    editor.set_vehicle_available(true);
    assert!(!hint(&mut editor));
    assert_eq!(available(&mut editor), Some(true));
    editor.show_drive(Some((0., false)));
    editor.show_drive(None);
    assert!(hint(&mut editor));
    editor.set_vehicle_available(false);
    assert_eq!(available(&mut editor), Some(false));
    Ok(())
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
    click(&mut editor, 425.0, 380.0);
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

fn open_lamp() -> Result<Editor, String> {
    let mut editor = demo();
    editor.agent_tool(&parse(
        r#"{"name":"Lamp","scene":"room","targets":[{"name":"Light 1"}],
        "sliders":[{"field":"brightness","label":"Brightness","min":0,"max":4}]}"#,
    )?)?;
    assert_eq!(editor.selection(), Vec::<genos_scene::SceneHandle>::new());
    click(&mut editor, 640.0, 360.0);
    // Place the object card at (14, 224). The agent preview should expand here.
    pointer(&mut editor, 294.0, 309.0, true);
    pointer(&mut editor, 29.0, 240.0, false);
    click(&mut editor, 100.0, 333.0);
    panel(&mut editor, "preview");
    Ok(editor)
}

fn lamp(scene: &Scene) -> [f32; 3] {
    scene.light_at(0).expect("lamp").color
}

#[test]
fn light_settings_are_built_in_and_reopen_after_a_scene_reload() -> Result<(), String> {
    let mut editor = demo();
    let mut saved = editor.scene().clone();
    let original = lamp(&saved);
    click(&mut editor, 640.0, 360.0);
    editor.run("inspect")?;
    assert!(editor.bill_pixel("Light settings").is_none());
    assert!(editor.bill_pixel("Color").is_some());
    assert!(editor.bill_pixel("Warmth").is_none());
    let [x, y] = editor.bill_pixel("White").ok_or("missing white mode")?;
    click(&mut editor, x, y);
    assert!(editor.bill_pixel("Warmth").is_some());
    assert!(editor.bill_pixel("Color").is_none());
    assert!(editor.take_scene_edits().is_empty());
    let [x,y] = editor.bill_pixel("Brightness").ok_or("missing inline brightness")?;
    click(&mut editor, x, y);
    panel(&mut editor, "inspect");
    check_adjustment(&mut editor, &mut saved, original.map(|v| v * 2.0));
    editor.drive(r#"{"do":"open","label":"Light settings"}"#)?;
    let context = state(&mut editor);
    let tools = context.get("tools").ok_or("no tools")?;
    assert_eq!(tools.get("registered"), Some(&genos_json::array(vec![])));
    let preview = tools.get("preview").ok_or("no preview")?;
    assert_eq!(preview.get("built_in"), Some(&genos_json::bool(true)));
    let sliders = preview.get("sliders").and_then(Value::as_array).ok_or("missing sliders")?;
    assert_eq!(sliders.len(), 2);
    assert_eq!(sliders[0].get("field").and_then(Value::as_str), Some("brightness"));
    assert_eq!(sliders[1].get("field").and_then(Value::as_str), Some("warmth"));
    keys(&mut editor, vec![EditorKey::Clear]);
    panel(&mut editor, "inspect");
    assert!(editor.bill_pixel("Brightness").is_some());
    editor.open_scene(saved);
    editor.drive(r#"{"do":"select_name","name":"Light 1"}"#)?;
    editor.drive(r#"{"do":"open","label":"Light settings"}"#)?;
    panel(&mut editor, "preview");
    assert_eq!(lamp(editor.scene()), original.map(|v| v * 2.0));
    keys(&mut editor, vec![EditorKey::Clear]);
    editor.drive(r#"{"do":"select_name","name":"Solid 1"}"#)?;
    editor.run("inspect")?;
    assert!(editor.bill_pixel("Light settings").is_none());
    assert!(editor.drive(r#"{"do":"open","label":"Light settings"}"#).is_err());
    Ok(())
}

fn check_adjustment(editor: &mut Editor, saved: &mut Scene, expected: [f32; 3]) {
    editor.take_scene_edits().apply(saved).expect("apply edits");
    assert_eq!(lamp(saved), expected);
}

#[test]
fn a_light_saved_at_zero_can_be_turned_on_again() -> Result<(), String> {
    let mut editor = demo();
    let mut saved = editor.scene().clone();
    click(&mut editor, 640.0, 360.0);
    editor.drive(r#"{"do":"open","label":"Light settings"}"#)?;
    click(&mut editor, 32.0, 335.0);
    check_adjustment(&mut editor, &mut saved, [0.0; 3]);
    editor.open_scene(saved.clone());
    editor.drive(r#"{"do":"select_name","name":"Light 1"}"#)?;
    editor.drive(r#"{"do":"open","label":"Light settings"}"#)?;
    assert_eq!(lamp(editor.scene()), [0.0; 3]);
    click(&mut editor, 110.0, 335.0);
    check_adjustment(&mut editor, &mut saved, [1.0; 3]);
    keys(&mut editor, vec![EditorKey::Clear]);
    keys(&mut editor, vec![EditorKey::Undo]);
    check_adjustment(&mut editor, &mut saved, [0.0; 3]);
    Ok(())
}

#[test]
fn the_light_inspector_needs_no_agent_or_pin_and_leaves_custom_tools_alone() -> Result<(), String> {
    let mut editor = demo();
    click(&mut editor, 640.0, 360.0);
    for _ in 0..2 {
        click(&mut editor, 330.0, 380.0);
        panel(&mut editor, "inspect");
        assert!(editor.bill_pixel("Brightness").is_some());
        keys(&mut editor, vec![EditorKey::Clear]);
        panel(&mut editor, "viewport");
    }
    editor.agent_tool(&parse(
        r#"{"name":"Light settings","targets":[{"name":"Light 1"}],
        "sliders":[{"field":"brightness","label":"Gain","min":0,"max":2}]}"#,
    )?)?;
    editor.drive(r#"{"do":"open","label":"Light settings"}"#)?;
    editor.drive(r#"{"do":"preview","action":"discard"}"#)?;
    let context = state(&mut editor);
    let tools = context.get("tools").ok_or("no tools")?;
    let names = genos_json::array(vec![genos_json::string("Light settings")]);
    assert_eq!(tools.get("built_in"), Some(&names));
    assert_eq!(tools.get("matching"), Some(&names));
    editor.drive(r#"{"do":"preview","action":"open","name":"Light settings"}"#)?;
    assert!(editor.drive(r#"{"do":"preview","action":"set","field":"warmth","value":1}"#).is_err());
    Ok(())
}

#[test]
fn agent_control_opens_on_its_target_and_keeps_one_undo_step() -> Result<(), String> {
    let mut editor = open_lamp()?;
    let before = editor.scene().light_at(0).expect("light").color;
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

#[test]
fn close_and_escape_keep_the_adjustment_even_while_viewing_before() -> Result<(), String> {
    for escape in [false, true] {
        let mut editor = open_lamp()?;
        let original = lamp(editor.scene());
        let mut saved = editor.scene().clone();
        click(&mut editor, 188.0, 356.0);
        check_adjustment(&mut editor, &mut saved, original.map(|v| v * 2.0));
        click(&mut editor, 109.0, 397.0);
        if escape {
            keys(&mut editor, vec![EditorKey::Clear]);
        } else {
            click(&mut editor, 335.0, 247.0);
        }
        panel(&mut editor, "viewport");
        assert_eq!(lamp(editor.scene()), original.map(|v| v * 2.0));
        assert!(editor.take_scene_edits().is_empty());
        keys(&mut editor, vec![EditorKey::Undo]);
        assert_eq!(lamp(editor.scene()), original);
        check_adjustment(&mut editor, &mut saved, original);
    }
    Ok(())
}

#[test]
fn releases_save_each_adjustment_and_discard_reverses_both_from_before() -> Result<(), String> {
    let mut editor = open_lamp()?;
    let original = lamp(editor.scene());
    let mut saved = editor.scene().clone();
    let double = original.map(|v| v * 2.0);
    let triple = original.map(|v| v * 3.0);
    pointer(&mut editor, 120.0, 356.0, true);
    pointer(&mut editor, 150.0, 356.0, true);
    assert_ne!(lamp(editor.scene()), original);
    assert!(editor.take_scene_edits().is_empty());
    pointer(&mut editor, 188.0, 356.0, false);
    check_adjustment(&mut editor, &mut saved, double);
    click(&mut editor, 266.0, 356.0);
    check_adjustment(&mut editor, &mut saved, triple);
    click(&mut editor, 109.0, 397.0);
    assert_eq!(lamp(editor.scene()), original);
    assert!(editor.take_scene_edits().is_empty());
    click(&mut editor, 109.0, 468.0);
    panel(&mut editor, "viewport");
    check_adjustment(&mut editor, &mut saved, original);
    assert_eq!(lamp(editor.scene()), original);
    assert!(editor.run("undo").is_err());
    Ok(())
}

#[test]
fn switching_scenes_keeps_the_last_release_but_not_an_unfinished_drag() -> Result<(), String> {
    let mut editor = open_lamp()?;
    let original = lamp(editor.scene());
    let mut saved = editor.scene().clone();
    editor.add_scene("other", editor.scene().clone())?;
    click(&mut editor, 188.0, 356.0);
    check_adjustment(&mut editor, &mut saved, original.map(|v| v * 2.0));
    pointer(&mut editor, 266.0, 356.0, true);
    editor.drive(r#"{"do":"scene_view","name":"other"}"#)?;
    assert_eq!(lamp(editor.scene()), original);
    editor.view_scene("room")?;
    assert_eq!(lamp(editor.scene()), original.map(|v| v * 2.0));
    assert!(editor.take_scene_edits().is_empty());
    keys(&mut editor, vec![EditorKey::Undo]);
    assert_eq!(lamp(editor.scene()), original);
    Ok(())
}

fn open_two_lamps() -> Result<Editor, String> {
    let mut editor = demo();
    let mut scene = editor.scene().clone();
    let mut second = scene.light_at(0).expect("lamp").clone();
    second.color = [0.0, 0.0, 1.0];
    scene.push_light(second);
    editor.open_scene(scene);
    editor.agent_tool(&parse(
        r#"{"name":"Both","targets":[{"name":"Light 1"},{"name":"Light 2"}],
        "sliders":[{"field":"brightness","label":"Brightness","min":0,"max":4}]}"#,
    )?)?;
    editor.drive(r#"{"do":"select_name","name":"Light 1"}"#)?;
    editor.drive(r#"{"do":"preview","action":"open","name":"Both"}"#)?;
    Ok(editor)
}

#[test]
fn switching_targets_updates_only_the_other_lamp() -> Result<(), String> {
    let mut editor = open_two_lamps()?;
    let original = lamp(editor.scene());
    let mut saved = editor.scene().clone();
    click(&mut editor, 188.0, 356.0);
    check_adjustment(&mut editor, &mut saved, original.map(|v| v * 2.0));
    saved.light_at_mut(0).expect("first lamp").color = original;
    click(&mut editor, 109.0, 397.0);
    for (x, to) in [(268.0, [0.0, 0.0, 2.0]), (109.0, [0.0, 0.0, 1.0])] {
        click(&mut editor, x, 297.0);
        check_adjustment(&mut editor, &mut saved, original);
        assert_eq!(saved.light_at(1).expect("second lamp").color, to);
    }
    Ok(())
}

#[test]
fn an_agent_conflict_keeps_the_other_lamp_at_its_last_completed_adjustment() -> Result<(), String> {
    let mut editor = open_two_lamps()?;
    click(&mut editor, 268.0, 297.0);
    click(&mut editor, 188.0, 356.0);
    assert!(!editor.take_scene_edits().is_empty());
    click(&mut editor, 109.0, 397.0);
    let mut incoming = editor.scene().clone();
    let agent_color = [0.1, 0.2, 0.3];
    incoming.light_at_mut(0).expect("first lamp").color = agent_color;
    editor.adopt_scene(incoming);
    assert!(!editor.previewing());
    assert_eq!(lamp(editor.scene()), agent_color);
    assert_eq!(editor.scene().light_at(1).expect("second lamp").color, [0.0, 0.0, 2.0]);
    assert!(editor.take_scene_edits().is_empty());
    Ok(())
}

#[test]
fn closing_a_tool_keeps_the_save_error_visible_until_a_success() -> Result<(), String> {
    let mut editor = open_lamp()?;
    let reason = "room.scene is read-only";
    editor.set_save_error(Some(reason.into()));
    keys(&mut editor, vec![EditorKey::Clear]);
    assert_eq!(state(&mut editor).get("save_error").and_then(Value::as_str), Some(reason));
    editor.set_save_error(None);
    assert_eq!(state(&mut editor).get("save_error"), Some(&Value::Null));
    Ok(())
}

#[test]
fn play_menu_delivers_one_choice_per_press_and_ignores_unavailable_rows() -> Result<(), String> {
    let mut editor = demo();
    editor.set_play_available(true);
    editor.run("play")?;
    let mut menu = PlayMenu {
        title: "Equipment".into(),
        status: "Ready".into(),
        choices: vec!["Scout".into(), "Transport".into()],
        enabled: true,
    };
    editor.show_play_menu(Some(menu.clone()));
    pointer(&mut editor, 1100., 202., true);
    assert_eq!(editor.take_play_choice(), Some(1));
    pointer(&mut editor, 1100., 156., true);
    assert_eq!(editor.take_play_choice(), None);
    pointer(&mut editor, 1100., 156., false);
    click(&mut editor, 1100., 156.);
    assert_eq!(editor.take_play_choice(), Some(0));

    menu.enabled = false;
    editor.show_play_menu(Some(menu.clone()));
    click(&mut editor, 1100., 156.);
    assert_eq!(editor.take_play_choice(), None);
    menu.choices.clear();
    menu.enabled = true;
    editor.show_play_menu(Some(menu));
    click(&mut editor, 1100., 156.);
    assert_eq!(editor.take_play_choice(), None);
    click(&mut editor, 378., 36.);
    assert!(!editor.playing());
    Ok(())
}

#[test]
fn standalone_play_only_draws_and_accepts_project_controls() {
    let viewport = [1280., 720.];
    let pointer = [1100., 156.];
    let (paint, hit) = PlayMenu::game_overlay(None, "", viewport, pointer);
    assert!(paint.is_empty());
    assert_eq!(hit, None);
    let mut menu = PlayMenu {
        title: "Transport".into(),
        status: "Ready".into(),
        choices: vec!["Drive".into()],
        enabled: true,
    };
    let overlay = |menu: &PlayMenu| PlayMenu::game_overlay(Some(menu), "Walk", viewport, pointer);
    assert_eq!(overlay(&menu).1, Some(0));
    menu.enabled = false;
    let (paint, hit) = overlay(&menu);
    assert!(!paint.is_empty());
    assert_eq!(hit, None);
}
