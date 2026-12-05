//! The knife cuts along a path of points on a flat panel and on a curved,
//! head-like patch, stays local, and presses a groove when asked.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn count(reply: &Value, key: &str) -> u64 {
    let at = reply.get("selection").unwrap_or(reply);
    at.get(key).and_then(Value::as_u64).unwrap_or(0)
}

fn centroid_y(reply: &Value) -> f64 {
    reply
        .get("selection")
        .unwrap_or(reply)
        .get("centroid")
        .and_then(Value::as_array)
        .and_then(|a| a.get(1))
        .and_then(Value::as_f64)
        .unwrap_or(f64::NAN)
}

#[test]
fn a_panel_seam_is_cut_between_grid_lines_and_grooved() {
    let mut docs = Documents::new();
    docs.open("g", primitives::grid(2.0, 2.0, 10, 10).unwrap_or_default())
        .ok();
    let reply = go(
        &mut docs,
        r#"{"command":"select_knife","points":[[-0.6,0,-0.05],[0.6,0,-0.05]],"depth":0.02,"width":0.05}"#,
    );
    let Ok(reply) = reply else {
        return assert!(reply.is_ok(), "{reply:?}");
    };
    assert!(
        count(&reply, "edges") >= 6,
        "a seam of cut edges: {reply:?}"
    );
    let added = reply
        .get("added_faces")
        .and_then(Value::as_array)
        .map_or(0, <[Value]>::len);
    assert!(added >= 6, "faces were split across the seam: {added}");
    let seam = centroid_y(&reply);
    let far = go(
        &mut docs,
        r#"{"command":"select","by":"box","mode":"vertex","min":[-1,-1,0.4],"max":[1,1,1]}"#,
    )
    .map_or(f64::NAN, |r| centroid_y(&r));
    assert!(seam < -0.015, "the seam is grooved: {seam}");
    assert!(far.abs() < 1e-9, "far from the seam nothing moved: {far}");
}

#[test]
fn a_lip_line_is_cut_on_a_curved_patch_without_reaching_the_back() {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 32, 24).unwrap_or_default())
        .ok();
    let reply = go(
        &mut docs,
        r#"{"command":"select_knife","points":[[-0.2,0.0,0.46],[0.0,0.03,0.5],[0.2,0.0,0.46]]}"#,
    );
    let Ok(reply) = reply else {
        return assert!(reply.is_ok(), "{reply:?}");
    };
    assert!(count(&reply, "edges") >= 4, "{reply:?}");
    let min_z = reply
        .get("selection")
        .and_then(|s| s.get("bounds"))
        .and_then(|b| b.get("min"))
        .and_then(Value::as_array)
        .and_then(|m| m.get(2))
        .and_then(Value::as_f64)
        .unwrap_or(-1.0);
    assert!(min_z > 0.3, "the cut stays on the front: {reply:?}");
}

#[test]
fn a_groove_leaves_a_separate_layer_behind_the_surface_alone() {
    let mut docs = Documents::new();
    let mut panel = primitives::grid(2.0, 2.0, 10, 10).unwrap_or_default();
    let mut behind = primitives::grid(2.0, 2.0, 10, 10).unwrap_or_default();
    for p in behind.model.vertices.values_mut() {
        p[1] -= 0.01;
    }
    panel.append(&behind);
    docs.open("g", panel).ok();
    let reply = go(
        &mut docs,
        r#"{"command":"select_knife","points":[[-0.6,0.001,-0.05],[0.6,0.001,-0.05]],"depth":0.004,"width":0.05}"#,
    );
    assert!(reply.is_ok(), "{reply:?}");
    let back = go(
        &mut docs,
        r#"{"command":"select","by":"box","mode":"vertex","min":[-1,-0.02,-1],"max":[1,-0.009,1]}"#,
    )
    .map_or(f64::NAN, |r| centroid_y(&r));
    assert!(
        (back + 0.01).abs() < 1e-9,
        "the layer behind did not move: {back}"
    );
}

#[test]
fn a_cut_close_to_existing_vertices_leaves_no_slivers() {
    let mut mesh = primitives::grid(2.0, 2.0, 10, 10).unwrap_or_default();
    let groove = genos_meshkernel::Groove {
        depth: 0.01,
        width: 0.1,
    };
    let cut = mesh.knife(&[[-0.7, 0.0, -0.19], [0.7, 0.0, -0.21]], Some(groove));
    assert!(cut.is_ok(), "{cut:?}");
    let shortest = mesh
        .model
        .faces
        .values()
        .flat_map(|c| (0..c.len()).map(move |i| (c[i], c[(i + 1) % c.len()])))
        .filter_map(|(a, b)| {
            let (p, q) = (mesh.model.vertices.get(&a)?, mesh.model.vertices.get(&b)?);
            Some(((p[0] - q[0]).powi(2) + (p[2] - q[2]).powi(2)).sqrt())
        })
        .fold(f64::MAX, f64::min);
    assert!(
        shortest > 0.03,
        "no needle edges along a cut that hugs a grid line: {shortest}"
    );
}

#[test]
fn faces_beside_a_cut_stay_quads_and_triangles() {
    let mut mesh = primitives::uv_sphere(0.5, 24, 16).unwrap_or_default();
    let cut = mesh.knife(
        &[[-0.2, 0.05, 0.46], [0.0, 0.07, 0.5], [0.2, 0.05, 0.46]],
        None,
    );
    assert!(cut.is_ok(), "{cut:?}");
    assert!(
        mesh.model.faces.values().all(|c| c.len() <= 4),
        "no n-gons left beside the cut"
    );
}
