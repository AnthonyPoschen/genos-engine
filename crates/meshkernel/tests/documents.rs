//! Native documents: edited by command objects, with a revision, a journal
//! and undo that never reach another document.

use genos_json::{parse, Value};
use genos_meshkernel::document::{starting_mesh, Documents};

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn open(docs: &mut Documents, name: &str, spec: &str) -> u64 {
    let mesh = starting_mesh(&json(spec)).unwrap_or_default();
    docs.open(name, mesh).unwrap_or(0)
}

fn run(docs: &mut Documents, name: &str, command: &str) -> Result<Value, String> {
    docs.execute(name, "agent", &json(command), None)
}

fn faces(docs: &mut Documents, name: &str) -> u64 {
    run(docs, name, r#"{"command":"describe"}"#).ok().and_then(|v| v.get("faces").and_then(Value::as_u64)).unwrap_or(0)
}

const CUBE: &str = r#"{"primitive":{"kind":"cuboid","size":[2,2,2]}}"#;

#[test]
fn a_document_opens_from_a_primitive_and_describes_itself() {
    let mut docs = Documents::new();
    assert_eq!(open(&mut docs, "crate", CUBE), 1);
    let said = run(&mut docs, "crate", r#"{"command":"describe"}"#).unwrap_or(Value::Null);
    assert_eq!(said.get("vertices").and_then(Value::as_u64), Some(8));
    assert_eq!(said.get("boundary_loops").and_then(Value::as_u64), Some(0));
    assert_eq!(said.get("failures").and_then(Value::as_array).map(<[Value]>::len), Some(0));
    assert_eq!(docs.revision("crate"), Ok(1), "a read does not move the revision");
    assert_eq!(docs.journal("crate").map(|j| j.len()), Ok(0));
}

#[test]
fn two_documents_are_edited_alternately_and_undo_touches_one() {
    let mut docs = Documents::new();
    open(&mut docs, "a", CUBE);
    open(&mut docs, "b", CUBE);
    run(&mut docs, "a", r#"{"command":"extrude_faces","faces":[6],"distance":1}"#).ok();
    run(&mut docs, "b", r#"{"command":"inset_faces","faces":[6],"amount":0.5}"#).ok();
    run(&mut docs, "a", r#"{"command":"loop_cut","edge":[1,2],"position":0.5}"#).ok();
    // The ring now also runs over the raised panel: 6 more faces, not 4.
    assert_eq!((faces(&mut docs, "a"), faces(&mut docs, "b")), (16, 10));
    assert_eq!((docs.revision("a"), docs.revision("b")), (Ok(3), Ok(2)));
    docs.undo("a", "agent").ok();
    assert_eq!((faces(&mut docs, "a"), faces(&mut docs, "b")), (10, 10));
    assert_eq!((docs.revision("a"), docs.revision("b")), (Ok(4), Ok(2)));
    let journal = docs.journal("a").unwrap_or_default();
    let names: Vec<&str> = journal.iter().flat_map(|e| e.commands.iter().map(String::as_str)).collect();
    assert_eq!(names, ["extrude_faces", "loop_cut", "undo"]);
}

#[test]
fn a_list_is_one_edit_and_a_refusal_puts_everything_back() {
    let mut docs = Documents::new();
    open(&mut docs, "a", CUBE);
    let ok = r#"[{"command":"extrude_faces","faces":[6],"distance":1},{"command":"inset_faces","faces":[6],"amount":0.5}]"#;
    let reply = run(&mut docs, "a", ok).unwrap_or(Value::Null);
    assert_eq!(reply.get("replies").and_then(Value::as_array).map(<[Value]>::len), Some(2));
    assert_eq!(docs.revision("a"), Ok(2));
    assert_eq!(docs.journal("a").map(|j| j.len()), Ok(1));
    let bad = r#"[{"command":"extrude_faces","faces":[1],"distance":1},{"command":"delete_faces","faces":[999]}]"#;
    let before = faces(&mut docs, "a");
    let err = run(&mut docs, "a", bad).err().unwrap_or_default();
    assert!(err.contains("command 2") && err.contains("nothing changed"), "{err}");
    assert_eq!(faces(&mut docs, "a"), before);
    assert_eq!(docs.revision("a"), Ok(2));
}

#[test]
fn a_stale_revision_is_refused_with_the_current_one() {
    let mut docs = Documents::new();
    open(&mut docs, "a", CUBE);
    run(&mut docs, "a", r#"{"command":"flip_faces","faces":[1]}"#).ok();
    let err = docs.execute("a", "agent", &json(r#"{"command":"describe"}"#), Some(1)).err().unwrap_or_default();
    assert!(err.contains("revision 2"), "{err}");
}

#[test]
fn primitives_compose_by_add_primitive_then_weld_and_mirror() {
    let mut docs = Documents::new();
    open(&mut docs, "m", "{}");
    run(&mut docs, "m", r#"{"command":"add_primitive","primitive":{"kind":"grid","width":2,"depth":2,"cells_x":2,"cells_z":2},"position":[1,0,0]}"#).ok();
    run(&mut docs, "m", r#"{"command":"mirror","axis":"x"}"#).ok();
    let said = run(&mut docs, "m", r#"{"command":"describe"}"#).unwrap_or(Value::Null);
    assert_eq!(said.get("faces").and_then(Value::as_u64), Some(8));
    assert_eq!(said.get("vertices").and_then(Value::as_u64), Some(15));
    assert_eq!(said.get("boundary_loops").and_then(Value::as_u64), Some(1));
}

#[test]
fn read_returns_ids_and_positions() {
    let mut docs = Documents::new();
    open(&mut docs, "a", CUBE);
    let said = run(&mut docs, "a", r#"{"command":"read"}"#).unwrap_or(Value::Null);
    assert_eq!(said.get("vertices").and_then(|v| v.get("1")).and_then(Value::as_array).map(<[Value]>::len), Some(3));
    assert_eq!(said.get("faces").and_then(|f| f.get("6")).and_then(Value::as_array).map(<[Value]>::len), Some(4));
}

#[test]
fn bad_requests_are_refused_by_name() {
    let mut docs = Documents::new();
    open(&mut docs, "a", CUBE);
    assert!(docs.open("a", genos_meshkernel::Mesh::new()).is_err());
    assert!(docs.open("", genos_meshkernel::Mesh::new()).is_err());
    assert!(run(&mut docs, "nope", r#"{"command":"describe"}"#).is_err());
    let typo = run(&mut docs, "a", r#"{"command":"extrude_faces","face":[6],"distance":1}"#).err().unwrap_or_default();
    assert!(typo.contains("no field face"), "{typo}");
    let unknown = run(&mut docs, "a", r#"{"command":"bevel"}"#).err().unwrap_or_default();
    assert!(unknown.contains("not a native command"), "{unknown}");
    assert!(run(&mut docs, "a", "[]").is_err());
    assert!(docs.undo("a", "agent").is_err());
    assert!(starting_mesh(&json(r#"{"primitive":{"kind":"torus"}}"#)).is_err());
    assert!(starting_mesh(&json(r#"{"primitive":{"kind":"cuboid"},"import":"x"}"#)).is_err());
    assert!(starting_mesh(&json(r#"{"import":"/nonexistent/project"}"#)).is_err());
    assert!(docs.close("a").is_ok());
    assert!(docs.close("a").is_err());
}

#[test]
fn undo_is_exact_and_bounded() {
    let mut docs = Documents::new();
    open(&mut docs, "a", CUBE);
    let before = run(&mut docs, "a", r#"{"command":"read"}"#).unwrap_or(Value::Null);
    run(&mut docs, "a", r#"{"command":"translate_vertices","vertices":[1,2],"delta":[0.5,0,0]}"#).ok();
    docs.undo("a", "agent").ok();
    assert_eq!(run(&mut docs, "a", r#"{"command":"read"}"#).unwrap_or(Value::Null), before);
    for _ in 0..70 {
        run(&mut docs, "a", r#"{"command":"translate_vertices","vertices":[1],"delta":[0.01,0,0]}"#).ok();
    }
    let mut undone = 0;
    while docs.undo("a", "agent").is_ok() {
        undone += 1;
    }
    assert_eq!(undone, genos_meshkernel::document::HISTORY);
}

#[test]
fn a_bevel_is_a_command_that_journals_and_undoes() {
    let mut docs = Documents::new();
    open(&mut docs, "crate", CUBE);
    // The same primitive opens with the same ids, so its top face names the rim.
    let twin = starting_mesh(&json(CUBE)).unwrap_or_default();
    let top = twin
        .model
        .faces
        .values()
        .find(|c| c.iter().all(|v| twin.model.vertices.get(v).is_some_and(|p| p[1] > 0.0)))
        .cloned()
        .unwrap_or_default();
    assert_eq!(top.len(), 4);
    let rim: Vec<String> = (0..4).map(|i| format!("[{},{}]", top[i], top[(i + 1) % 4])).collect();
    let command = format!(r#"{{"command":"bevel_edges","edges":[{}],"width":0.25}}"#, rim.join(","));
    let said = run(&mut docs, "crate", &command).unwrap_or(Value::Null);
    assert_eq!(said.get("added_faces").and_then(Value::as_array).map(<[Value]>::len), Some(4));
    assert_eq!(faces(&mut docs, "crate"), 10);
    assert_eq!(docs.revision("crate"), Ok(2));
    assert_eq!(docs.journal("crate").map(|j| j[0].commands.clone()), Ok(vec!["bevel_edges".to_string()]));
    let refused = run(&mut docs, "crate", r#"{"command":"bevel_edges","edges":[[1,2]],"width":0.25}"#);
    assert!(refused.is_err(), "a lone edge has nowhere to end");
    assert_eq!(docs.revision("crate"), Ok(2));
    docs.undo("crate", "agent").ok();
    assert_eq!(faces(&mut docs, "crate"), 6);
}
