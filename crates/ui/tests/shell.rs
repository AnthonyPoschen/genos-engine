//! The editor dock, the curve editor, and the node wires.
//!
//! Headless. The checks read `DockShell::inspect` and `DockShell::drive`, which
//! is the JSON an agent uses.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_json::Value;
use genos_ui::{DockPointer, DockShell, GrabKind, CLEAR_COLOR};

const VIEW: [f32; 2] = [1280.0, 720.0];

fn inspect(shell: &DockShell) -> Value {
    genos_json::parse(&shell.inspect(VIEW)).expect("inspect json")
}

fn as_number(value: &Value) -> f64 {
    value.as_f64().expect("number")
}

fn number(value: &Value, key: &str) -> f64 {
    as_number(value.get(key).expect(key))
}

fn near(left: f64, right: f64) -> bool {
    (left - right).abs() <= 1.0e-3
}

fn key(doc: &Value, id: u64) -> &Value {
    let channels = doc
        .get("channels")
        .and_then(Value::as_array)
        .expect("channels");
    channels
        .iter()
        .find_map(|channel| {
            channel
                .get("keys")
                .and_then(Value::as_array)
                .and_then(|keys| {
                    keys.iter()
                        .find(|key| key.get("id").and_then(Value::as_u64) == Some(id))
                })
        })
        .expect("key")
}

fn pair(key: &Value, field: &str) -> [f64; 2] {
    let values = key.get(field).and_then(Value::as_array).expect(field);
    [as_number(&values[0]), as_number(&values[1])]
}

fn press(shell: &mut DockShell, x: f32, y: f32, down: bool) {
    shell.pointer(
        VIEW,
        DockPointer {
            x,
            y,
            down,
            wheel: 0.0,
        },
    );
}

#[test]
fn the_dock_shows_four_panels_and_the_clear_target() {
    let shell = DockShell::editor();
    let frame = shell.frame(VIEW);
    assert_eq!(frame.leaves.len(), 4);
    let names: Vec<_> = frame.leaves.iter().map(|leaf| leaf.name).collect();
    assert_eq!(names, ["outliner", "viewport", "inspector", "bottom"]);
    for (index, leaf) in frame.leaves.iter().enumerate() {
        assert!(
            leaf.content.w > 40.0 && leaf.content.h > 40.0,
            "{}",
            leaf.name
        );
        for other in frame.leaves.iter().skip(index + 1) {
            let overlaps = leaf.content.x < other.content.x + other.content.w
                && other.content.x < leaf.content.x + leaf.content.w
                && leaf.content.y < other.content.y + other.content.h
                && other.content.y < leaf.content.y + leaf.content.h;
            assert!(!overlaps, "{} overlaps {}", leaf.name, other.name);
        }
    }
    assert!(frame.shows_clear(CLEAR_COLOR));
    let doc = inspect(&shell);
    assert_eq!(
        doc.get("clear_target")
            .and_then(|value| value.get("shown"))
            .and_then(Value::as_str),
        Some("clear")
    );
    assert!(near(
        number(doc.get("clear_target").expect("target"), "width"),
        64.0
    ));
    assert_eq!(
        doc.get("bottom_tab").and_then(Value::as_str),
        Some("curves")
    );
    assert_eq!(doc.get("selection_name").and_then(Value::as_str), Some("X"));
    assert_eq!(
        doc.get("loop")
            .and_then(|value| value.get("on"))
            .and_then(Value::as_bool),
        Some(true)
    );
}

#[test]
fn a_key_snaps_and_undo_restores_it() {
    let mut shell = DockShell::editor();
    shell.drive(r#"{"op":"snap","step":0.1}"#).expect("snap");
    shell
        .drive(r#"{"op":"key","id":11,"time":0.26,"value":0.4}"#)
        .expect("key");
    let moved = number(key(&inspect(&shell), 11), "time");
    assert!(near(moved, 0.3), "{moved}");
    shell.drive(r#"{"op":"undo"}"#).expect("undo");
    assert!(near(number(key(&inspect(&shell), 11), "time"), 0.0));
    shell.drive(r#"{"op":"redo"}"#).expect("redo");
    assert!(near(number(key(&inspect(&shell), 11), "time"), 0.3));
}

#[test]
fn hermite_mirrors_a_tangent_and_bezier_does_not() {
    let mut shell = DockShell::editor();
    let before = pair(key(&inspect(&shell), 11), "tan_in");
    shell
        .drive(r#"{"op":"tangent","id":11,"side":"out","time":0.4,"value":0.2}"#)
        .expect("tangent");
    let doc = inspect(&shell);
    let outgoing = pair(key(&doc, 11), "tan_out");
    let incoming = pair(key(&doc, 11), "tan_in");
    assert!(near(outgoing[0], 0.4) && near(outgoing[1], 0.2));
    assert!(
        near(incoming[0], -0.4) && near(incoming[1], -0.2),
        "{incoming:?}"
    );
    shell.drive(r#"{"op":"undo"}"#).expect("undo");
    shell
        .drive(r#"{"op":"interp","channel":1,"kind":"bezier"}"#)
        .expect("interp");
    shell
        .drive(r#"{"op":"tangent","id":11,"side":"out","time":0.4,"value":0.2}"#)
        .expect("tangent");
    let kept = pair(key(&inspect(&shell), 11), "tan_in");
    assert!(
        near(kept[0], before[0]) && near(kept[1], before[1]),
        "{kept:?} {before:?}"
    );
}

#[test]
fn ease_in_out_is_halfway_at_the_middle_of_the_span() {
    let mut shell = DockShell::editor();
    shell
        .drive(r#"{"op":"ease","channel":1,"kind":"in_out"}"#)
        .expect("ease");
    shell
        .drive(r#"{"op":"playhead","time":0.3}"#)
        .expect("playhead");
    let value = number(&inspect(&shell), "value_at_playhead");
    assert!(near(value, 0.5), "{value}");
    let doc = inspect(&shell);
    assert!(near(number(key(&doc, 11), "time"), 0.0));
    assert!(near(number(key(&doc, 12), "value"), 1.0));
}

#[test]
fn an_agent_sets_a_wire_and_a_second_run_inspects_the_same_text() {
    let mut first = DockShell::editor();
    let mut second = DockShell::editor();
    let command = r#"{"op":"wire","input":201,"output":102}"#;
    first.drive(command).expect("wire");
    second.drive(command).expect("wire");
    assert_eq!(first.inspect(VIEW), second.inspect(VIEW));
    let wires = inspect(&first)
        .get("wires")
        .and_then(Value::as_array)
        .expect("wires")
        .to_vec();
    assert_eq!(wires.len(), 1);
    assert_eq!(wires[0].get("output").and_then(Value::as_u64), Some(102));
    assert!(first
        .drive(r#"{"op":"wire","input":101,"output":102}"#)
        .is_err());
    first.drive(r#"{"op":"undo"}"#).expect("undo");
    let restored = inspect(&first);
    let wires = restored
        .get("wires")
        .and_then(Value::as_array)
        .expect("wires");
    assert_eq!(wires[0].get("output").and_then(Value::as_u64), Some(101));
}

#[test]
fn a_miss_does_not_move_a_key_and_undo_of_nothing_fails() {
    let mut shell = DockShell::editor();
    let before = shell.inspect(VIEW);
    press(&mut shell, 2.0, 2.0, true);
    press(&mut shell, 40.0, 2.0, true);
    press(&mut shell, 40.0, 2.0, false);
    assert_eq!(shell.inspect(VIEW), before);
    assert!(shell.drive(r#"{"op":"undo"}"#).is_err());
    let frame = shell.frame(VIEW);
    let key = frame
        .grabs
        .iter()
        .find(|grab| grab.kind == GrabKind::Key && grab.id == 11)
        .expect("key");
    press(&mut shell, key.x, key.y, true);
    press(&mut shell, key.x, key.y, false);
    assert_eq!(
        inspect(&shell).get("selection").and_then(Value::as_u64),
        Some(11)
    );
    shell.drive(r#"{"op":"undo"}"#).expect("undo selection");
    assert_eq!(
        inspect(&shell)
            .get("selection_name")
            .and_then(Value::as_str),
        Some("X")
    );
}

#[test]
fn a_ratio_past_either_end_clamps_to_that_end() {
    assert!((genos_ui::dock::clamp_ratio(0.01) - 0.15).abs() < 0.001);
    assert!((genos_ui::dock::clamp_ratio(2.0) - 0.85).abs() < 0.001);
    assert!((genos_ui::dock::clamp_ratio(f32::INFINITY) - 0.85).abs() < 0.001);
    assert!((genos_ui::dock::clamp_ratio(f32::NEG_INFINITY) - 0.15).abs() < 0.001);
    assert!((genos_ui::dock::clamp_ratio(f32::NAN) - 0.15).abs() < 0.001);
}

#[test]
fn a_split_ratio_stays_inside_the_panel_range() {
    let mut shell = DockShell::editor();
    shell
        .drive(r#"{"op":"ratio","id":2,"value":0.01}"#)
        .expect("ratio");
    let ratios = inspect(&shell)
        .get("ratios")
        .and_then(Value::as_array)
        .expect("ratios")
        .to_vec();
    let left = ratios
        .iter()
        .find(|ratio| ratio.get("id").and_then(Value::as_u64) == Some(2))
        .expect("split 2");
    assert!(
        near(number(left, "value"), 0.15),
        "{}",
        number(left, "value")
    );
    shell
        .drive(r#"{"op":"insert_key","channel":1,"time":0.3,"value":0.5}"#)
        .expect("insert");
    assert_eq!(
        inspect(&shell)
            .get("channels")
            .and_then(Value::as_array)
            .expect("channels")[0]
            .get("keys")
            .and_then(Value::as_array)
            .expect("keys")
            .len(),
        3
    );
    shell.drive(r#"{"op":"undo"}"#).expect("undo");
    assert_eq!(
        inspect(&shell)
            .get("channels")
            .and_then(Value::as_array)
            .expect("channels")[0]
            .get("keys")
            .and_then(Value::as_array)
            .expect("keys")
            .len(),
        2
    );
}

#[test]
fn a_pointer_drags_a_tangent_and_a_node() {
    let mut shell = DockShell::editor();
    let frame = shell.frame(VIEW);
    let handle = frame
        .grabs
        .iter()
        .find(|grab| grab.kind == GrabKind::TangentOut && grab.id == 11)
        .expect("outgoing tangent");
    press(&mut shell, handle.x, handle.y, true);
    press(&mut shell, handle.x + 24.0, handle.y - 12.0, true);
    press(&mut shell, handle.x + 24.0, handle.y - 12.0, false);
    let doc = inspect(&shell);
    let outgoing = pair(key(&doc, 11), "tan_out");
    let incoming = pair(key(&doc, 11), "tan_in");
    assert!(
        near(incoming[0], -outgoing[0]) && near(incoming[1], -outgoing[1]),
        "{incoming:?} {outgoing:?}"
    );
    shell.drive(r#"{"op":"tab","index":1}"#).expect("tab");
    let frame = shell.frame(VIEW);
    let node = frame
        .grabs
        .iter()
        .find(|grab| grab.kind == GrabKind::Node && grab.id == 301)
        .expect("scale node");
    let x = node.x + node.w * 0.5;
    let y = node.y + node.h * 0.5;
    press(&mut shell, x, y, true);
    press(&mut shell, x + 40.0, y, true);
    press(&mut shell, x + 40.0, y, false);
    let nodes = inspect(&shell)
        .get("nodes")
        .and_then(Value::as_array)
        .expect("nodes")
        .to_vec();
    let scale = nodes
        .iter()
        .find(|node| node.get("id").and_then(Value::as_u64) == Some(301))
        .expect("scale");
    assert!(near(number(scale, "x"), 64.0), "{}", number(scale, "x"));
    shell.drive(r#"{"op":"undo"}"#).expect("undo");
    let nodes = inspect(&shell)
        .get("nodes")
        .and_then(Value::as_array)
        .expect("nodes")
        .to_vec();
    let scale = nodes
        .iter()
        .find(|node| node.get("id").and_then(Value::as_u64) == Some(301))
        .expect("scale");
    assert!(near(number(scale, "x"), 24.0), "{}", number(scale, "x"));
}

#[test]
fn the_headless_script_passes_and_the_planted_bug_fails() {
    let proof = DockShell::prove(false).expect("prove");
    assert_eq!(proof.panels, 4);
    assert_eq!(proof.wires, 1);
    assert_eq!(proof.undo, 0);
    assert!(near(f64::from(proof.key_time), 0.0));
    assert!(near(f64::from(proof.clear[0]), f64::from(CLEAR_COLOR[0])));
    assert!(DockShell::prove(true).is_err());
}
