//! Part hierarchy: nest, summarise, target an edit, keep membership across
//! topology edits, and propagate to a mirror.

mod common;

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

fn face_colours(docs: &Documents) -> std::collections::BTreeMap<u64, [f64; 3]> {
    docs.value("box").map_or_else(|_| std::collections::BTreeMap::new(), genos_meshkernel::Mesh::face_colors)
}

fn bits(c: [f64; 3]) -> [u64; 3] {
    c.map(f64::to_bits)
}

#[test]
fn a_part_colour_paints_its_faces_and_an_uncoloured_child_takes_its_parents() {
    let mut docs = Documents::new();
    open_cube(&mut docs, "box");
    for command in [
        r#"{"command":"add_part","name":"body","vertices":[1,2,3,4,5,6,7,8]}"#,
        r#"{"command":"add_part","name":"lid","parent":"body","faces":[1]}"#,
        r#"{"command":"set_part_color","name":"body","color":[0.5,0.4,0.25]}"#,
    ] {
        assert!(run(&mut docs, "box", command).is_ok(), "{command}");
    }
    let colours = face_colours(&docs);
    assert_eq!(colours.len(), 6, "every face of the body, the lid included: {colours:?}");
    assert!(colours.values().all(|c| bits(*c) == bits([0.5, 0.4, 0.25])), "{colours:?}");

    let reply = run(&mut docs, "box", r#"{"command":"set_part_color","name":"lid","color":[0.1,0.2,0.3]}"#);
    assert_eq!(reply.ok().and_then(|r| r.get("name").and_then(Value::as_str).map(str::to_owned)).as_deref(), Some("lid"));
    let colours = face_colours(&docs);
    assert_eq!(colours.get(&1).copied().map(bits), Some(bits([0.1, 0.2, 0.3])), "the lid's face takes the lid's colour");
    assert_eq!(colours.values().filter(|c| bits(**c) == bits([0.5, 0.4, 0.25])).count(), 5);

    let part = run(&mut docs, "box", r#"{"command":"part","name":"lid"}"#).unwrap_or(Value::Null);
    let listed: Vec<u64> = part.get("color").and_then(Value::as_array).map_or_else(Vec::new, |c| c.iter().filter_map(Value::as_f64).map(f64::to_bits).collect());
    assert_eq!(listed, bits([0.1, 0.2, 0.3]).to_vec(), "{part:?}");
}

#[test]
fn a_part_colour_survives_save_and_load_and_null_clears_it() {
    let mut docs = Documents::new();
    open_cube(&mut docs, "box");
    assert!(run(&mut docs, "box", r#"{"command":"add_part","name":"body","vertices":[1,2,3,4,5,6,7,8]}"#).is_ok());
    assert!(run(&mut docs, "box", r#"{"command":"set_part_color","name":"body","color":[0.2,0.3,0.4]}"#).is_ok());
    assert!(run(&mut docs, "box", r#"{"command":"set_part_color","name":"body","color":[1.5,0,0]}"#).is_err(), "a channel above 1 is refused");
    let text = docs.value("box").map_or_else(|_| String::new(), genos_meshkernel::Mesh::save_text);
    let loaded = genos_meshkernel::Mesh::load_text(&text).unwrap_or_default();
    assert_eq!(loaded.parts.get("body").and_then(|p| p.color).map(bits), Some(bits([0.2, 0.3, 0.4])));

    assert!(run(&mut docs, "box", r#"{"command":"set_part_color","name":"body","color":null}"#).is_ok());
    let colours = face_colours(&docs);
    assert!(colours.is_empty(), "no coloured part, no face colour: {colours:?}");
}

#[test]
fn a_part_material_reaches_its_faces_survives_save_and_a_bad_one_is_refused() {
    let mut docs = Documents::new();
    open_cube(&mut docs, "box");
    for command in [
        r#"{"command":"add_part","name":"body","vertices":[1,2,3,4,5,6,7,8]}"#,
        r#"{"command":"add_part","name":"lid","parent":"body","faces":[1]}"#,
        r#"{"command":"set_part_material","name":"body","material":"polymer_black"}"#,
    ] {
        assert!(run(&mut docs, "box", command).is_ok(), "{command}");
    }
    let reply = run(&mut docs, "box", r#"{"command":"set_part_material","name":"lid","material":{"path":"assets/materials/rubber.recipe"}}"#).unwrap_or(Value::Null);
    assert_eq!(reply.get("faces").and_then(Value::as_u64), Some(1), "{reply:?}");
    let mesh = docs.value("box").cloned().unwrap_or_default();
    let faces = mesh.face_materials();
    let labels: Vec<String> = faces.values().map(genos_meshkernel::MaterialRef::label).collect();
    assert_eq!(labels.iter().filter(|l| *l == "polymer_black").count(), 5, "the body's faces except the lid's: {labels:?}");
    assert_eq!(faces.get(&1).map(genos_meshkernel::MaterialRef::label).as_deref(), Some("rubber"));

    let text = mesh.save_text();
    let loaded = genos_meshkernel::Mesh::load_text(&text).unwrap_or_default();
    assert_eq!(loaded.face_materials(), faces, "the JSON form keeps the materials");
    let part = run(&mut docs, "box", r#"{"command":"part","name":"lid"}"#).unwrap_or(Value::Null);
    assert_eq!(part.get("material").and_then(|m| m.get("path")).and_then(Value::as_str), Some("assets/materials/rubber.recipe"));

    assert!(run(&mut docs, "box", r#"{"command":"set_part_material","name":"nope","material":"skin"}"#).is_err(), "an unknown part is refused");
    assert!(run(&mut docs, "box", r#"{"command":"set_part_material","name":"lid","material":"../x"}"#).is_err(), "a path outside the project is refused");
    assert!(run(&mut docs, "box", r#"{"command":"set_part_material","name":"lid","material":null}"#).is_ok());
    let after = docs.value("box").map_or_default(genos_meshkernel::Mesh::face_materials);
    assert_eq!(after.get(&1).map(genos_meshkernel::MaterialRef::label).as_deref(), Some("polymer_black"), "a cleared child takes its parent's");
}

#[test]
fn evaluate_body_catches_disconnected_skin_islands_and_accepts_separate_children() {
    let mut docs = Documents::new();
    open_cube(&mut docs, "char");
    assert!(run(&mut docs, "char", r#"{"command":"add_part","name":"body","vertices":[1,2,3,4,5,6,7,8]}"#).is_ok());
    assert!(run(
        &mut docs,
        "char",
        r#"{"command":"add_primitive","primitive":{"kind":"cuboid","size":[0.5,0.5,0.5]},"at":[2.0,0.0,0.0],"part":"arm_l"}"#,
    ).is_ok());
    assert!(run(&mut docs, "char", r#"{"command":"set_part_parent","name":"arm_l","parent":"body"}"#).is_ok());
    assert!(run(
        &mut docs,
        "char",
        r#"{"command":"add_primitive","primitive":{"kind":"cuboid","size":[0.2,0.2,0.2]},"at":[0.0,1.2,0.0],"part":"eyeball_l"}"#,
    ).is_ok());
    assert!(run(&mut docs, "char", r#"{"command":"set_part_parent","name":"eyeball_l","parent":"body"}"#).is_ok());

    let bad = run(
        &mut docs,
        "char",
        r#"{"command":"evaluate","body":"body","separate":["eyeball_l"]}"#,
    )
    .unwrap_or(Value::Null);
    assert_eq!(bad.get("ok").and_then(Value::as_bool), Some(false), "kitbashed body must fail: {bad:?}");
    let body = bad.get("body").unwrap_or(&Value::Null);
    assert_eq!(body.get("skin_islands").and_then(Value::as_u64), Some(2), "{bad:?}");
    let failures: Vec<&str> = bad
        .get("failures")
        .and_then(Value::as_array)
        .map_or_default(|a| a.iter().filter_map(Value::as_str).collect());
    assert!(
        failures.iter().any(|f| f.contains("disconnected skin islands")),
        "expected disconnected-island failure, got {failures:?}"
    );

    let ok = run(
        &mut docs,
        "char",
        r#"{"command":"evaluate","body":"body","separate":["eyeball_l","arm_l"]}"#,
    )
    .unwrap_or(Value::Null);
    let body_ok = ok.get("body").unwrap_or(&Value::Null);
    assert_eq!(body_ok.get("skin_islands").and_then(Value::as_u64), Some(1), "{ok:?}");
    assert_eq!(body_ok.get("folds").and_then(Value::as_u64), Some(0), "{ok:?}");
    assert_eq!(body_ok.get("degenerate").and_then(Value::as_u64), Some(0), "{ok:?}");
}

#[test]
fn add_primitive_in_edge_mode_selects_the_new_part_for_the_next_transform() {
    let mut docs = Documents::new();
    open_cube(&mut docs, "doc");
    assert!(run(&mut docs, "doc", r#"{"command":"select","mode":"edge","by":"all"}"#).is_ok());
    assert!(run(&mut docs, "doc", r#"{"command":"add_primitive","part":"arm","primitive":{"kind":"cylinder","radius":0.1,"height":1,"segments":8}}"#).is_ok());
    let moved = run(&mut docs, "doc", r#"{"command":"select_move","delta":[5,0,0]}"#);
    assert!(moved.is_ok(), "{moved:?}");
    let part = run(&mut docs, "doc", r#"{"command":"part","name":"arm"}"#).unwrap_or(Value::Null);
    let min_x = part.get("bounds").and_then(|b| b.get("min")).and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_f64);
    assert!(min_x.is_some_and(|x| x > 4.8), "the new part moved: {part:?}");
}

#[test]
fn evaluate_body_counts_a_template_hand_with_uv_islands_as_one_skin_island() {
    let mut docs = Documents::new();
    docs.open("hand", genos_meshkernel::Mesh::new()).ok();
    assert!(run(&mut docs, "hand", r#"{"command":"add_template","kind":"hand","side":"left","part":"hand"}"#).is_ok());
    let reply = run(&mut docs, "hand", r#"{"command":"evaluate","body":"hand"}"#).unwrap_or(Value::Null);
    let body = reply.get("body").unwrap_or(&Value::Null);
    assert_eq!(body.get("skin_islands").and_then(Value::as_u64), Some(1), "UV seams do not cut the skin: {body:?}");
}

#[test]
fn render_view_filters_by_part_and_hide_slots_without_mutating_the_document() {
    let mut docs = Documents::new();
    open_cube(&mut docs, "char");
    assert!(run(&mut docs, "char", r#"{"command":"add_part","name":"body","vertices":[1,2,3,4,5,6,7,8]}"#).is_ok());
    assert!(run(
        &mut docs,
        "char",
        r#"{"command":"add_primitive","primitive":{"kind":"cuboid","size":[3.0,3.0,3.0]},"at":[0.0,0.0,0.0],"part":"coat"}"#,
    ).is_ok());
    assert!(run(&mut docs, "char", r#"{"command":"set_slot","name":"body","order":0,"alternatives":["body"]}"#).is_ok());
    assert!(run(&mut docs, "char", r#"{"command":"set_slot","name":"coat","order":1,"alternatives":["coat"]}"#).is_ok());
    let rev_before = docs.revision("char");

    let dir = common::unique_temp_dir();
    let full_png = dir.join("full.png");
    let part_png = dir.join("part.png");
    let hide_png = dir.join("hide.png");

    let full = run(
        &mut docs,
        "char",
        &format!(r#"{{"command":"render_view","center":[0,0,0],"extent":3.0,"size":128,"png":"{}"}}"#, full_png.display()),
    )
    .unwrap_or(Value::Null);
    let by_part = run(
        &mut docs,
        "char",
        &format!(r#"{{"command":"render_view","part":"body","center":[0,0,0],"extent":3.0,"size":128,"png":"{}"}}"#, part_png.display()),
    )
    .unwrap_or(Value::Null);
    let by_hide = run(
        &mut docs,
        "char",
        &format!(r#"{{"command":"render_view","hide_slots":["coat"],"center":[0,0,0],"extent":3.0,"size":128,"png":"{}"}}"#, hide_png.display()),
    )
    .unwrap_or(Value::Null);

    let full_cov = full.get("covered").and_then(Value::as_u64).unwrap_or(0);
    let part_cov = by_part.get("covered").and_then(Value::as_u64).unwrap_or(0);
    let hide_cov = by_hide.get("covered").and_then(Value::as_u64).unwrap_or(0);
    assert!(part_cov > 0 && part_cov < full_cov, "part filter must drop outer coat: full={full_cov} part={part_cov}");
    assert_eq!(part_cov, hide_cov, "part:body and hide_slots:[coat] must render the same bare body");
    assert_eq!(docs.revision("char"), rev_before, "render_view must not mutate the document");
    assert!(
        run(
            &mut docs,
            "char",
            &format!(r#"{{"command":"render_view","hide_slots":["missing"],"size":64,"png":"{}"}}"#, hide_png.display()),
        )
        .is_err(),
        "unknown slot name must error"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_repeated_assembly_moves_independently_with_its_children() -> Result<(), String> {
    let mut docs = Documents::new();
    docs.open("fan", genos_meshkernel::Mesh::new())?;
    run(&mut docs, "fan", r#"[
        {"command":"add_primitive","part":"arm","primitive":{"kind":"cuboid","size":[1,2,0.2]},"at":[0,3,0]},
        {"command":"add_primitive","part":"nut","primitive":{"kind":"cylinder","radius":0.2,"height":0.2,"segments":6},"at":[0,3,0.2]},
        {"command":"set_part_parent","name":"nut","parent":"arm"},
        {"command":"set_part_material","name":"nut","material":"steel"},
        {"command":"select","by":"none"}
    ]"#)?;
    let source = docs.value("fan")?.clone();
    let repeat = r#"{"command":"select_array","part":"arm","axis":[0,0,1],"pivot":[0,0,0],"count":5}"#;
    run(&mut docs, "fan", repeat)?;
    let repeated = docs.value("fan")?.clone();
    assert_eq!(repeated.parts.len(), 12);
    assert_eq!(repeated.model.faces.len(), source.model.faces.len() * 6);
    assert_eq!(source.parts["arm"], repeated.parts["arm"]);
    assert_eq!(source.parts["nut"], repeated.parts["nut"]);
    assert_eq!(repeated.parts["nut_4"].parent.as_deref(), Some("arm_4"));
    assert_eq!(repeated.parts["nut_4"].material, source.parts["nut"].material);
    let station = repeated.part_vertices("arm_4", true)?;
    assert_eq!(station.len(), source.model.vertices.len());
    assert!(station.iter().all(|id| repeated.model.vertices[id][1] < -1.9));
    assert!(run(&mut docs, "fan", repeat).is_err());
    assert_eq!(docs.value("fan")?, &repeated);
    run(&mut docs, "fan", r#"[{"command":"select","by":"part","mode":"vertex","name":"arm_4"},{"command":"select_move","delta":[0,0,1]}]"#)?;
    for (id, point) in &docs.value("fan")?.model.vertices {
        let mut expected = repeated.model.vertices[id];
        if station.contains(id) {
            expected[2] += 1.0;
        }
        assert_eq!(point, &expected);
    }
    docs.undo("fan", "agent")?;
    docs.undo("fan", "agent")?;
    assert_eq!(docs.value("fan")?, &source);
    Ok(())
}
