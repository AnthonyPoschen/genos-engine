use super::Editor;
use genos_json::{parse, Value};
use std::fs;

const OPEN: &str = r#"{"do":"preview","action":"open","name":"Cover"}"#;
const SLIDERS: &str = r#"[{"label":"Height","field":"height","min":0.2,"max":8}]"#;

fn yard(ids: &[u64]) -> Result<Editor, String> {
    let mut editor = Editor::workspace();
    editor.open_demo();
    let mut scene = editor.scene().clone();
    for _ in 1..ids.len() {
        scene.push_solid(scene.solid_at(0).ok_or("solid")?.clone());
    }
    editor.open_scene(scene);
    editor.set_scene_name("yard");
    editor.set_solid_ids(ids);
    Ok(editor)
}

fn offer(conditions: &str) -> Result<Value, String> {
    parse(&format!(
        r#"{{"name":"Cover",{conditions},"sliders":{SLIDERS}}}"#
    ))
}

fn choose(editor: &mut Editor, index: usize) -> Result<bool, String> {
    editor.select(editor.scene().solid_handle(index).ok_or("solid")?)?;
    let state = editor.workspace_context();
    let names = state
        .get("tools")
        .and_then(|v| v.get("matching"))
        .and_then(Value::as_array)
        .ok_or("missing matching tools")?;
    Ok(names.iter().any(|s| s.as_str() == Some("Cover")))
}

#[test]
fn group_preview_edits_only_matching_members_and_rechecks_membership() -> Result<(), String> {
    let mut e = yard(&[1, 3, 7, 11])?;
    e.ui_call(&parse(
        r#"{"action":"apply","patch":{"objects":{"yard":{
        "solid:1":{"groups":["West"],"tags":["stone","low"],"components":["Cover"]},
        "solid:3":{"groups":["West"],"tags":["stone"],"components":["Cover"]},
        "solid:7":{"groups":["East"],"tags":["low","stone"],"components":["Cover","Health"]},
        "solid:11":{"groups":["East"],"tags":["low","stone"]}
    }}}}"#,
    )?)?;
    e.agent_tool(&offer(r#""when":{"kind":"solid","groups":["East","West"],"tags":["low","stone"],"components":["Cover"]}"#)?)?;
    assert!(!choose(&mut e, 1)?);
    assert!(!choose(&mut e, 3)?);
    assert!(choose(&mut e, 2)?);
    assert!(choose(&mut e, 0)?);
    e.drive(OPEN)?;
    e.drive(r#"{"do":"preview","action":"set","field":"height","value":5}"#)?;
    let heights = |editor: &Editor| {
        (0..4)
            .map(|i| editor.scene().solid(i).height.to_bits())
            .collect::<Vec<_>>()
    };
    assert_eq!(heights(&e), [5_f32, 1., 1., 1.].map(f32::to_bits));
    e.drive(r#"{"do":"preview","action":"all"}"#)?;
    e.drive(r#"{"do":"preview","action":"keep"}"#)?;
    assert_eq!(heights(&e), [5_f32, 1., 5., 1.].map(f32::to_bits));
    e.ui_call(&parse(
        r#"{"action":"apply","patch":{"objects":{"yard":{"solid:1":{"groups":["North"]}}}}}"#,
    )?)?;
    assert!(!choose(&mut e, 0)?);
    assert!(choose(&mut e, 2)?);
    Ok(())
}

#[test]
fn object_preset_follows_its_id_across_a_restart_and_slot_reuse(
) -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::temp_dir().join(format!("genos-targets-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let file = dir.join("editor.json");
    let mut e = yard(&[1, 7])?;
    e.load_ui(None, Some(file.clone()))?;
    e.agent_tool(&offer(
        r#""scope":"project","targets":[{"name":"Solid 2"}]"#,
    )?)?;
    assert!(!choose(&mut e, 0)?);
    assert!(choose(&mut e, 1)?);
    let saved = fs::read_to_string(&file)?;
    assert!(saved.contains("solid:7"));
    e.ui_call(&parse(
        r#"{"action":"apply","patch":{"tools":{"Cover":{"enabled":false}}}}"#,
    )?)?;
    assert!(!choose(&mut e, 1)?);
    assert_eq!(fs::read_to_string(&file)?, saved);
    let mut reopened = yard(&[7, 8])?;
    reopened.load_ui(None, Some(file.clone()))?;
    assert!(!choose(&mut reopened, 1)?);
    assert!(choose(&mut reopened, 0)?);
    reopened.set_scene_name("elsewhere");
    assert!(!choose(&mut reopened, 0)?);
    reopened.set_scene_name("yard");
    reopened.set_solid_ids(&[8, 9]);
    assert!(!choose(&mut reopened, 0)?);
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn a_kind_preset_accepts_new_members_and_bad_updates_are_atomic() -> Result<(), String> {
    let mut e = yard(&[1])?;
    e.agent_tool(&offer(r#""when":{"kind":"solid"}"#)?)?;
    let mut scene = e.scene().clone();
    scene.push_solid(scene.solid(0).clone());
    e.open_scene(scene);
    e.set_scene_name("yard");
    e.set_solid_ids(&[1, 2]);
    assert!(choose(&mut e, 1)?);
    for bad in [
        r#"{"objects":["solid:2"]}"#,
        r#"{"groups":[]}"#,
        r#"{"kind":"light"}"#,
        r#"{"tag":"oops"}"#,
    ] {
        let patch =
            format!(r#"{{"action":"apply","patch":{{"tools":{{"Cover":{{"when":{bad}}}}}}}}}"#);
        assert!(e.ui_call(&parse(&patch)?).is_err());
        assert!(choose(&mut e, 1)?);
    }
    e.ui_call(&parse(
        r#"{"action":"apply","patch":{"tools":{"Cover":null}}}"#,
    )?)?;
    assert!(!choose(&mut e, 0)?);
    Ok(())
}
