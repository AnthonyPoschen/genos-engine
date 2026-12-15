use genos_editor_dock::Editor;
use genos_json::{array, bool as flag, object, parse, string, Value};
use genos_ui::{PanelDropdown, PanelRow, SliderStep};
use std::{error::Error, fs};

fn call(editor: &mut Editor, request: &str) -> Result<Value, String> {
    editor.ui_call(&parse(request)?)
}

#[test]
fn discover_and_configure_color_and_choice_on_each_surface() -> Result<(), String> {
    let mut editor = Editor::workspace();
    let row = PanelRow {
        label: "View".into(),
        dropdown: Some(PanelDropdown::new(
            3,
            0.,
            vec![
                SliderStep {
                    name: "Day".into(),
                    value: 0.,
                },
                SliderStep {
                    name: "Night".into(),
                    value: 1.,
                },
            ],
        )),
        slider: None,
        buttons: vec![],
        checks: vec![],
    };
    editor.set_ui_catalog(vec![("view".into(), row)], vec![]);
    let config = call(&mut editor, "{}")?;
    let example = config
        .get("submenu_example")
        .ok_or("missing submenu example")?;
    assert_eq!(editor.ui_call(example)?.get("valid"), Some(&flag(true)));
    let swatch = config
        .get("effective")
        .and_then(|ui| ui.get("inspectors"))
        .and_then(|pages| pages.get("light"))
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("bind") == Some(&string("selection.color")))
        })
        .ok_or("missing light swatch")?;
    assert_eq!(swatch.get("submenu"), Some(&parse(r#"{"mode":"page"}"#)?));
    let color = call(
        &mut editor,
        r#"{"action":"bindings","binding":"selection.color"}"#,
    )?;
    assert_eq!(
        color.get("widgets"),
        Some(&array(vec![string("readout"), string("color")]))
    );
    assert_eq!(color.get("submenu_widget"), Some(&string("color")));
    let view = call(
        &mut editor,
        r#"{"action":"bindings","binding":"setting.view"}"#,
    )?;
    assert_eq!(view.get("submenu_widget"), Some(&string("choice")));
    call(
        &mut editor,
        r#"{"action":"apply","patch":{
            "components":{
                "swatch":{"bind":"selection.color","widget":"color","submenu":{"side":"left"}},
                "view":{"bind":"setting.view","submenu":{"mode":"floating","side":"right"}},
                "tint":{"surface":"settings","bind":"selection.color","widget":"color",
                    "when":{"kind":"light"},"submenu":{"mode":"attached","side":"below"}},
                "choose":{"surface":"settings","bind":"setting.view","widget":"choice",
                    "submenu":{"mode":"fixed","offset":[-160,32]}}
            },
            "inspectors":{"light":[
                {"bind":"selection.color","submenu":{"mode":"floating","side":"above"}},
                {"bind":"setting.view","submenu":{}}
            ]}
        }}"#,
    )?;
    assert_eq!(editor.ui_keys(), &["view"]);
    assert_eq!(editor.take_ui_actions(), Vec::new());
    Ok(())
}

#[test]
fn invalid_placement_or_incompatible_widget_leaves_the_layout_intact() -> Result<(), String> {
    let mut editor = Editor::workspace();
    let before = call(&mut editor, "{}")?;
    for invalid in [
        "true",
        r#"{"mode":"relative"}"#,
        r#"{"side":"up"}"#,
        r#"{"side":2}"#,
        r#"{"align":"center"}"#,
        r#"{"offset":[5,6]}"#,
        r#"{"mode":"floating","offset":[0,0]}"#,
        r#"{"mode":"page","offset":[0,0]}"#,
        r#"{"mode":"page","side":"right"}"#,
        r#"{"mode":"fixed","side":"auto","offset":[0,0]}"#,
        r#"{"mode":"fixed"}"#,
        r#"{"mode":"fixed","offset":[1]}"#,
        r#"{"mode":"fixed","offset":[1,2,3]}"#,
        r#"{"mode":"fixed","offset":["0",1]}"#,
        r#"{"mode":"fixed","offset":[0,32769]}"#,
        r#"{"mode":"fixed","offset":[-32769,0]}"#,
    ] {
        let row = object([
            ("bind", string("selection.color")),
            ("submenu", parse(invalid)?),
        ]);
        let patch = object([("inspectors", object([("light", array(vec![row]))]))]);
        let err = editor
            .ui_call(&object([("action", string("apply")), ("patch", patch)]))
            .err()
            .ok_or_else(|| format!("accepted {invalid}"))?;
        assert!(
            err.contains("inspectors.light[0] submenu"),
            "{invalid} returned {err}"
        );
    }
    for invalid in [
        r#"{"components":{"bad":{"bind":"selection.color","submenu":{}}}}"#,
        r#"{"components":{"bad":{"bind":"selection.color","widget":"color","when":{"kind":"wall"}}}}"#,
        r#"{"components":{"bad":{"bind":"selection.y","submenu":{"side":"right"}}}}"#,
        r#"{"inspectors":{"light":[{"bind":"light.mode","submenu":{}}]}}"#,
        r#"{"inspectors":{"light":[{"bind":"selection.color","widget":"readout","submenu":{}}]}}"#,
    ] {
        let request = object([("action", string("apply")), ("patch", parse(invalid)?)]);
        assert!(editor.ui_call(&request).is_err(), "{invalid}");
    }
    assert_eq!(call(&mut editor, "{}")?, before);
    Ok(())
}

#[test]
fn project_overrides_one_submenu_field_across_restarts() -> Result<(), Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("genos-submenu-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let system = dir.join("system.json");
    let project = dir.join("project.json");
    fs::write(
        &system,
        r#"{"components":{"lamp":{"bind":"selection.color","widget":"color",
        "submenu":{"mode":"floating","side":"left"}}}}"#,
    )?;
    let launch = || -> Result<Editor, String> {
        let mut editor = Editor::workspace();
        editor.load_ui(Some(system.clone()), Some(project.clone()))?;
        Ok(editor)
    };
    let mut editor = launch()?;
    call(
        &mut editor,
        r#"{"action":"apply","patch":{"components":{"lamp":{"submenu":{"side":"below"}}}}}"#,
    )?;
    call(&mut editor, r#"{"action":"save","scope":"project"}"#)?;
    assert_eq!(
        parse(&fs::read_to_string(&project)?)?,
        parse(r#"{"components":{"lamp":{"submenu":{"side":"below"}}}}"#)?
    );
    let fresh = call(&mut launch()?, "{}")?;
    let menu = fresh
        .get("effective")
        .and_then(|ui| ui.get("components"))
        .and_then(|components| components.get("lamp"))
        .and_then(|lamp| lamp.get("submenu"));
    assert_eq!(menu, Some(&parse(r#"{"mode":"floating","side":"below"}"#)?));
    // A project can switch placement even when its system definition
    // supplies an otherwise incompatible side.
    call(
        &mut editor,
        r#"{"action":"apply","scope":"project","patch":{"components":{"lamp":{"submenu":{"mode":"fixed","offset":[320,40]}}}}}"#,
    )?;
    let fixed = call(&mut launch()?, "{}")?;
    let placement = |v: &Value| v.get("components")?.get("lamp")?.get("submenu").cloned();
    assert_eq!(
        fixed.get("effective").and_then(placement),
        Some(parse(r#"{"mode":"fixed","offset":[320,40]}"#)?)
    );
    let origins = fixed
        .get("layers")
        .and_then(|v| v.get("origins"))
        .and_then(placement)
        .ok_or("missing origins")?;
    assert!(origins.get("side").is_none());
    assert_eq!(origins.get("offset"), Some(&string("project")));
    call(
        &mut editor,
        r#"{"action":"apply","patch":{"components":{"lamp":{"submenu":{"mode":"attached"}}}}}"#,
    )?;
    assert_eq!(
        call(&mut editor, "{}")?
            .get("effective")
            .and_then(placement),
        Some(parse(r#"{"mode":"attached"}"#)?)
    );
    fs::remove_dir_all(dir)?;
    Ok(())
}
