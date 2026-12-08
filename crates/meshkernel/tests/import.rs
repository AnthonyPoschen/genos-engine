//! `import_document`: a saved document comes in as a nested part, rigid on a bone or with its own weights.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::{starting_mesh, Documents};

fn go(docs: &mut Documents, name: &str, c: &str) -> Result<Value, String> {
    docs.execute(name, "agent", &parse(c).unwrap_or(Value::Null), None)
}

fn cube(docs: &mut Documents, name: &str) {
    let mesh = starting_mesh(&parse(r#"{"primitive":{"kind":"cuboid","size":[1,1,1]}}"#).unwrap_or(Value::Null)).unwrap_or_default();
    docs.open(name, mesh).ok();
}

#[test]
fn a_saved_prop_comes_in_as_a_nested_part_on_a_bone_and_selected() {
    let dir = common::unique_temp_dir();
    let path = dir.join("rifle.json");
    let mut docs = Documents::new();
    cube(&mut docs, "rifle");
    let all: Vec<u64> = docs.value("rifle").map_or_else(|_| Vec::new(), |m| m.model.vertices.keys().copied().collect());
    go(&mut docs, "rifle", &format!(r#"{{"command":"add_part","name":"stock","vertices":{all:?}}}"#)).ok();
    go(&mut docs, "rifle", r#"{"command":"set_part_color","name":"stock","color":[0.1,0.1,0.1]}"#).ok();
    let saved = go(&mut docs, "rifle", &format!(r#"{{"command":"save","path":"{}"}}"#, path.display()));
    assert!(saved.is_ok(), "{saved:?}");

    cube(&mut docs, "mannequin");
    go(&mut docs, "mannequin", r#"{"command":"add_part","name":"body","faces":[1]}"#).ok();
    go(&mut docs, "mannequin", r#"{"command":"add_bone","name":"hand","position":[0,0,0],"tail":[0,1,0]}"#).ok();
    let reply = go(&mut docs, "mannequin", &format!(r#"{{"command":"import_document","path":"{}","bone":"hand"}}"#, path.display()));
    let reply = reply.unwrap_or(Value::Null);
    assert_eq!(reply.get("part").and_then(Value::as_str), Some("rifle"), "named after the file: {reply:?}");
    assert_eq!(reply.get("unweighted").and_then(Value::as_u64), Some(0));
    let mesh = docs.value("mannequin").cloned().unwrap_or_default();
    assert_eq!(mesh.model.faces.len(), 12);
    assert_eq!(mesh.parts.get("stock").and_then(|p| p.parent.clone()).as_deref(), Some("rifle"));
    assert_eq!(mesh.parts.get("stock").and_then(|p| p.color), Some([0.1, 0.1, 0.1]));
    assert_eq!(mesh.part_vertices("rifle", true).map_or(0, |v| v.len()), 8);
    assert_eq!(mesh.selection.faces.len(), 6, "the new faces are selected");
    let rigid = mesh.part_vertices("rifle", true).unwrap_or_default().iter().all(|v| {
        mesh.model.weights.get(v).is_some_and(|w| w.len() == 1 && w[0].bone == "hand")
    });
    assert!(rigid, "every new vertex follows the hand");

    let again = go(&mut docs, "mannequin", &format!(r#"{{"command":"import_document","path":"{}"}}"#, path.display()));
    assert!(again.is_err(), "the part names are taken");
    let missing = go(&mut docs, "mannequin", &format!(r#"{{"command":"import_document","path":"{}","part":"m4","bone":"ghost"}}"#, path.display()));
    assert!(missing.is_err(), "an unknown bone is refused");
    let mut direct = docs.value("mannequin").cloned().unwrap_or_default();
    let before_verts = direct.model.vertices.len();
    let prop = docs.value("rifle").cloned().unwrap_or_default();
    let bad_parent = direct.import_document(&prop, "m4", Some("no_such_parent"), None);
    assert!(bad_parent.is_err(), "an unknown parent part is refused");
    assert_eq!(direct.model.vertices.len(), before_verts, "a refused import leaves the mesh untouched");
    let _ = std::fs::remove_dir_all(dir);
}
