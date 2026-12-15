//! The change record: each change has its author, Ctrl+Z undoes a person's
//! change and skips an agent's, "undo agent" undoes the agent's last batch,
//! and an undo that would write over a later change is refused.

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


fn x_of(editor: &mut Editor, name: &str) -> i64 {
    editor.drive(&format!(r#"{{"do":"select_name","name":"{name}"}}"#)).expect("select");
    let report = genos_json::parse(&editor.inspect()).expect("json");
    report.get("x_bits").and_then(Value::as_i64).expect("x_bits")
}

fn set_x(editor: &mut Editor, name: &str, value: &str) {
    editor.drive(&format!(r#"{{"do":"select_name","name":"{name}"}}"#)).expect("select");
    editor.drive(&format!(r#"{{"do":"set_field","field":"x","value":"{value}"}}"#)).expect("set");
}

/// A person's nudge: the move gizmo dragged along x.
fn nudge(editor: &mut Editor, name: &str) {
    editor.drive(&format!(r#"{{"do":"select_name","name":"{name}"}}"#)).expect("select");
    editor.drive(r#"{"do":"gizmo","mode":"translate"}"#).expect("move");
    let at = editor.gizmo_handle_pixel("translate.x").expect("move handle");
    editor.drag_gizmo(at, [at[0] + 40.0, at[1]]).expect("drag");
}

fn changes(editor: &Editor) -> Vec<(String, String)> {
    let report = genos_json::parse(&editor.inspect()).expect("json");
    report
        .get("changes")
        .and_then(Value::as_array)
        .expect("changes")
        .iter()
        .map(|row| {
            let text = |key: &str| row.get(key).and_then(Value::as_str).expect("text").to_string();
            (text("author"), text("label"))
        })
        .collect()
}

#[test]
fn ctrl_z_undoes_the_nudge_and_leaves_the_agents_edit() {
    let mut editor = demo();
    let first = x_of(&mut editor, "Solid 1");
    let second = x_of(&mut editor, "Solid 2");
    nudge(&mut editor, "Solid 1");
    let nudged = x_of(&mut editor, "Solid 1");
    assert_ne!(nudged, first, "the nudge moved nothing");
    set_x(&mut editor, "Solid 2", "3.5");
    let agent_moved = x_of(&mut editor, "Solid 2");
    assert_ne!(agent_moved, second);
    let who: Vec<String> = changes(&editor).into_iter().map(|row| row.0).collect();
    assert_eq!(who, ["an agent", "you"], "newest first");

    editor.run("undo").expect("Ctrl+Z");
    assert_eq!(x_of(&mut editor, "Solid 1"), first, "the nudge is undone");
    assert_eq!(x_of(&mut editor, "Solid 2"), agent_moved, "the agent's edit stays");
    assert!(editor.run("undo").is_err(), "there is no change of yours left");
}

#[test]
fn undo_agent_undoes_the_agents_last_batch_and_skips_yours() {
    let mut editor = demo();
    let first = x_of(&mut editor, "Solid 1");
    let second = x_of(&mut editor, "Solid 2");
    set_x(&mut editor, "Solid 2", "3.5");
    nudge(&mut editor, "Solid 1");
    let nudged = x_of(&mut editor, "Solid 1");
    editor.run("undo_agent").expect("undo agent");
    assert_eq!(x_of(&mut editor, "Solid 2"), second, "the agent's edit is undone");
    assert_eq!(x_of(&mut editor, "Solid 1"), nudged, "your nudge stays");
    assert_ne!(nudged, first);
    editor.run("redo").expect_err("redo is yours: nothing of yours was undone");
}

#[test]
fn an_agent_undoes_its_own_batch_through_drive() {
    let mut editor = demo();
    let second = x_of(&mut editor, "Solid 2");
    set_x(&mut editor, "Solid 2", "3.5");
    nudge(&mut editor, "Solid 1");
    editor.drive(r#"{"do":"command","id":"undo"}"#).expect("agent undo");
    assert_eq!(x_of(&mut editor, "Solid 2"), second);
    assert_eq!(changes(&editor).len(), 1, "your nudge is still recorded");
    editor.drive(r#"{"do":"command","id":"redo"}"#).expect("agent redo");
    assert_ne!(x_of(&mut editor, "Solid 2"), second);
}

#[test]
fn an_undo_that_would_overwrite_a_later_change_is_refused_and_names_it() {
    let mut editor = demo();
    nudge(&mut editor, "Solid 1");
    set_x(&mut editor, "Solid 1", "3.5");
    let agent_moved = x_of(&mut editor, "Solid 1");
    let why = editor.run("undo").expect_err("blocked");
    assert!(why.contains("blocked") && why.contains("an agent") && why.contains("set x of Solid 1"), "{why}");
    assert_eq!(x_of(&mut editor, "Solid 1"), agent_moved, "a refused undo changes nothing");
    editor.run("undo_agent").expect("the agent's own change undoes first");
    editor.run("undo").expect("then yours is clear");
}

#[test]
fn the_record_keeps_far_more_than_thirty_two_changes() {
    let mut editor = demo();
    for step in 0..100 {
        set_x(&mut editor, "Solid 1", &format!("{}.5", step % 7));
    }
    assert_eq!(changes(&editor).len(), 32, "inspect lists the newest 32");
    let report = genos_json::parse(&editor.inspect()).expect("json");
    assert_eq!(report.get("undo_len").and_then(Value::as_i64), Some(100));
}

#[test]
fn an_mcp_edit_outside_drive_is_recorded_as_the_agents() {
    let mut editor = demo();
    nudge(&mut editor, "Solid 1");
    let nudged = x_of(&mut editor, "Solid 1");
    let second = x_of(&mut editor, "Solid 2");
    // What the MCP server does: edit its copy of the scene, then the editor adopts it.
    let mut edited = editor.scene().clone();
    let handle = edited.solid_handle(1).expect("solid 2");
    edited.set_field(handle, "x", "3.5").expect("mcp edit");
    editor.adopt_scene(edited);
    assert_ne!(x_of(&mut editor, "Solid 2"), second, "the edit landed");
    let who: Vec<String> = changes(&editor).into_iter().map(|row| row.0).collect();
    assert_eq!(who, ["an agent", "you"]);
    editor.run("undo").expect("Ctrl+Z");
    assert_ne!(x_of(&mut editor, "Solid 2"), second, "Ctrl+Z skipped the MCP edit");
    assert_ne!(x_of(&mut editor, "Solid 1"), nudged, "Ctrl+Z undid the nudge");
    editor.run("undo_agent").expect("undo agent");
    assert_eq!(x_of(&mut editor, "Solid 2"), second, "undo agent reversed the MCP edit");
}

#[test]
fn the_hold_switch_queues_an_mcp_edit_and_applies_it_when_it_goes_off() {
    let mut editor = demo();
    let first = x_of(&mut editor, "Solid 1");
    editor.run("hold").expect("hold on");
    assert!(editor.holding());
    let mut edited = editor.scene().clone();
    let handle = edited.solid_handle(0).expect("solid");
    edited.set_field(handle, "x", "3.5").expect("mcp edit");
    editor.adopt_scene(edited);
    assert_eq!(x_of(&mut editor, "Solid 1"), first, "a held edit does not land");
    assert_eq!(changes(&editor).len(), 0, "nothing is recorded while held");
    let report = genos_json::parse(&editor.inspect()).expect("json");
    assert_eq!(report.get("held").and_then(Value::as_i64), Some(1));
    editor.run("hold").expect("hold off");
    assert_ne!(x_of(&mut editor, "Solid 1"), first, "the queued edit lands on release");
    assert_eq!(changes(&editor)[0].0, "an agent");
}

#[test]
fn an_mcp_birth_and_death_are_recorded_and_undo_agent_reverses_them() {
    let mut editor = demo();
    let count = editor.scene().solid_len();
    let mut edited = editor.scene().clone();
    let extra = edited.solid_at(0).expect("solid").clone();
    edited.push_solid(extra);
    let _ = edited.remove_solid(1);
    editor.adopt_scene(edited);
    assert_eq!(editor.scene().solid_len(), count);
    let labels: Vec<String> = changes(&editor).into_iter().map(|row| row.1).collect();
    assert!(labels.iter().any(|label| label.starts_with("add ")), "{labels:?}");
    assert!(labels.iter().any(|label| label.starts_with("delete ")), "{labels:?}");
    editor.run("undo_agent").expect("undo agent");
    assert_eq!(editor.scene().solid_len(), count);
    assert_eq!(changes(&editor).len(), 0);
}

#[test]
fn an_mcp_edit_leaves_a_one_line_note_and_a_ring_that_fades() {
    let mut editor = demo();
    let report = genos_json::parse(&editor.inspect()).expect("json");
    assert_eq!(report.get("note").and_then(Value::as_str), Some(""));
    let mut edited = editor.scene().clone();
    let handle = edited.solid_handle(0).expect("solid");
    edited.set_field(handle, "x", "3.5").expect("mcp edit");
    editor.adopt_scene(edited);
    let report = genos_json::parse(&editor.inspect()).expect("json");
    assert_eq!(report.get("note").and_then(Value::as_str), Some("an agent moved Solid 1"));
    assert_eq!(report.get("pulse").and_then(Value::as_i64), Some(1));
    let ring = editor.paint().strokes.len();
    assert!(ring >= 4, "a ring of strokes is drawn round the changed object: {ring}");
    for _ in 0..60 {
        let _ = editor.paint();
    }
    let report = genos_json::parse(&editor.inspect()).expect("json");
    assert_eq!(report.get("pulse").and_then(Value::as_i64), Some(0), "the ring is gone");
    assert_eq!(report.get("note").and_then(Value::as_str), Some("an agent moved Solid 1"), "the note stays");
}
