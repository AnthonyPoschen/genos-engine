#![allow(
    clippy::panic,
    reason = "a fixture that cannot be built has nothing to assert"
)]
//! Vertices join an existing part, and a fill can put what it makes into one.

use std::collections::{BTreeMap, BTreeSet};

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("p", "agent", &parse(text).unwrap_or(Value::Null), None)
        .map(|v| v.get("reply").cloned().unwrap_or(v))
}

/// A cylinder with its top cap removed and a `wall` part over every vertex.
fn open_top() -> (Documents, Vec<u64>) {
    let mut mesh = primitives::cylinder(0.5, 1.0, 16).unwrap_or_default();
    let top: Vec<u64> = mesh
        .model
        .faces
        .iter()
        .filter(|(_, c)| c.len() == 16 && c.iter().all(|v| mesh.model.vertices[v][1] > 0.4))
        .map(|(f, _)| *f)
        .collect();
    if let Err(e) = mesh.delete_faces(&top) {
        panic!("{e}");
    }
    let all: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    if let Err(e) = mesh.add_part("wall", None, &all, &[]) {
        panic!("{e}");
    }
    let rim: Vec<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[1] > 0.4)
        .map(|(v, _)| *v)
        .collect();
    let mut docs = Documents::new();
    docs.open("p", mesh).ok();
    (docs, rim)
}

fn snapshot(docs: &mut Documents) -> Mesh {
    let path = common::unique_temp_dir().join("p.json");
    let _ = go(
        docs,
        &format!(r#"{{"command":"save","path":"{}"}}"#, path.display()),
    );
    Mesh::load_text(&std::fs::read_to_string(&path).unwrap_or_default()).unwrap_or_default()
}

mod common;

fn select_rim(docs: &mut Documents, rim: &[u64]) {
    let list = rim.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    let _ = go(docs, r#"{"command":"select_mode","mode":"vertex"}"#);
    let _ = go(
        docs,
        &format!(r#"{{"command":"select","by":"ids","vertices":[{list}]}}"#),
    );
}

#[test]
fn a_grid_fill_given_a_part_puts_its_new_vertices_in_that_part() {
    let (mut docs, rim) = open_top();
    let _ = go(
        &mut docs,
        r#"{"command":"add_part","name":"cap","vertices":[]}"#,
    );
    select_rim(&mut docs, &rim);
    let before = snapshot(&mut docs);
    go(&mut docs, r#"{"command":"select_grid_fill","part":"cap"}"#)
        .unwrap_or_else(|e| panic!("{e}"));
    let after = snapshot(&mut docs);
    let new: BTreeSet<u64> = after
        .model
        .vertices
        .keys()
        .filter(|v| !before.model.vertices.contains_key(v))
        .copied()
        .collect();
    assert_eq!(new.len(), 9);
    let cap = &after.parts["cap"].vertices;
    assert!(new.is_subset(cap), "every new vertex joined the cap");
    assert!(
        rim.iter().all(|v| cap.contains(v)),
        "the rim the grid sits on joined it too"
    );
    assert!(
        new.is_disjoint(&after.parts["wall"].vertices),
        "the other part is left alone"
    );
}

#[test]
fn a_plain_fill_given_a_part_puts_its_rim_in_it_and_no_part_leaves_parts_alone() {
    let (mut docs, rim) = open_top();
    select_rim(&mut docs, &rim);
    let before = snapshot(&mut docs).parts;
    go(&mut docs, r#"{"command":"select_fill"}"#).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        snapshot(&mut docs).parts,
        before,
        "no part named, no part changed"
    );
    let (mut docs, rim) = open_top();
    let _ = go(
        &mut docs,
        r#"{"command":"add_part","name":"lid","vertices":[]}"#,
    );
    select_rim(&mut docs, &rim);
    go(&mut docs, r#"{"command":"select_fill","part":"lid"}"#).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(snapshot(&mut docs).parts["lid"].vertices.len(), rim.len());
}

#[test]
fn part_add_verts_counts_what_was_new_and_refuses_bad_input() {
    let (mut docs, rim) = open_top();
    let _ = go(
        &mut docs,
        r#"{"command":"add_part","name":"ring","vertices":[]}"#,
    );
    let list = |ids: &[u64]| ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    let first = go(
        &mut docs,
        &format!(
            r#"{{"command":"part_add_verts","name":"ring","vertices":[{}]}}"#,
            list(&rim[..4])
        ),
    );
    assert_eq!(
        first
            .ok()
            .and_then(|v| v.get("added").and_then(Value::as_f64)),
        Some(4.0)
    );
    select_rim(&mut docs, &rim);
    let rest = go(&mut docs, r#"{"command":"part_add_verts","name":"ring"}"#);
    assert_eq!(
        rest.ok()
            .and_then(|v| v.get("added").and_then(Value::as_f64)),
        Some(12.0),
        "the selection, minus what it held"
    );
    assert!(go(
        &mut docs,
        r#"{"command":"part_add_verts","name":"nope","vertices":[1]}"#
    )
    .is_err());
    assert!(go(
        &mut docs,
        r#"{"command":"part_add_verts","name":"ring","vertices":[999999]}"#
    )
    .is_err());
    let faces = snapshot(&mut docs).model.faces.len();
    assert!(go(&mut docs, r#"{"command":"select_grid_fill","part":"nope"}"#).is_err());
    assert_eq!(
        snapshot(&mut docs).model.faces.len(),
        faces,
        "a refused fill leaves nothing behind"
    );
    let parts: BTreeMap<String, usize> = snapshot(&mut docs)
        .parts
        .iter()
        .map(|(k, p)| (k.clone(), p.vertices.len()))
        .collect();
    assert_eq!(parts["ring"], 16);
}
