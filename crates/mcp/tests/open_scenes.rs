//! Agent tools reach a scene the editor holds but does not show.
//!
//! A standalone host can edit an open scene by name and leave the view untouched.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "a test aborts when a fixture fails"
)]

use genos_mcp::json::{self, Value};
use genos_mcp::{inspect, open_scenes, Host};
use genos_scene::{Camera, Floor, Light, Scene, Shape, Solid, Vec3};

fn room() -> Scene {
    Scene::from_lists(
        Floor {
            position: Vec3::ZERO,
            half_x: 8.0,
            half_z: 8.0,
            color: [0.4, 0.4, 0.4],
        },
        Vec::new(),
        vec![Solid {
            shape: Shape::Square,
            position: Vec3::ZERO,
            size: 1.0,
            height: 1.0,
            color: [0.8, 0.1, 0.1],
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
        }],
        vec![Light {
            position: Vec3::new(0.0, 2.0, 0.0),
            color: [1.0, 1.0, 1.0],
            direction: Vec3::ZERO,
        }],
    )
}

/// The tool state is process-wide, so the tests take turns.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn call(name: &str, args: &str) -> Result<Value, String> {
    inspect::dispatch(name, &json::parse(args).expect("args"))
}

fn solid_id(scene: &str) -> String {
    let rows = call("list_entities", &format!(r#"{{"scene":"{scene}"}}"#)).expect("list");
    rows.as_array()
        .expect("rows")
        .iter()
        .find(|row| row.get("name").and_then(Value::as_str) == Some("solid"))
        .and_then(|row| row.get("id"))
        .and_then(Value::as_str)
        .expect("solid id")
        .to_string()
}

fn x_of(scene: &str, id: &str) -> f64 {
    let row = call("get_entity", &format!(r#"{{"id":"{id}","scene":"{scene}"}}"#)).expect("entity");
    row.get("transform")
        .and_then(|value| value.get("translation"))
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .and_then(Value::as_f64)
        .expect("x")
}

#[test]
fn a_tool_call_names_an_open_scene_and_leaves_the_viewed_one_alone() {
    let _turn = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let _host = Host::new(room(), Camera::new(0.0, 4.0, 0.0));
    open_scenes::publish("a", vec![("b".to_string(), room())]);
    let id = solid_id("b");
    let moved = call("set_transform", &format!(r#"{{"id":"{id}","translation":[4,0,1],"scene":"b"}}"#)).expect("move b");
    assert_eq!(moved.get("undo_steps").and_then(Value::as_u64), Some(1));
    assert!((x_of("b", &id) - 4.0).abs() < 0.001);
    assert!(x_of("a", &id).abs() < 0.001, "the viewed scene did not move");
    assert!(x_of("a", &id).abs() < 0.001);
    let omitted = call("get_entity", &format!(r#"{{"id":"{id}"}}"#)).expect("viewed by default");
    assert!(omitted.get("id").is_some());

    let taken = open_scenes::take_edits();
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].0, "b");
    assert_eq!(open_scenes::take_edits().len(), 0, "an edit is taken once");

    let undone = call("undo", r#"{"scene":"b"}"#).expect("undo b");
    assert_eq!(undone.get("undo_steps").and_then(Value::as_u64), Some(0));
    assert_eq!(open_scenes::take_undo_requests(), [Some("b".to_string())], "the editor undoes it");
    assert!(call("undo", r#"{"scene":"b"}"#).is_err(), "b has nothing more to undo");
    assert!(call("undo", "{}").is_err(), "the viewed scene has no agent change here");
    open_scenes::publish_steps(2, vec![("b".to_string(), 0)]);
    assert!(call("undo", "{}").is_ok(), "the editor's count is what counts");
}

#[test]
fn an_unknown_scene_is_refused_and_the_viewed_name_means_the_view() {
    let _turn = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let _host = Host::new(room(), Camera::new(0.0, 4.0, 0.0));
    open_scenes::publish("a", vec![("b".to_string(), room())]);
    assert!(call("list_entities", r#"{"scene":"nowhere"}"#).is_err());
    let rows = call("list_entities", r#"{"scene":"a"}"#).expect("the viewed scene by name");
    assert!(rows.as_array().is_some_and(|rows| !rows.is_empty()));
}

#[test]
fn simultaneous_writers_cannot_replace_an_accepted_edit_from_the_same_revision() {
    let _turn = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let _host = Host::new(room(), Camera::new(0.0, 4.0, 0.0));
    open_scenes::publish("a", vec![("b".to_string(), room())]);
    let id = solid_id("b");
    let row = call("get_entity", &format!(r#"{{"scene":"b","id":"{id}"}}"#)).expect("read b");
    let base = row.get("revision").and_then(Value::as_u64).expect("revision of b");
    let replies = std::thread::scope(|scope| {
        let writers = [4, 9].map(|x| {
            let args = format!(r#"{{"scene":"b","id":"{id}","translation":[{x},0,0],"expected_revision":{base}}}"#);
            scope.spawn(move || (x, call("set_transform", &args)))
        });
        writers.map(|writer| writer.join().expect("writer"))
    });
    let (x, accepted) = replies.iter().find_map(|(x, r)| r.as_ref().ok().map(|r| (*x, r))).expect("one edit accepted");
    assert_eq!(accepted.get("revision").and_then(Value::as_u64), Some(base + 1));
    let rejected = replies.iter().find_map(|(_, r)| r.as_ref().err()).expect("one stale edit refused");
    let conflict = json::parse(rejected).expect("stale conflict");
    assert_eq!(conflict.get("revision").and_then(Value::as_u64), Some(base + 1));
    assert_eq!(conflict.get("changed_targets"), Some(&json::array(vec![json::string(&id)])));
    open_scenes::publish("a", vec![("b".to_string(), room())]);
    assert!((x_of("b", &id) - f64::from(x)).abs() < 0.001);
    assert!(x_of("a", &id).abs() < 0.001);
}
