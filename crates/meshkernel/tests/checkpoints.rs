//! Try an edit, score it, keep it or go back; the list logs the choices.

use genos_meshkernel::primitives;

#[test]
fn a_revert_brings_the_mesh_back_and_the_next_try_branches_from_it() {
    let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let start = mesh.model.clone();
    assert!(mesh.checkpoint("base", "the block", Some(0.5)).is_ok());
    mesh.selection.vertices = mesh.model.vertices.keys().copied().collect();
    assert!(mesh.to_sphere(1.0).is_ok());
    assert!(mesh.checkpoint("round", "to_sphere 1.0", Some(0.4)).is_ok());
    assert!(mesh.revert_to("base").is_ok());
    assert_eq!(mesh.model, start);
    assert!(mesh.checkpoint("other", "a second try", Some(0.7)).is_ok());
    let log = mesh.checkpoint_log();
    let names: Vec<&str> = log.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["base", "round", "other"]);
    assert_eq!(log[2].parent.as_deref(), Some("base"));
    assert!(log[1].delta.is_some_and(|d| (d + 0.1).abs() < 1e-9));
    assert!(log[2].delta.is_some_and(|d| (d - 0.2).abs() < 1e-9));
    assert!(mesh.revert_to("missing").is_err());
    assert!(mesh.checkpoint("", "", None).is_err());
}

#[test]
fn checkpoints_and_their_log_survive_a_save_and_load() {
    let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    let start = mesh.model.clone();
    assert!(mesh.checkpoint("base", "the block", Some(0.5)).is_ok());
    mesh.selection.vertices = mesh.model.vertices.keys().copied().collect();
    assert!(mesh.to_sphere(1.0).is_ok());
    assert!(mesh.checkpoint("round", "to_sphere 1.0", Some(0.4)).is_ok());
    let back = genos_meshkernel::Mesh::load_text(&mesh.save_text());
    assert!(back.is_ok(), "{back:?}");
    let mut back = back.unwrap_or_default();
    assert_eq!(back.checkpoint_log(), mesh.checkpoint_log());
    assert_eq!(back.current_checkpoint.as_deref(), Some("round"));
    assert!(back.revert_to("base").is_ok());
    assert_eq!(back.model, start);
}

#[test]
fn pruning_drops_old_snapshots_but_keeps_the_log_and_the_current_line() {
    let mut mesh = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    for (i, name) in ["a", "b", "c", "d"].iter().enumerate() {
        mesh.selection.vertices = mesh.model.vertices.keys().copied().collect();
        assert!(mesh.to_sphere(0.1).is_ok());
        assert!(mesh
            .checkpoint(
                name,
                "a step",
                Some(f64::from(u32::try_from(i).unwrap_or(0)))
            )
            .is_ok());
    }
    assert!(mesh.revert_to("b").is_ok());
    assert!(mesh.checkpoint("e", "a branch", Some(9.0)).is_ok());
    let before = mesh.save_text().len();
    let dropped = mesh.prune_checkpoints(1);
    assert_eq!(
        dropped, 2,
        "c and d go; e (newest), b and a (its line) stay"
    );
    assert_eq!(mesh.checkpoint_log().len(), 5, "every log entry stays");
    assert!(mesh.save_text().len() < before);
    assert!(mesh.revert_to("c").is_err());
    assert!(mesh.revert_to("a").is_ok());
    let back = genos_meshkernel::Mesh::load_text(&mesh.save_text()).unwrap_or_default();
    assert_eq!(back.checkpoint_log().len(), 5);
}

#[test]
fn a_checkpoint_replies_with_itself_and_the_count_not_the_whole_log() {
    use genos_json::{parse, Value};
    use genos_meshkernel::document::{starting_mesh, Documents};
    let mut docs = Documents::new();
    let mesh = starting_mesh(&parse(r#"{"primitive":{"kind":"cuboid","size":[1,1,1]}}"#).unwrap_or(Value::Null)).unwrap_or_default();
    assert!(docs.open("box", mesh).is_ok());
    let mut reply = Value::Null;
    for (name, note) in [("a", "first"), ("b", "second"), ("c", "third")] {
        let command = parse(&format!(r#"{{"command":"checkpoint","name":"{name}","note":"{note}"}}"#)).unwrap_or(Value::Null);
        reply = docs.execute("box", "agent", &command, None).unwrap_or(Value::Null);
    }
    assert_eq!(reply.get("count").and_then(Value::as_u64), Some(3), "{reply:?}");
    assert_eq!(reply.get("current").and_then(Value::as_str), Some("c"));
    let made = reply.get("checkpoint").cloned().unwrap_or(Value::Null);
    assert_eq!(made.get("note").and_then(Value::as_str), Some("third"));
    assert_eq!(made.get("parent").and_then(Value::as_str), Some("b"));
    assert!(reply.get("checkpoints").is_none(), "checkpoint_list has the log");
    let list = docs.execute("box", "agent", &parse(r#"{"command":"checkpoint_list"}"#).unwrap_or(Value::Null), None).unwrap_or(Value::Null);
    assert_eq!(list.get("checkpoints").and_then(Value::as_array).map(<[Value]>::len), Some(3));
}
