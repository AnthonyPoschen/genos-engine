//! Subdividing a selected region, and brushes that leave locked parts
//! alone.

use std::collections::BTreeMap;

use genos_json::{parse, Value};
use genos_meshkernel::document::{starting_mesh, Documents};
use genos_meshkernel::primitives;

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn run(docs: &mut Documents, name: &str, command: &str) -> Result<Value, String> {
    docs.execute(name, "agent", &json(command), None)
}

fn positions(docs: &mut Documents, name: &str) -> BTreeMap<String, Vec<f64>> {
    let read = run(docs, name, r#"{"command":"read"}"#).unwrap_or(Value::Null);
    let reply = read.get("reply").unwrap_or(&read);
    match reply.get("vertices") {
        Some(Value::Object(pairs)) => pairs
            .iter()
            .map(|(k, v)| {
                let p = v
                    .as_array()
                    .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect());
                (k.clone(), p)
            })
            .collect(),
        _ => BTreeMap::new(),
    }
}

/// Every undirected edge and how many faces use it.
fn edge_uses(mesh: &genos_meshkernel::Mesh) -> BTreeMap<[u64; 2], usize> {
    let mut uses = BTreeMap::new();
    for corners in mesh.model.faces.values() {
        for (i, &a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            *uses.entry(if a < b { [a, b] } else { [b, a] }).or_insert(0) += 1;
        }
    }
    uses
}

#[test]
fn one_face_of_a_cube_splits_into_four_and_the_cube_stays_closed() {
    let mut mesh = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    let first = mesh.model.faces.keys().next().copied().unwrap_or(0);
    mesh.selection.faces.insert(first);
    let change = mesh.subdivide_selection();
    assert!(change.is_ok(), "{change:?}");
    assert_eq!(mesh.model.faces.len(), 9);
    assert_eq!(mesh.selection.faces.len(), 4);
    assert!(edge_uses(&mesh).values().all(|n| *n == 2), "no cracks");
    let five = mesh.model.faces.values().filter(|c| c.len() == 5).count();
    assert_eq!(five, 4, "each neighbour takes the midpoint");
    // A second split inside the first stays closed too.
    let again = mesh.selection.faces.iter().next().copied().unwrap_or(0);
    mesh.selection.faces.clear();
    mesh.selection.faces.insert(again);
    assert!(mesh.subdivide_selection().is_ok());
    assert!(edge_uses(&mesh).values().all(|n| *n == 2));
    mesh.selection.faces.clear();
    assert!(mesh.subdivide_selection().is_err());
}

#[test]
fn a_sculpt_level_refuses_a_local_split() {
    let mut mesh = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    let _ = mesh.multires_add(1);
    let first = mesh.model.faces.keys().next().copied().unwrap_or(0);
    mesh.selection.faces.insert(first);
    assert!(mesh.subdivide_selection().is_err());
}

/// An eyeball and a lid shell over it, as separate parts: a brush with the
/// eyeball locked (or with only the lid) moves the lid and not the eye.
#[test]
fn a_locked_part_is_left_alone_by_brushes() {
    let mut docs = Documents::new();
    let eye = starting_mesh(&json(
        r#"{"primitive":{"kind":"uv_sphere","radius":0.5,"segments":24,"rings":16}}"#,
    ))
    .unwrap_or_default();
    docs.open("e", eye).ok();
    let eye_ids: Vec<String> = positions(&mut docs, "e").keys().cloned().collect();
    assert!(run(
        &mut docs,
        "e",
        r#"{"command":"add_primitive","primitive":{"kind":"uv_sphere","radius":0.55,"segments":24,"rings":16}}"#
    )
    .is_ok());
    let before = positions(&mut docs, "e");
    let lid_ids: Vec<&String> = before.keys().filter(|k| !eye_ids.contains(k)).collect();
    let list = |ids: &[String]| ids.join(",");
    let lid_list: Vec<String> = lid_ids.iter().map(|s| (*s).clone()).collect();
    assert!(run(
        &mut docs,
        "e",
        &format!(
            r#"{{"command":"add_part","name":"eyeball","vertices":[{}]}}"#,
            list(&eye_ids)
        )
    )
    .is_ok());
    assert!(run(
        &mut docs,
        "e",
        &format!(
            r#"{{"command":"add_part","name":"lid","vertices":[{}]}}"#,
            list(&lid_list)
        )
    )
    .is_ok());
    let moved = |docs: &mut Documents, ids: &[String], before: &BTreeMap<String, Vec<f64>>| {
        let now = positions(docs, "e");
        ids.iter()
            .map(|k| {
                now[k]
                    .iter()
                    .zip(&before[k])
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f64::max)
            })
            .fold(0.0, f64::max)
    };
    for scope in [r#""lock":["eyeball"]"#, r#""only":"lid""#] {
        let start = positions(&mut docs, "e");
        let reply = run(
            &mut docs,
            "e",
            &format!(
                r#"{{"command":"brush","kind":"grab","center":[0,0,0.55],"radius":0.3,"delta":[0,0,0.05],{scope}}}"#
            ),
        );
        assert!(reply.is_ok(), "{reply:?}");
        assert!(
            moved(&mut docs, &eye_ids, &start) < 1e-12,
            "{scope}: the eye moved"
        );
        assert!(
            moved(&mut docs, &lid_list, &start) > 0.01,
            "{scope}: the lid held"
        );
        let mask = run(&mut docs, "e", r#"{"command":"mask_info"}"#).unwrap_or(Value::Null);
        let reply = mask.get("reply").unwrap_or(&mask);
        assert_eq!(
            reply.get("masked").and_then(Value::as_u64),
            Some(0),
            "the lock leaves no mask"
        );
    }
    // Without a lock, the same grab reaches both.
    let start = positions(&mut docs, "e");
    assert!(run(
        &mut docs,
        "e",
        r#"{"command":"brush","kind":"grab","center":[0,0,0.55],"radius":0.3,"delta":[0,0,0.05]}"#
    )
    .is_ok());
    assert!(moved(&mut docs, &eye_ids, &start) > 0.001);
    assert!(run(
        &mut docs,
        "e",
        r#"{"command":"brush","kind":"grab","center":[0,0,0.55],"radius":0.3,"lock":["nose"]}"#
    )
    .is_err());
}
