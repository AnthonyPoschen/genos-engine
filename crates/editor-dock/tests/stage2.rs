//! Stage 2: pick, inspector writes, and one undo step per edit.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::{pick_ray, Editor, LIGHT_RADIUS};
use genos_json::Value;
use genos_scene::{Floor, Light, Scene, Shape, Solid, Vec3, Wall};

fn demo() -> Editor {
    let mut editor = Editor::new();
    editor.open_demo();
    editor
}

fn bits(editor: &Editor) -> i64 {
    let report = genos_json::parse(&editor.inspect()).expect("json");
    report
        .get("x_bits")
        .and_then(Value::as_i64)
        .expect("x_bits")
}

fn kind_of(editor: &Editor) -> String {
    let report = genos_json::parse(&editor.inspect()).expect("json");
    report
        .get("inspector_kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn undo_len(editor: &Editor) -> i64 {
    let report = genos_json::parse(&editor.inspect()).expect("json");
    report
        .get("undo_len")
        .and_then(Value::as_i64)
        .expect("undo_len")
}

#[test]
fn a_field_write_undoes_to_the_same_bits() {
    let mut editor = demo();
    editor
        .drive(r#"{"do":"select_name","name":"Solid 1"}"#)
        .expect("select");
    let before = bits(&editor);
    editor
        .drive(r#"{"do":"set_field","field":"x","value":"4.5"}"#)
        .expect("set");
    assert_ne!(bits(&editor), before);
    editor
        .drive(r#"{"do":"command","id":"undo"}"#)
        .expect("undo");
    assert_eq!(bits(&editor), before);
    editor
        .drive(r#"{"do":"command","id":"redo"}"#)
        .expect("redo");
    assert_ne!(bits(&editor), before);
    assert_eq!(undo_len(&editor), 1);
}

#[test]
fn a_cycle_reparent_writes_nothing() {
    let mut editor = demo();
    let err = editor
        .drive(r#"{"do":"reparent","child":"Wall 1","parent":"Solid 1"}"#)
        .expect_err("cycle");
    assert!(err.contains("cycle"), "{err}");
    assert_eq!(undo_len(&editor), 0);
    let report = genos_json::parse(&editor.inspect()).expect("json");
    let rejects = report
        .get("cycle_rejects")
        .and_then(Value::as_i64)
        .expect("cycle_rejects");
    assert_eq!(rejects, 1);
    let rows = report.get("rows").and_then(Value::as_array).expect("rows");
    let solid = rows
        .iter()
        .find(|row| row.get("name").and_then(Value::as_str) == Some("Solid 1"))
        .expect("solid");
    assert_eq!(solid.get("depth").and_then(Value::as_i64), Some(1));
}

#[test]
fn drag_reparent_undo_restores_the_parent() {
    let mut editor = demo();
    let report = genos_json::parse(&editor.inspect()).expect("json");
    let hierarchy = report
        .get("leaves")
        .and_then(Value::as_array)
        .expect("leaves")
        .iter()
        .find(|leaf| leaf.get("name").and_then(Value::as_str) == Some("hierarchy"))
        .expect("hierarchy")
        .clone();
    let x = hierarchy.get("x").and_then(Value::as_f64).expect("x") + 4.0;
    let top = hierarchy.get("y").and_then(Value::as_f64).expect("y");
    let solid_y = top + 20.0 * 2.0 + 4.0;
    let floor_y = top + 4.0;
    editor
        .drive(&format!(
            r#"{{"do":"pointer","x":{x},"y":{solid_y},"down":true}}"#
        ))
        .expect("down");
    editor
        .drive(&format!(
            r#"{{"do":"pointer","x":{x},"y":{floor_y},"down":false}}"#
        ))
        .expect("up");
    let report = genos_json::parse(&editor.inspect()).expect("json");
    let rows = report.get("rows").and_then(Value::as_array).expect("rows");
    let solid_at = rows
        .iter()
        .position(|row| row.get("name").and_then(Value::as_str) == Some("Solid 1"))
        .expect("solid");
    let wall_at = rows
        .iter()
        .position(|row| row.get("name").and_then(Value::as_str) == Some("Wall 1"))
        .expect("wall");
    assert!(solid_at < wall_at, "solid {solid_at} wall {wall_at}");
    editor
        .drive(r#"{"do":"command","id":"undo"}"#)
        .expect("undo");
    let report = genos_json::parse(&editor.inspect()).expect("json");
    let rows = report.get("rows").and_then(Value::as_array).expect("rows");
    let solid = rows
        .iter()
        .find(|row| row.get("name").and_then(Value::as_str) == Some("Solid 1"))
        .expect("solid");
    let wall = rows
        .iter()
        .position(|row| row.get("name").and_then(Value::as_str) == Some("Wall 1"))
        .expect("wall");
    let solid_at = rows
        .iter()
        .position(|row| row.get("name").and_then(Value::as_str) == Some("Solid 1"))
        .expect("solid at");
    assert!(solid_at > wall);
    assert_eq!(solid.get("depth").and_then(Value::as_i64), Some(1));
}

#[test]
fn rename_duplicate_and_delete_are_one_step_each() {
    let mut editor = demo();
    editor
        .drive(r#"{"do":"select_name","name":"Solid 1"}"#)
        .expect("select");
    let before = bits(&editor);
    editor
        .drive(r#"{"do":"rename","name":"Crate"}"#)
        .expect("rename");
    editor
        .drive(r#"{"do":"command","id":"undo"}"#)
        .expect("undo rename");
    let report = genos_json::parse(&editor.inspect()).expect("json");
    let rows = report.get("rows").and_then(Value::as_array).expect("rows");
    assert!(rows
        .iter()
        .any(|row| row.get("name").and_then(Value::as_str) == Some("Solid 1")));
    editor
        .drive(r#"{"do":"select_name","name":"Solid 1"}"#)
        .expect("select");
    editor
        .drive(r#"{"do":"command","id":"duplicate"}"#)
        .expect("duplicate");
    assert_eq!(kind_of(&editor), "solid");
    editor
        .drive(r#"{"do":"command","id":"undo"}"#)
        .expect("undo duplicate");
    let report = genos_json::parse(&editor.inspect()).expect("json");
    let rows = report.get("rows").and_then(Value::as_array).expect("rows");
    let solids = rows
        .iter()
        .filter(|row| row.get("kind").and_then(Value::as_str) == Some("solid"))
        .count();
    assert_eq!(solids, 1);
    editor
        .drive(r#"{"do":"select_name","name":"Solid 1"}"#)
        .expect("select");
    editor
        .drive(r#"{"do":"command","id":"delete"}"#)
        .expect("delete");
    editor
        .drive(r#"{"do":"command","id":"undo"}"#)
        .expect("undo delete");
    assert_eq!(bits(&editor), before);
    assert_eq!(kind_of(&editor), "solid");
}

#[test]
fn an_aimed_click_picks_the_wall() {
    let mut editor = demo();
    editor
        .drive(r#"{"do":"aim","x":2,"y":1.5,"z":5,"dx":0,"dy":0,"dz":-1}"#)
        .expect("aim");
    let report = genos_json::parse(&editor.inspect()).expect("json");
    let viewport = report
        .get("leaves")
        .and_then(Value::as_array)
        .expect("leaves")
        .iter()
        .find(|leaf| leaf.get("name").and_then(Value::as_str) == Some("viewport"))
        .expect("viewport");
    let x = viewport.get("x").and_then(Value::as_f64).expect("x") + 8.0;
    let y = viewport.get("y").and_then(Value::as_f64).expect("y") + 8.0;
    editor
        .drive(&format!(
            r#"{{"do":"pointer","x":{x},"y":{y},"down":true}}"#
        ))
        .expect("click");
    assert_eq!(kind_of(&editor), "wall");
    let report = genos_json::parse(&editor.inspect()).expect("json");
    let tested = report
        .get("pick")
        .and_then(|pick| pick.get("tested"))
        .and_then(Value::as_i64)
        .expect("tested");
    assert!(tested >= 3, "{tested}");
}

#[test]
fn each_shape_picks_on_its_own_ray() {
    let floor = Floor {
        position: Vec3::ZERO,
        half_x: 8.0,
        half_z: 8.0,
        color: [1.0, 1.0, 1.0],
    };
    let wall = Wall {
        position: Vec3::new(3.0, 0.0, 0.0),
        half_x: 0.5,
        half_z: 0.5,
        height: 2.0,
        base: 0.0,
        color: [1.0, 1.0, 1.0],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    };
    let square = Solid {
        shape: Shape::Square,
        position: Vec3::new(-2.0, 0.0, 0.0),
        size: 1.0,
        height: 1.0,
        color: [1.0, 1.0, 1.0],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    };
    let circle = Solid {
        shape: Shape::Circle,
        position: Vec3::new(0.0, 0.0, -3.0),
        size: 1.0,
        height: 2.0,
        color: [1.0, 1.0, 1.0],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    };
    let light = Light {
        position: Vec3::new(0.0, 3.0, 4.0),
        color: [1.0, 1.0, 1.0],
        direction: Vec3::ZERO,
    };
    let scene = Scene::from_lists(floor, vec![wall], vec![square, circle], vec![light]);
    let wall_hit = pick_ray(&scene, Vec3::new(3.0, 1.0, 4.0), Vec3::new(0.0, 0.0, -1.0));
    assert_eq!(wall_hit.handle, scene.wall_handle(0));
    let square_hit = pick_ray(&scene, Vec3::new(-2.0, 0.5, 4.0), Vec3::new(0.0, 0.0, -1.0));
    assert_eq!(square_hit.handle, scene.solid_handle(0));
    let circle_hit = pick_ray(&scene, Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, -1.0));
    assert_eq!(circle_hit.handle, scene.solid_handle(1));
    let light_hit = pick_ray(&scene, Vec3::new(0.0, 3.0, 8.0), Vec3::new(0.0, 0.0, -1.0));
    assert_eq!(light_hit.handle, scene.light_handle(0));
    assert!(light_hit.distance.expect("distance") <= LIGHT_RADIUS + 4.0);
    let miss = pick_ray(
        &scene,
        Vec3::new(20.0, 20.0, 20.0),
        Vec3::new(0.0, 1.0, 0.0),
    );
    assert!(miss.handle.is_none());
    assert_eq!(miss.tested, 4);
}
