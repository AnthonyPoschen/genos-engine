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
    // Each neighbour gains a midpoint and is rebuilt as two quads and a
    // triangle around its centre: 4 + 1 + 4 x 3.
    assert_eq!(mesh.model.faces.len(), 17);
    assert_eq!(mesh.selection.faces.len(), 4);
    assert!(edge_uses(&mesh).values().all(|n| *n == 2), "no cracks");
    assert!(
        mesh.model.faces.values().all(|c| c.len() <= 4),
        "no five-sided faces at the edge of the subdivided area"
    );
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

/// The edge of a partly subdivided patch stays quads and triangles, so its
/// shading has no fan-triangulated n-gons: smoothed, a partly subdivided
/// sphere's faces are as flat as a wholly subdivided one's.
#[test]
fn the_edge_of_a_subdivided_patch_has_no_ngons_and_stays_flat() {
    let mut mesh = primitives::uv_sphere(0.5, 24, 16).unwrap_or_default();
    let front: Vec<u64> = mesh
        .model
        .faces
        .iter()
        .filter(|(_, c)| c.iter().all(|v| mesh.model.vertices.get(v).is_some_and(|p| p[2] > 0.3)))
        .map(|(f, _)| *f)
        .collect();
    mesh.selection.faces.extend(front);
    assert!(mesh.subdivide_selection().is_ok());
    assert!(mesh.model.faces.values().all(|c| c.len() <= 4), "only quads and triangles");
    assert!(edge_uses(&mesh).values().all(|n| *n == 2), "no cracks");
    mesh.selection.vertices = mesh.model.vertices.keys().copied().collect();
    assert!(mesh.smooth_selection(0.5, 3).is_ok());
    let worst = max_warp(&mesh);
    let mut plain = primitives::uv_sphere(0.5, 24, 16).unwrap_or_default();
    plain.selection.faces = plain.model.faces.keys().copied().collect();
    assert!(plain.subdivide_selection().is_ok());
    plain.selection.vertices = plain.model.vertices.keys().copied().collect();
    assert!(plain.smooth_selection(0.5, 3).is_ok());
    let base = max_warp(&plain);
    assert!(worst <= base * 1.5 + 1e-3, "a partly subdivided sphere warps no worse than a wholly subdivided one: {worst} vs {base}");
}

/// The worst quad warp: the fourth corner's distance from the plane of the
/// first three, over the face's size.
fn max_warp(mesh: &genos_meshkernel::Mesh) -> f64 {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let warp = |corners: &Vec<u64>| -> f64 {
        let pts: Vec<[f64; 3]> =
            corners.iter().filter_map(|v| mesh.model.vertices.get(v).copied()).collect();
        if pts.len() < 4 {
            return 0.0;
        }
        let (side, diag) = (sub(pts[1], pts[0]), sub(pts[2], pts[0]));
        let normal = [
            side[1] * diag[2] - side[2] * diag[1],
            side[2] * diag[0] - side[0] * diag[2],
            side[0] * diag[1] - side[1] * diag[0],
        ];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let off = dot(sub(pts[3], pts[0]), normal).abs() / dot(normal, normal).sqrt().max(1e-12);
        off / dot(diag, diag).sqrt().max(1e-12)
    };
    mesh.model.faces.values().map(warp).fold(0.0, f64::max)
}

/// A face between two subdivided faces is split on two opposite edges. It
/// becomes two quads through both midpoints, not a fan of triangles around a
/// new centre (which shades as a star of spikes at the patch border).
#[test]
fn a_face_split_on_opposite_edges_becomes_two_quads_not_a_fan() {
    let mut mesh = primitives::grid(3.0, 1.0, 3, 1).unwrap_or_default();
    let mut faces: Vec<(u64, f64)> = mesh
        .model
        .faces
        .iter()
        .map(|(f, c)| (*f, c.iter().filter_map(|v| mesh.model.vertices.get(v)).map(|p| p[0]).sum::<f64>()))
        .collect();
    faces.sort_by(|a, b| a.1.total_cmp(&b.1));
    assert_eq!(faces.len(), 3, "a row of three quads");
    let vertices_before = mesh.model.vertices.len();
    mesh.selection.faces.insert(faces[0].0);
    mesh.selection.faces.insert(faces[2].0);
    assert!(mesh.subdivide_selection().is_ok());
    assert!(edge_uses(&mesh).values().all(|n| *n <= 2), "no cracks");
    assert!(mesh.model.faces.values().all(|c| c.len() == 4), "all quads: no fan triangles in the middle face");
    // Each selected quad adds 4 midpoints and a centre; the middle face
    // reuses two of those midpoints and gets no centre of its own.
    assert_eq!(mesh.model.vertices.len(), vertices_before + 2 * (4 + 1));
    assert_eq!(mesh.model.faces.len(), 4 + 4 + 2);
}
