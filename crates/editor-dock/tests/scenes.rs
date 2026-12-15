//! Many scenes: agents open and edit several at once, the view keeps its
//! picture, and each scene keeps its own undo.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::Editor;
use genos_json::Value;
use genos_scene::{set_parent, Floor, Light, Scene, Shape, Solid, Vec3, Wall};

const VIEW: [f32; 2] = [1280.0, 720.0];

fn solid(x: f32, z: f32, size: f32, height: f32) -> Solid {
    Solid {
        shape: Shape::Square,
        position: Vec3::new(x, 0.0, z),
        size,
        height,
        color: [0.2, 0.6, 0.3],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    }
}

/// Solid 0 and 1 stand on the floor. Solid 2 is a child of the wall.
fn demo() -> Editor {
    let wall = Wall {
        position: Vec3::new(2.0, 0.0, 0.0),
        half_x: 0.2,
        half_z: 2.0,
        height: 3.0,
        base: 0.0,
        color: [0.8, 0.8, 0.8],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    };
    let light = Light {
        position: Vec3::new(0.0, 2.0, 0.0),
        color: [1.0; 3],
        direction: Vec3::ZERO,
    };
    let floor = Floor {
        position: Vec3::ZERO,
        half_x: 4.0,
        half_z: 4.0,
        color: [0.6; 3],
    };
    let mut scene = Scene::from_lists(
        floor,
        vec![wall],
        vec![
            solid(-1.0, 1.0, 1.0, 2.0),
            solid(-1.5, -1.5, 1.0, 1.0),
            solid(0.0, 1.0, 1.0, 1.0),
        ],
        vec![light],
    );
    let parent = scene.wall_handle(0).expect("wall");
    let child = scene.solid_handle(2).expect("child");
    set_parent(&mut scene, child, parent).expect("parent");
    let mut editor = Editor::new();
    editor.open_scene(scene);
    editor.set_viewport(VIEW);
    editor
}


fn x_of(editor: &Editor, index: usize) -> String {
    let handle = editor.scene().solid_handle(index).expect("solid");
    editor.scene().get_field(handle, "x").expect("x")
}

fn scenes(editor: &Editor) -> Vec<(String, bool, bool)> {
    let report = genos_json::parse(&editor.inspect()).expect("json");
    report
        .get("scenes")
        .and_then(Value::as_array)
        .expect("scenes")
        .iter()
        .map(|row| {
            let text = |key: &str| row.get(key).and_then(Value::as_str).expect("name").to_string();
            let flag = |key: &str| row.get(key).and_then(Value::as_bool).expect("flag");
            (text("name"), flag("viewing"), flag("changed"))
        })
        .collect()
}

fn two() -> Editor {
    let mut editor = demo();
    editor.set_scene_name("a");
    editor.add_scene("b", demo().scene().clone()).expect("b");
    editor
}

#[test]
fn editing_scene_b_while_viewing_a_leaves_a_as_it_was() {
    let mut editor = two();
    let picture = editor.scene().clone();
    editor
        .drive(r#"{"do":"set_field","scene":"b","field":"x","value":"3.5"}"#)
        .expect_err("nothing selected in b");
    editor.drive(r#"{"do":"select_name","name":"Solid 1"}"#).expect("select in a");
    assert!(*editor.scene() == picture, "the view's scene is untouched by a failed edit");
    editor.view_scene("b").expect("view b");
    editor.drive(r#"{"do":"select_name","name":"Solid 1"}"#).expect("select in b");
    editor.view_scene("a").expect("back");
    editor
        .drive(r#"{"do":"set_field","scene":"b","field":"x","value":"3.5"}"#)
        .expect("edit b while viewing a");
    assert!(*editor.scene() == picture, "scene a's picture changed");
    let list = scenes(&editor);
    assert_eq!(list, [("a".to_string(), true, false), ("b".to_string(), false, true)]);
    editor.view_scene("b").expect("view b");
    assert_eq!(x_of(&editor, 0), "3.5");
    assert_eq!(scenes(&editor)[1], ("a".to_string(), false, false), "viewing clears the mark");
}

#[test]
fn each_scene_keeps_its_own_undo_across_a_switch() {
    let mut editor = two();
    editor.drive(r#"{"do":"select_name","name":"Solid 1"}"#).expect("select");
    editor.drive(r#"{"do":"set_field","field":"x","value":"2.5"}"#).expect("edit a");
    editor.view_scene("b").expect("view b");
    editor.drive(r#"{"do":"select_name","name":"Solid 2"}"#).expect("select");
    editor.drive(r#"{"do":"set_field","field":"x","value":"-2.5"}"#).expect("edit b");
    editor.drive(r#"{"do":"command","id":"undo"}"#).expect("undo in b");
    assert_ne!(x_of(&editor, 1), "-2.5", "b's edit is undone");
    editor.view_scene("a").expect("view a");
    assert_eq!(x_of(&editor, 0), "2.5", "a kept its edit");
    editor.drive(r#"{"do":"command","id":"undo"}"#).expect("undo in a");
    assert_ne!(x_of(&editor, 0), "2.5", "a's own undo still works after the switch");
}

#[test]
fn an_unknown_scene_or_a_repeat_name_is_refused() {
    let mut editor = two();
    assert!(editor.view_scene("c").is_err());
    assert!(editor.add_scene("b", demo().scene().clone()).is_err());
    assert!(editor.add_scene("a", demo().scene().clone()).is_err());
    assert!(editor.drive(r#"{"do":"set_field","scene":"c","field":"x","value":"1"}"#).is_err());
}

#[test]
fn an_agents_edit_to_an_unviewed_scene_is_recorded_there_and_marked() {
    let mut editor = two();
    let mut changed = editor.other_scenes().remove(0).1;
    let handle = changed.solid_handle(0).expect("solid");
    changed.set_field(handle, "x", "7").expect("set");
    editor.adopt_scene_of("b", changed).expect("adopt");
    assert_eq!(x_of(&editor, 0), "-1", "the viewed scene is as it was");
    assert_eq!(scenes(&editor), [("a".into(), true, false), ("b".into(), false, true)]);
    editor.view_scene("b").expect("view b");
    assert_eq!(x_of(&editor, 0), "7");
    editor.run("undo_agent").expect("undo agent");
    assert_eq!(x_of(&editor, 0), "-1", "undo by author reverses the agent's edit in b");
    assert!(editor.adopt_scene_of("nowhere", editor.scene().clone()).is_err());
}

#[test]
fn the_agents_undo_in_a_scene_reverses_its_last_change_there() {
    let mut editor = two();
    assert_eq!(editor.agent_undo_steps(), [("a".to_string(), 0), ("b".to_string(), 0)]);
    let mut changed = editor.other_scenes().remove(0).1;
    let handle = changed.solid_handle(0).expect("solid");
    changed.set_field(handle, "x", "7").expect("set");
    editor.adopt_scene_of("b", changed).expect("adopt");
    assert_eq!(editor.agent_undo_steps(), [("a".to_string(), 0), ("b".to_string(), 1)]);
    editor.undo_agent_in("b").expect("undo in b");
    assert!(editor.take_scene_edits().is_empty(), "agent undo must not save into scene a");
    assert_eq!(editor.agent_undo_steps(), [("a".to_string(), 0), ("b".to_string(), 0)]);
    assert!(editor.undo_agent_in("b").is_err(), "nothing more to undo");
    editor.view_scene("b").expect("view b");
    assert_eq!(x_of(&editor, 0), "-1");
}

#[test]
fn a_held_edit_lands_in_its_own_scene_after_the_view_moves() {
    let mut editor = two();
    editor.run("hold").expect("hold on");
    let mut edited = editor.scene().clone();
    let handle = edited.solid_handle(0).expect("solid");
    edited.set_field(handle, "x", "6").expect("set");
    editor.adopt_scene(edited);
    editor.view_scene("b").expect("view b");
    let report = genos_json::parse(&editor.inspect()).expect("json");
    assert_eq!(report.get("held").and_then(Value::as_i64), Some(1));
    editor.set_held_elsewhere(2);
    let report = genos_json::parse(&editor.inspect()).expect("json");
    assert_eq!(report.get("held").and_then(Value::as_i64), Some(3), "held in other scenes counts too");
    editor.run("hold").expect("hold off");
    assert_eq!(x_of(&editor, 0), "-1", "b, in view, did not take a's edit");
    editor.view_scene("a").expect("view a");
    assert_eq!(x_of(&editor, 0), "6", "a took it on release");
}

#[test]
fn an_edit_to_an_unviewed_scene_is_noted_with_its_name_and_rings_nothing() {
    let mut editor = two();
    let mut changed = editor.other_scenes().remove(0).1;
    let handle = changed.solid_handle(0).expect("solid");
    changed.set_field(handle, "x", "7").expect("set");
    editor.adopt_scene_of("b", changed).expect("adopt");
    let report = genos_json::parse(&editor.inspect()).expect("json");
    assert_eq!(report.get("note").and_then(Value::as_str), Some("an agent moved Solid 1 in b"));
    assert_eq!(report.get("pulse").and_then(Value::as_i64), Some(0));
}
