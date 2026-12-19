//! Exercise the inspector schema through the same requests used by editor.ui.
use genos_editor_dock::{Editor, EditorInput};
use genos_json::{array, bool as flag, object, parse, string, Value};
use std::{error::Error, fs};

fn call(editor: &mut Editor, request: &str) -> Result<Value, String> {
    editor.ui_call(&parse(request)?)
}

fn page<'a>(config: &'a Value, kind: &str) -> Option<&'a Value> {
    config.get("effective")?.get("inspectors")?.get(kind)
}

#[test]
fn inspect_discovery_describes_a_valid_patch_and_the_selected_kind() -> Result<(), String> {
    let mut editor = Editor::workspace();
    editor.open_demo();
    let config = editor.ui_call(&object([]))?;
    let example = config
        .get("inspector_example")
        .ok_or("missing inspector example")?;
    assert_eq!(editor.ui_call(example)?.get("valid"), Some(&flag(true)));
    let probe = r#"{"action":"bindings","binding":"light.brightness"}"#;
    assert_eq!(
        call(&mut editor, probe)?.get("available"),
        Some(&flag(false))
    );
    editor.drive(r#"{"do":"select_name","name":"Light 1"}"#)?;
    let brightness = call(&mut editor, probe)?;
    assert_eq!(brightness.get("surface"), Some(&string("inspect")));
    assert_eq!(brightness.get("available"), Some(&flag(true)));
    assert_eq!(brightness.get("max").and_then(Value::as_f64), Some(4.));
    assert_eq!(brightness.get("writable"), Some(&flag(false)));
    let mode = call(
        &mut editor,
        r#"{"action":"bindings","binding":"light.mode"}"#,
    )?;
    assert_eq!(mode.get("widgets"), Some(&array(vec![string("segmented")])));
    assert_eq!(
        mode.get("choices"),
        Some(&parse(
            r#"[{"label":"White","value":"white"},{"label":"RGB","value":"rgb"}]"#
        )?)
    );
    let color = call(
        &mut editor,
        r#"{"action":"bindings","binding":"selection.color"}"#,
    )?;
    assert_eq!(
        color
            .get("inspector_widgets")
            .and_then(|widgets| widgets.get("light")),
        Some(&array(vec![string("color"), string("readout")]))
    );
    assert_eq!(editor.ui_call(&object([]))?, config);
    Ok(())
}

#[test]
fn an_invalid_inspector_never_replaces_a_working_page() -> Result<(), String> {
    let mut editor = Editor::workspace();
    let original = call(&mut editor, "{}")?;
    for invalid in [
        r#"{"lights":[]}"#,
        r#"{"light":{}}"#,
        r#"{"light":[{"bind":"missing"}]}"#,
        r#"{"solid":[{"bind":"light.warmth"}]}"#,
        r#"{"wall":[{"bind":"light.mode"}]}"#,
        r#"{"wall":[{"bind":"selection.height","when":{"mode":"white"}}]}"#,
        r#"{"light":[{"bind":"selection.color","when":{"mode":"RGB"}}]}"#,
        r#"{"light":[{"bind":"selection.color","when":{"mode":false}}]}"#,
        r#"{"light":[{"bind":"light.mode","label":" "}]}"#,
        r#"{"light":[{"bind":"light.mode","widget":"toggle"}]}"#,
        r#"{"light":[{"bind":"light.mode","widget":"readout"}]}"#,
        r#"{"light":[{"bind":"light.mode","min":0}]}"#,
        r#"{"wall":[{"bind":"selection.color","widget":"color"}]}"#,
        r#"{"light":[{"bind":"light.brightness","max":5}]}"#,
        r#"{"light":[{"bind":"light.warmth","step":-1}]}"#,
        r#"{"light":[{"bind":"object.tuning","widget":"readout"}]}"#,
        r#"{"light":[{"bind":"object.links","label":"Open"}]}"#,
        r#"{"floor":[{"bind":"selection.half_x","when":{"scene":false}}]}"#,
        r#"{"model":[{"bind":"selection.size"}]}"#,
        r#"{"model":[{"bind":"selection.name","widget":"slider"}]}"#,
        r#"{"light":[{"bind":"selection.color","min":0}]}"#,
    ] {
        let request = object([
            ("action", string("apply")),
            ("patch", object([("inspectors", parse(invalid)?)])),
        ]);
        assert!(editor.ui_call(&request).is_err(), "{invalid}");
        assert_eq!(call(&mut editor, "{}")?, original);
    }
    Ok(())
}

#[test]
fn override_one_kind_clear_it_and_inherit_the_system_page_after_restart(
) -> Result<(), Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("genos-inspect-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let launch = || -> Result<Editor, String> {
        let mut editor = Editor::workspace();
        editor.load_ui(
            Some(dir.join("system.json")),
            Some(dir.join("project.json")),
        )?;
        Ok(editor)
    };
    let mut editor = launch()?;
    let defaults = call(&mut editor, "{}")?;
    let system = parse(
        r#"[{"bind":"selection.y","min":-2,"max":10,"step":0.5},
        {"bind":"selection.color","when":{"scene":"room"}}]"#,
    )?;
    editor.ui_call(&object([
        ("action", string("apply")),
        (
            "patch",
            object([("inspectors", object([("light", system.clone())]))]),
        ),
    ]))?;
    call(&mut editor, r#"{"action":"save","scope":"system"}"#)?;
    call(
        &mut editor,
        r#"{"action":"apply","scope":"project","patch":{"inspectors":{"light":[]}}}"#,
    )?;
    let mut fresh = launch()?;
    let blank = call(&mut fresh, "{}")?;
    assert_eq!(page(&blank, "light"), Some(&array(vec![])));
    assert_eq!(page(&blank, "wall"), page(&defaults, "wall"));
    let session = call(
        &mut fresh,
        r#"{"action":"apply","patch":{"inspectors":{"light":[{"bind":"object.details"}]}}}"#,
    )?;
    assert_eq!(
        page(&session, "light"),
        Some(&parse(r#"[{"bind":"object.details"}]"#)?)
    );
    assert_eq!(call(&mut launch()?, "{}")?, blank);
    call(
        &mut fresh,
        r#"{"action":"apply","scope":"project","patch":{"inspectors":{"light":null}}}"#,
    )?;
    assert_eq!(page(&call(&mut launch()?, "{}")?, "light"), Some(&system));
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn a_live_wall_layout_only_changes_the_wall_and_binds_the_visible_slider() -> Result<(), String> {
    let mut editor = Editor::workspace();
    editor.open_demo();
    editor.set_scene_name("room");
    editor.set_viewport([1280., 720.]);
    let floor = editor.scene().floor_handle();
    let wall = editor.scene().wall_handle(0).ok_or("wall")?;
    let solid = editor.scene().solid_handle(0).ok_or("solid")?;
    editor.select(wall)?;
    editor.run("inspect")?;
    assert!(editor.bill_pixel("Base").is_some());
    call(
        &mut editor,
        r#"{"action":"apply","patch":{"inspectors":{"wall":[
        {"bind":"selection.height","label":"Rise","min":1,"max":7,"step":1},
        {"bind":"selection.base","label":"Offset","when":{"scene":"other"}}
    ]}}}"#,
    )?;
    assert!(editor.bill_pixel("Base").is_none());
    assert!(editor.bill_pixel("Offset").is_none());
    let [x, y] = editor.bill_pixel("Rise").ok_or("missing custom slider")?;
    let before = editor.scene().wall_at(0).ok_or("wall")?.height;
    for down in [true, false] {
        editor.input(&EditorInput {
            x,
            y,
            buttons: [down, false, false],
            ..EditorInput::default()
        })?;
    }
    assert_eq!(
        editor.scene().wall_at(0).ok_or("wall")?.height.to_bits(),
        4_f32.to_bits()
    );
    editor.run("undo")?;
    assert_eq!(
        editor.scene().wall_at(0).ok_or("wall")?.height.to_bits(),
        before.to_bits()
    );
    for (handle, label) in [(floor, "Half depth"), (solid, "Size")] {
        editor.select(handle)?;
        editor.run("inspect")?;
        assert!(editor.bill_pixel(label).is_some());
        assert!(editor.bill_pixel("Rise").is_none());
    }
    Ok(())
}

#[test]
fn light_rows_can_follow_both_scene_and_mode_or_omit_the_switch() -> Result<(), String> {
    let mut editor = Editor::workspace();
    editor.open_demo();
    editor.set_scene_name("room");
    editor.set_viewport([1280., 720.]);
    editor.drive(r#"{"do":"select_name","name":"Light 1"}"#)?;
    editor.drive(r#"{"do":"set_field","field":"color","value":"0 0 1"}"#)?;
    editor.run("inspect")?;
    call(
        &mut editor,
        r#"{"action":"apply","patch":{"inspectors":{"light":[
        {"bind":"light.mode","label":"Source"},
        {"bind":"selection.name","label":"Matching","when":{"mode":"rgb","scene":"room"}},
        {"bind":"selection.name","label":"Wrong mode","when":{"mode":"white","scene":"room"}},
        {"bind":"selection.name","label":"Wrong scene","when":{"mode":"rgb","scene":"elsewhere"}}
    ]}}}"#,
    )?;
    assert!(editor.bill_pixel("Source").is_some());
    assert!(editor.bill_pixel("Matching").is_some());
    assert!(editor.bill_pixel("Wrong mode").is_none());
    assert!(editor.bill_pixel("Wrong scene").is_none());
    call(
        &mut editor,
        r#"{"action":"apply","patch":{"inspectors":{"light":[
        {"bind":"light.brightness","label":"Power"},
        {"bind":"selection.color","label":"Tint"}
    ]}}}"#,
    )?;
    assert!(editor.bill_pixel("Source").is_none());
    assert!(editor.bill_pixel("Power").is_some());
    assert!(editor.bill_pixel("Tint").is_some());
    Ok(())
}

#[test]
fn changing_the_target_during_a_drag_cancels_the_hidden_edit() -> Result<(), String> {
    let mut editor = Editor::workspace();
    editor.open_demo();
    editor.set_scene_name("room");
    editor.set_solid_ids(&[1]);
    editor.set_viewport([1280., 720.]);
    let solid = editor.scene().solid_handle(0).ok_or("solid")?;
    editor.select(solid)?;
    editor.run("inspect")?;
    call(
        &mut editor,
        r#"{"action":"apply","patch":{
            "objects":{"room":{"solid:1":{"tags":["adjustable"]}}},
            "inspectors":{"solid":[
                {"bind":"selection.height","label":"Rise","min":1,"max":7,"when":{"tags":["adjustable"]}},
                {"bind":"selection.height","label":"General"}
            ]}
        }}"#,
    )?;
    let [x, y] = editor.bill_pixel("Rise").ok_or("missing slider")?;
    editor.input(&EditorInput {
        x,
        y,
        buttons: [true, false, false],
        ..EditorInput::default()
    })?;
    call(
        &mut editor,
        r#"{"action":"apply","patch":{"objects":{"room":{"solid:1":null}}}}"#,
    )?;
    assert!(editor.bill_pixel("Rise").is_none());
    assert!(editor.bill_pixel("General").is_some());
    editor.input(&EditorInput {
        x,
        y,
        ..EditorInput::default()
    })?;
    assert!(editor.take_scene_edits().is_empty());
    Ok(())
}
