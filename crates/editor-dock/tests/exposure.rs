use genos_editor_dock::{Editor, ObjectExposure};
use genos_json::{int, object, parse, string, Value};

#[test]
fn context_reads_only_selected_fields_from_the_current_objects() -> Result<(), String> {
    let mut editor = Editor::workspace();
    let door = ObjectExposure::parse(
        &parse(r#"{"id":"east","fields":["hinge","open"]}"#)?,
        &["open", "hinge", "key_code"],
    )?;
    let tank = ObjectExposure::parse(&parse(r#"{"id":"roof","fields":["liters"]}"#)?, &["liters"])?;
    let snapshot = door.snapshot("door", |field| match field {
        "open" => Value::Bool(false),
        "hinge" => object([("axis", string("y"))]),
        _ => string("secret"),
    });
    let args = object([]);
    let first = editor
        .agent_context_with_objects(&args, [snapshot, tank.snapshot("tank", |_| int(250))])?;
    let expected = parse(
        r#"[
        {"id":"east","kind":"door","details":{"hinge":{"axis":"y"},"open":false}},
        {"id":"roof","kind":"tank","details":{"liters":250}}
    ]"#,
    )?;
    assert_eq!(first.get("objects"), Some(&expected));

    let next = editor.agent_context_with_objects(&args, [tank.snapshot("tank", |_| int(125))])?;
    let remaining = parse(r#"[{"id":"roof","kind":"tank","details":{"liters":125}}]"#)?;
    assert_eq!(next.get("objects"), Some(&remaining));
    assert_eq!(
        editor.agent_context(&args)?.get("objects"),
        Some(&parse("[]")?)
    );
    Ok(())
}

#[test]
fn an_invalid_exposure_cannot_share_a_partial_result() -> Result<(), String> {
    for config in [
        "null",
        r#"{"id":" ","fields":["open"]}"#,
        r#"{"id":"east","fields":[]}"#,
        r#"{"id":"east","fields":"open"}"#,
        r#"{"id":"east","fields":["open",1]}"#,
        r#"{"id":"east","fields":["open","pin"]}"#,
        r#"{"id":"east","fields":["open","open"]}"#,
        r#"{"id":"east","fields":["open"],"extra":true}"#,
    ] {
        assert!(
            ObjectExposure::parse(&parse(config)?, &["open"]).is_err(),
            "{config}"
        );
    }
    Ok(())
}

#[test]
fn object_ids_must_be_unique_before_registration_takes_effect() -> Result<(), String> {
    let mut editor = Editor::workspace();
    let exposure = ObjectExposure::parse(&parse(r#"{"id":"east","fields":["open"]}"#)?, &["open"])?;
    let objects = ["door", "valve"].map(|kind| exposure.snapshot(kind, |_| Value::Bool(true)));
    let register = object([("register", string("Ada"))]);
    assert!(editor
        .agent_context_with_objects(&register, objects)
        .is_err());
    let current = editor.agent_context(&object([]))?;
    assert_eq!(
        current.get("agents").and_then(|a| a.get("connected")),
        Some(&int(0))
    );
    Ok(())
}
