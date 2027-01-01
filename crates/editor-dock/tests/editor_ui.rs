//! The same binding should work through discovery, a saved control, and the pointer.
use genos_editor_dock::{Editor, EditorInput};
use genos_json::{bool as flag, int, object, parse, string, Value};
use genos_ui::{Action, PanelCheck, PanelDropdown, PanelRow, PanelSlider, SliderStep};
use std::{error::Error, fs};

fn demo() -> Editor {
    let mut editor = Editor::workspace();
    editor.open_demo();
    editor.set_scene_name("room");
    editor.set_viewport([1280., 720.]);
    editor
}
fn call(editor: &mut Editor, args: &str) -> Result<Value, String> {
    editor.ui_call(&parse(args)?)
}
fn pointer(editor: &mut Editor, x: f32, y: f32, down: bool) -> Result<(), String> {
    editor.input(&EditorInput {
        x,
        y,
        buttons: [down, false, false],
        ..EditorInput::default()
    })
}
fn click(editor: &mut Editor, x: f32, y: f32) -> Result<(), String> {
    pointer(editor, x, y, true)?;
    pointer(editor, x, y, false)
}

#[test]
fn discovery_and_validation_never_write_or_run_a_command() -> Result<(), String> {
    let mut e = demo();
    let probe = r#"{"action":"bindings","binding":"selection.height"}"#;
    assert_eq!(call(&mut e, probe)?.get("available"), Some(&flag(false)));
    e.drive(r#"{"do":"select_name","name":"Solid 1"}"#)?;
    assert_eq!(call(&mut e, probe)?.get("available"), Some(&flag(true)));
    let unknown = call(&mut e, r#"{"action":"bindings","binding":"editor.record"}"#)?;
    assert_eq!(unknown.get("widgets"), Some(&Value::Array(vec![])));
    assert!(unknown.get("reason").and_then(Value::as_str).is_some());
    let original = e.scene().clone();
    let config = call(&mut e, "{}")?;
    for bad in [
        r#"{"action":"write","binding":"scene.name","value":"other"}"#,
        r#"{"action":"write","binding":"selection.height","value":-1}"#,
        r#"{"action":"write","binding":"editor.record"}"#,
        r#"{"action":"apply","patch":{"components":{"a":{"bind":"editor.ask","widget":"slider"}}}}"#,
        r#"{"action":"apply","patch":{"components":{"b":{"bind":"scene.name","widget":"toggle"}}}}"#,
        r#"{"action":"apply","patch":{"components":{"a":{"bind":"selection.x","min":5,"max":1}}}}"#,
        r#"{"action":"apply","patch":{"theme":{"accent":"blue"}}}"#,
        r#"{"action":"apply","scope":"engine","patch":{"components":{}}}"#,
        r#"{"action":"apply","patch":{"panels":{"preview":{"width":-5}}}}"#,
        r#"{"action":"save"}"#,
    ] {
        assert!(call(&mut e, bad).is_err(), "{bad}");
    }
    let valid = call(
        &mut e,
        r#"{"action":"validate","patch":{"components":{"ask":{"bind":"editor.ask"}}}}"#,
    )?;
    assert_eq!(valid.get("valid"), Some(&flag(true)));
    assert_eq!(call(&mut e, "{}")?, config);
    assert_eq!(e.scene(), &original);
    call(
        &mut e,
        r#"{"action":"write","binding":"selection.height","value":3}"#,
    )?;
    assert_eq!(call(&mut e, probe)?.get("value"), Some(&int(3)));
    assert!(e.take_scene_edits().is_empty());
    e.run("undo_agent")?;
    assert_eq!(e.scene(), &original);
    Ok(())
}

#[test]
fn a_saved_control_resolves_the_live_selection_and_persists_one_human_step(
) -> Result<(), Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("genos-ui-control-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let system = dir.join("system.json");
    let project = dir.join("project.json");
    let mut e = demo();
    e.load_ui(Some(system.clone()), Some(project.clone()))?;
    call(
        &mut e,
        r##"{"action":"apply","patch":{"theme":{"accent":"#FFCC99"},"components":{
        "raise":{"bind":"selection.y","x":800,"y":85,"width":232,"label":"Height",
          "min":0,"max":10,"step":0.5,"when":{"kind":"light","scene":"room"}}}}}"##,
    )?;
    assert!(!system.exists());
    call(&mut e, r#"{"action":"save","scope":"system"}"#)?;
    call(
        &mut e,
        r#"{"action":"apply","scope":"project","patch":{"components":{"raise":{"x":944}}}}"#,
    )?;
    let mut fresh = demo();
    fresh.load_ui(Some(system), Some(project.clone()))?;
    assert_eq!(
        parse(&fs::read_to_string(project)?)?,
        parse(r#"{"components":{"raise":{"x":944}}}"#)?
    );
    let mut scene = fresh.scene().clone();
    fresh.drive(r#"{"do":"select_name","name":"Light 1"}"#)?;
    pointer(&mut fresh, 980., 128., true)?;
    pointer(&mut fresh, 1020., 128., true)?;
    assert!(fresh.take_scene_edits().is_empty());
    pointer(&mut fresh, 1110., 128., false)?;
    let actual = fresh.scene().light_translation(0);
    assert!((actual.y - 7.5).abs() < 1e-5);
    let before = scene.light_translation(0);
    fresh.take_scene_edits().apply(&mut scene)?;
    assert_eq!(scene.light_translation(0), actual);
    fresh.run("undo")?;
    assert_eq!(fresh.scene().light_translation(0), before);
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn component_visibility_and_panel_position_govern_pointer_hits() -> Result<(), String> {
    let mut e = demo();
    call(
        &mut e,
        r#"{"action":"apply","patch":{
        "panels":{"toolbar":{"x":488,"y":102}},
        "components":{"ask":{"bind":"editor.ask","x":920,"y":74,"width":240,"when":{"kind":"light"}}}
    }}"#,
    )?;
    click(&mut e, 976., 96.)?;
    assert_ne!(
        e.agent_context(&object([]))?.get("panel"),
        Some(&string("ask"))
    );
    e.drive(r#"{"do":"select_name","name":"Light 1"}"#)?;
    click(&mut e, 976., 96.)?;
    assert_eq!(
        e.agent_context(&object([]))?.get("panel"),
        Some(&string("ask"))
    );
    e.run("viewport")?;
    click(&mut e, 625., 125.)?;
    assert_eq!(
        e.agent_context(&object([]))?.get("panel"),
        Some(&string("find"))
    );
    Ok(())
}

#[test]
fn group_membership_controls_both_floating_buttons_and_settings_rows() -> Result<(), String> {
    let mut e = demo();
    e.set_solid_ids(&[1]);
    call(
        &mut e,
        r#"{"action":"apply","patch":{
            "objects":{"room":{"solid:1":{"groups":["platforms"]}}},
            "components":{
                "ask":{"bind":"editor.ask","x":920,"y":74,"when":{"groups":["platforms"]}},
                "rise":{"surface":"settings","bind":"selection.y","label":"Platform height",
                    "when":{"groups":["platforms"]}}
            }
        }}"#,
    )?;
    for (selection, visible) in [("Light 1", false), ("Solid 1", true)] {
        e.drive(&format!(r#"{{"do":"select_name","name":"{selection}"}}"#))?;
        e.run("settings")?;
        let has_row = e
            .debug_widgets()
            .iter()
            .any(|w| w.text == "Platform height");
        assert_eq!(has_row, visible);
        e.run("viewport")?;
        click(&mut e, 976., 96.)?;
        let asked = e.agent_context(&object([]))?.get("panel") == Some(&string("ask"));
        assert_eq!(asked, visible);
    }
    Ok(())
}

#[test]
fn live_setting_widgets_send_only_typed_actions_using_the_current_menu_ids() -> Result<(), String> {
    let mut e = demo();
    let row = PanelRow {
        label: "View".into(),
        buttons: vec![],
        slider: None,
        dropdown: None,
        checks: vec![],
    };
    let switch = |id| PanelRow {
        checks: vec![PanelCheck {
            id,
            text: "Fog".into(),
            on: false,
        }],
        ..row.clone()
    };
    let choices = vec![
        SliderStep {
            value: 3.,
            name: "A".into(),
        },
        SliderStep {
            value: 4.,
            name: "B".into(),
        },
    ];
    let select = PanelRow {
        dropdown: Some(PanelDropdown::new(8, 3., choices)),
        ..row.clone()
    };
    let number = PanelRow {
        slider: Some(PanelSlider::range(9, 1., 0., 5., 0.5, "1")),
        ..row.clone()
    };
    e.set_ui_catalog(
        vec![
            ("fog".into(), switch(6)),
            ("view".into(), select.clone()),
            ("rate".into(), number.clone()),
        ],
        vec![("unavailable".into(), "not in this scene".into())],
    );
    call(
        &mut e,
        r#"{"action":"apply","patch":{"components":{
        "fog":{"bind":"setting.fog","x":777,"y":120},
        "view":{"bind":"setting.view","x":777,"y":174},
        "rate":{"bind":"setting.rate","x":777,"y":228}}}}"#,
    )?;
    assert_eq!(e.ui_keys(), &["fog", "rate", "view"]);
    e.refresh_ui_rows(vec![
        ("fog".into(), switch(7)),
        ("view".into(), select),
        ("rate".into(), number),
    ]);
    click(&mut e, 870., 143.)?;
    click(&mut e, 870., 198.)?;
    click(&mut e, 905., 266.)?;
    assert_eq!(
        e.take_ui_actions(),
        vec![
            Action::Toggle { id: 7, on: true },
            Action::Select { id: 8, value: 4. },
            Action::Slide { id: 9, value: 2.5 }
        ]
    );
    assert!(call(
        &mut e,
        r#"{"action":"write","binding":"setting.rate","value":2.3}"#
    )
    .is_err());
    assert!(call(
        &mut e,
        r#"{"action":"write","binding":"setting.view","value":2}"#
    )
    .is_err());
    assert_eq!(e.take_ui_actions(), Vec::new());
    Ok(())
}

#[test]
fn a_project_can_add_a_contextual_settings_row_without_a_floating_control() -> Result<(), Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("genos-settings-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let project = dir.join("editor.json");
    let mut editor = demo();
    editor.load_ui(None, Some(project.clone()))?;
    assert!(call(&mut editor, r#"{"action":"validate","patch":{"components":{
        "bad":{"surface":"other","bind":"selection.y"}}}}"#).is_err());
    call(&mut editor, r#"{"action":"apply","scope":"project","patch":{"components":{
        "height":{"surface":"settings","bind":"selection.y","label":"Lamp height",
        "when":{"kind":"light"},"min":0,"max":10,"step":0.5}
    }}}"#)?;
    let mut fresh = demo();
    fresh.load_ui(None, Some(project))?;
    fresh.run("settings")?;
    assert!(fresh.debug_widgets().iter().all(|w| w.text != "Lamp height"));
    fresh.run("viewport")?;
    fresh.drive(r#"{"do":"select_name","name":"Light 1"}"#)?;
    assert_eq!(fresh.debug_widgets(), vec![]);
    fresh.run("settings")?;
    let row = fresh.debug_widgets().into_iter().find(|w| w.text == "Lamp height").ok_or("missing settings slider")?;
    let y = row.y + row.h / 2.;
    pointer(&mut fresh, row.x + 18., y, true)?;
    pointer(&mut fresh, row.x + row.w / 2., y, true)?;
    assert!(fresh.take_scene_edits().is_empty());
    pointer(&mut fresh, row.x + row.w / 2., y, false)?;
    assert!((fresh.scene().light_translation(0).y - 5.).abs() < 0.01);
    assert!(!fresh.take_scene_edits().is_empty());
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn rendering_menu_selects_aa_and_discloses_a_locked_launch_override() -> Result<(), String> {
    use genos_ui::{PanelBlock, PanelTab, PanelTabs};
    let mut editor = demo();
    editor.show_debug(
        vec![PanelBlock::Tabs(PanelTabs {
            id: 1,
            tabs: vec![PanelTab {
                id: 2,
                title: "Features".into(),
                blocks: vec![],
            }],
        })],
        None,
        None,
    );
    editor.drive(r#"{"do":"workspace","panel":"settings"}"#)?;
    let press = |editor: &mut Editor, name: &str| {
        let [x, y] = editor.debug_widgets().into_iter()
            .find(|widget| widget.text == name)
            .ok_or_else(|| format!("missing {name}"))?.centre();
        click(editor, x, y)
    };
    press(&mut editor, "Rendering")?;
    press(&mut editor, "TAA 8x")?;
    for (name, code) in [
        ("Off", "off"),
        ("FXAA", "fxaa"),
        ("TAA 2x", "taa2x"),
        ("TAA 4x", "taa4x"),
        ("TAA 8x", "taa8x"),
    ] {
        press(&mut editor, name)?;
        assert_eq!(editor.antialias(), code);
        press(&mut editor, "Anti-aliasing")?;
    }
    press(&mut editor, "TAA 4x")?;
    editor.force_antialias(Some("dlaa"));
    press(&mut editor, "DLAA (--aa)")?;
    assert!(editor.debug_widgets().iter().all(|w| w.text != "FXAA"));
    editor.force_antialias(None);
    press(&mut editor, "TAA 4x")?;
    Ok(())
}

#[test]
fn preview_settings_use_the_native_tree_and_return_the_selected_value() -> Result<(), String> {
    use genos_editor_dock::DebugEvent;
    use genos_ui::{PanelBlock, PanelTab, PanelTabs};
    let mut editor = demo();
    let row = PanelRow {
        label: "Weather".into(),
        buttons: vec![],
        checks: vec![],
        slider: None,
        dropdown: Some(PanelDropdown::new(87, 0., vec![
            SliderStep { name: "Clear".into(), value: 0. },
            SliderStep { name: "Fog".into(), value: 1. },
        ])),
    };
    editor.show_debug(vec![PanelBlock::Tabs(PanelTabs {
        id: 85,
        tabs: vec![PanelTab {
            id: 86,
            title: "Environment".into(),
            blocks: vec![PanelBlock::Rows(vec![row])],
        }],
    })], None, None);
    let press = |editor: &mut Editor, name: &str| {
        let [x, y] = editor.debug_widgets().into_iter()
            .find(|w| w.text == name).ok_or_else(|| format!("missing {name}"))?.centre();
        click(editor, x, y)
    };
    assert!(editor.open_settings_page(99).is_err());
    editor.open_settings_page(86)?;
    press(&mut editor, "Back")?;
    press(&mut editor, "Environment")?;
    press(&mut editor, "Weather")?;
    press(&mut editor, "Fog")?;
    assert!(editor.take_debug_events().contains(&DebugEvent::Act(Action::Select { id: 87, value: 1. })));
    Ok(())
}
