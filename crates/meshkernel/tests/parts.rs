//! Part hierarchy: nest, summarise, target an edit, keep membership across
//! topology edits, and propagate to a mirror.

use genos_json::{parse, Value};
use genos_meshkernel::document::{starting_mesh, Documents};
use genos_meshkernel::primitives;

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn open_cube(docs: &mut Documents, name: &str) {
    let mesh = starting_mesh(&json(r#"{"primitive":{"kind":"cuboid","size":[2,2,2]}}"#))
        .unwrap_or_default();
    docs.open(name, mesh).ok();
}

fn run(docs: &mut Documents, name: &str, command: &str) -> Result<Value, String> {
    docs.execute(name, "agent", &json(command), None)
}

#[test]
fn parts_nest_summarise_and_drill_down_to_vertices() {
    let mut docs = Documents::new();
    open_cube(&mut docs, "man");
    assert!(run(
        &mut docs,
        "man",
        r#"{"command":"add_part","name":"body","vertices":[1,2,3,4,5,6,7,8]}"#
    )
    .is_ok());
    assert!(run(
        &mut docs,
        "man",
        r#"{"command":"add_part","name":"arm","parent":"body","vertices":[1,2,5,6]}"#
    )
    .is_ok());
    assert!(run(
        &mut docs,
        "man",
        r#"{"command":"add_part","name":"forearm","parent":"arm","vertices":[1,5]}"#
    )
    .is_ok());
    let arm = run(
        &mut docs,
        "man",
        r#"{"command":"part","name":"arm","descendants":true,"vertices":true}"#,
    )
    .unwrap_or(Value::Null);
    assert_eq!(
        arm.get("vertices").and_then(Value::as_u64),
        Some(4),
        "{arm:?}"
    );
    assert_eq!(arm.get("parent").and_then(Value::as_str), Some("body"));
    let ids = arm
        .get("vertex_ids")
        .and_then(Value::as_array)
        .map(<[Value]>::len);
    assert_eq!(ids, Some(4), "arm includes its children, {arm:?}");
    let only = run(
        &mut docs,
        "man",
        r#"{"command":"part","name":"arm","descendants":false}"#,
    )
    .unwrap_or(Value::Null);
    assert_eq!(only.get("vertices").and_then(Value::as_u64), Some(4));
    let refused = run(
        &mut docs,
        "man",
        r#"{"command":"set_part_parent","name":"body","parent":"forearm"}"#,
    )
    .err()
    .unwrap_or_default();
    assert!(refused.contains("cycle"), "{refused}");
    assert_eq!(docs.revision("man"), Ok(4), "the three creates moved the revision; the reads did not, and the refused cycle changed nothing");
}

#[test]
fn thicken_propagates_to_a_mirror_until_the_link_is_broken() {
    let mut docs = Documents::new();
    // Two cubes, left at x = -2, right at x = 2, same size 2.
    let mut mesh = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    let right = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    let added = mesh.append(&right);
    mesh.translate_vertices(&added.added_vertices, [4.0, 0.0, 0.0])
        .ok();
    // Left verts 1-8 around origin, right 9-16 around x=4.
    docs.open("gear", mesh).ok();
    run(
        &mut docs,
        "gear",
        r#"{"command":"add_part","name":"left_forearm","vertices":[1,2,3,4,5,6,7,8]}"#,
    )
    .ok();
    run(
        &mut docs,
        "gear",
        r#"{"command":"add_part","name":"right_forearm","vertices":[9,10,11,12,13,14,15,16]}"#,
    )
    .ok();
    run(&mut docs, "gear", r#"{"command":"set_part_relation","name":"right_forearm","relation":"mirrored","of":"left_forearm","axis":"x"}"#).ok();
    let before = run(
        &mut docs,
        "gear",
        r#"{"command":"part","name":"right_forearm"}"#,
    )
    .unwrap_or(Value::Null);
    let max_before = before
        .get("bounds")
        .and_then(|b| b.get("max"))
        .and_then(Value::as_array)
        .and_then(|a| a[0].as_f64())
        .unwrap_or(0.0);
    assert!(run(
        &mut docs,
        "gear",
        r#"{"command":"inflate_part","name":"left_forearm","amount":0.1}"#
    )
    .is_ok());
    let after = run(
        &mut docs,
        "gear",
        r#"{"command":"part","name":"right_forearm"}"#,
    )
    .unwrap_or(Value::Null);
    let max_after = after
        .get("bounds")
        .and_then(|b| b.get("max"))
        .and_then(|v| v.as_array())
        .and_then(|a| a[0].as_f64())
        .unwrap_or(0.0);
    assert!(
        max_after > max_before + 1e-6,
        "right should grow too, {max_before} -> {max_after}"
    );
    run(
        &mut docs,
        "gear",
        r#"{"command":"set_part_relation","name":"right_forearm","relation":"unique"}"#,
    )
    .ok();
    let mid = max_after;
    run(
        &mut docs,
        "gear",
        r#"{"command":"inflate_part","name":"left_forearm","amount":0.1}"#,
    )
    .ok();
    let after_break = run(
        &mut docs,
        "gear",
        r#"{"command":"part","name":"right_forearm"}"#,
    )
    .unwrap_or(Value::Null);
    let max_broken = after_break
        .get("bounds")
        .and_then(|b| b.get("max"))
        .and_then(Value::as_array)
        .and_then(|a| a[0].as_f64())
        .unwrap_or(0.0);
    assert!(
        (max_broken - mid).abs() < 1e-9,
        "a unique right no longer follows, {mid} -> {max_broken}"
    );
}

#[test]
fn inflate_part_grows_a_part_and_the_old_name_is_gone() {
    let mut docs = Documents::new();
    open_cube(&mut docs, "body");
    assert!(run(
        &mut docs,
        "body",
        r#"{"command":"add_part","name":"torso","vertices":[1,2,3,4,5,6,7,8]}"#,
    )
    .is_ok());
    let before = run(&mut docs, "body", r#"{"command":"part","name":"torso"}"#).unwrap_or(Value::Null);
    let max_before = before
        .get("bounds")
        .and_then(|b| b.get("max"))
        .and_then(Value::as_array)
        .and_then(|a| a[0].as_f64())
        .unwrap_or(0.0);
    assert!(run(
        &mut docs,
        "body",
        r#"{"command":"inflate_part","name":"torso","amount":0.1}"#,
    )
    .is_ok());
    let after = run(&mut docs, "body", r#"{"command":"part","name":"torso"}"#).unwrap_or(Value::Null);
    let max_after = after
        .get("bounds")
        .and_then(|b| b.get("max"))
        .and_then(Value::as_array)
        .and_then(|a| a[0].as_f64())
        .unwrap_or(0.0);
    assert!(
        max_after > max_before + 1e-6,
        "inflate_part should grow the part, {max_before} -> {max_after}"
    );
    let old_name = run(&mut docs, "body", r#"{"command":"thicken_part","name":"torso","amount":0.1}"#);
    assert!(old_name.is_err(), "thicken_part was renamed outright, with no alias");
}

#[test]
fn extruding_a_part_keeps_the_new_vertices_in_the_part() {
    let mut docs = Documents::new();
    open_cube(&mut docs, "body");
    run(
        &mut docs,
        "body",
        r#"{"command":"add_part","name":"torso","faces":[6]}"#,
    )
    .ok();
    let before = run(
        &mut docs,
        "body",
        r#"{"command":"part","name":"torso","vertices":true}"#,
    )
    .unwrap_or(Value::Null);
    let count_before = before.get("vertices").and_then(Value::as_u64).unwrap_or(0);
    assert!(run(
        &mut docs,
        "body",
        r#"[{"command":"select","by":"ids","mode":"face","faces":[6]},{"command":"select_extrude","distance":0.5}]"#
    )
    .is_ok());
    let after = run(
        &mut docs,
        "body",
        r#"{"command":"part","name":"torso","vertices":true}"#,
    )
    .unwrap_or(Value::Null);
    let count_after = after.get("vertices").and_then(Value::as_u64).unwrap_or(0);
    assert!(
        count_after > count_before,
        "extrude should inherit part membership, {count_before} -> {count_after}"
    );
    assert_eq!(
        after
            .get("missing")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(0)
    );
}

#[test]
fn evaluate_scores_fit_on_an_open_document() {
    let mut docs = Documents::new();
    open_cube(&mut docs, "fig");
    run(
        &mut docs,
        "fig",
        r#"{"command":"add_bone","name":"spine","position":[0,-1,0],"tail":[0,1,0]}"#,
    )
    .ok();
    run(&mut docs, "fig", r#"{"command":"auto_weights","count":1}"#).ok();
    let said = run(&mut docs, "fig", r#"{"command":"evaluate"}"#).unwrap_or(Value::Null);
    let frac = said
        .get("fit")
        .and_then(|f| f.get("bones"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|b| b.get("outside_fraction"))
        .and_then(Value::as_f64)
        .unwrap_or(1.0);
    assert!(
        frac < 0.05,
        "an aligned spine should sit in the cube, {said:?}"
    );
    assert_eq!(docs.revision("fig"), Ok(3), "evaluate is a read");
}
