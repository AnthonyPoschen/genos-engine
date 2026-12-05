//! A layer along a path is flat-topped with a soft shoulder and leaves inner
//! layers alone; slide moves vertices along their edges only.

mod common;

use genos_meshkernel::{primitives, Layer};

fn y_at(mesh: &genos_meshkernel::Mesh, x: f64, z: f64) -> f64 {
    mesh.model
        .vertices
        .values()
        .filter(|p| (p[0] - x).abs() < 1e-9 && (p[2] - z).abs() < 1e-9 && p[1] > -0.005)
        .map(|p| p[1])
        .fold(f64::NAN, f64::max)
}

#[test]
fn a_layer_is_flat_topped_and_soft_edged() {
    let mut mesh = primitives::grid(2.0, 2.0, 20, 20).unwrap_or_default();
    let line = [[-0.6, 0.0, 0.0], [0.6, 0.0, 0.0]];
    let layer = Layer {
        height: 0.02,
        width: 0.1,
        soft: 2.0,
    };
    assert!(mesh.layer_along(&line, layer).is_ok());
    assert!(
        (y_at(&mesh, 0.0, 0.0) - 0.02).abs() < 1e-9,
        "full height on the path"
    );
    assert!(
        (y_at(&mesh, 0.0, 0.1) - 0.02).abs() < 1e-9,
        "flat top across the width"
    );
    let shoulder = y_at(&mesh, 0.0, 0.3);
    assert!(
        shoulder.abs() < 1e-9,
        "eased to nothing at width x (1 + soft): {shoulder}"
    );
    let mid = y_at(&mesh, 0.0, 0.2);
    assert!(mid > 0.0 && mid < 0.02, "soft shoulder in between: {mid}");
}

#[test]
fn a_layer_leaves_a_layer_behind_alone() {
    let mut mesh = primitives::grid(2.0, 2.0, 10, 10).unwrap_or_default();
    let mut behind = primitives::grid(2.0, 2.0, 10, 10).unwrap_or_default();
    for p in behind.model.vertices.values_mut() {
        p[1] -= 0.01;
    }
    // Flip the inner layer to face away, as a mouth's inner wall faces in.
    for c in behind.model.faces.values_mut() {
        c.reverse();
    }
    mesh.append(&behind);
    let layer = Layer {
        height: 0.02,
        width: 0.2,
        soft: 0.5,
    };
    assert!(mesh
        .layer_along(&[[-0.6, 0.0, 0.0], [0.6, 0.0, 0.0]], layer)
        .is_ok());
    let low = mesh
        .model
        .vertices
        .values()
        .filter(|p| p[1] < -0.005)
        .count();
    assert_eq!(low, 121, "every inner vertex stayed below");
    assert!(mesh
        .model
        .vertices
        .values()
        .all(|p| p[1] < -0.0099 || p[1] > -0.005));
}

#[test]
fn slide_moves_a_row_along_its_edges_without_leaving_the_surface() {
    let mut mesh = primitives::grid(2.0, 2.0, 10, 10).unwrap_or_default();
    let row: Vec<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[2].abs() < 1e-9)
        .map(|(v, _)| *v)
        .collect();
    mesh.selection.vertices.extend(row.iter().copied());
    let moved = mesh.slide_selection([0.0, 0.0, 1.0], 0.5);
    assert_eq!(moved, Ok(11));
    assert!(row.iter().all(|v| mesh
        .model
        .vertices
        .get(v)
        .is_some_and(|p| (p[2] - 0.1).abs() < 1e-9 && p[1].abs() < 1e-12)));
}

/// In millimetres the names mean what they say on a metre-scale mesh: a
/// strip `width_mm` wide overall (half each side of the path), raised
/// `height_mm`, easing to nothing over `shoulder_mm`; the reply's
/// `peak_mm` is the largest move.
#[test]
fn layer_in_millimetres_is_that_wide_and_that_high() {
    let mesh = primitives::grid(0.1, 0.1, 100, 100).unwrap_or_default();
    let mut docs = genos_meshkernel::document::Documents::new();
    docs.open("l", mesh).ok();
    let run = |docs: &mut genos_meshkernel::document::Documents, text: &str| {
        docs.execute(
            "l",
            "agent",
            &genos_json::parse(text).unwrap_or(genos_json::Value::Null),
            None,
        )
    };
    let reply = run(
        &mut docs,
        r#"{"command":"layer_along","points":[[-0.03,0,0],[0.03,0,0]],"height_mm":2,"width_mm":4,"shoulder_mm":3}"#,
    );
    let Ok(reply) = reply else {
        return assert!(reply.is_ok(), "{reply:?}");
    };
    let reply = reply.get("reply").cloned().unwrap_or(reply);
    let peak = reply
        .get("peak_mm")
        .and_then(genos_json::Value::as_f64)
        .unwrap_or(0.0);
    assert!((peak - 2.0).abs() < 1e-6, "peak {peak} mm");
    let reach = reply
        .get("reach_mm")
        .and_then(genos_json::Value::as_f64)
        .unwrap_or(0.0);
    assert!(
        (reach - 5.0).abs() < 1e-6,
        "flat 2 mm each side plus a 3 mm shoulder: {reach}"
    );
    let saved =
        common::unique_temp_dir().join(format!("genos-layer-mm-{}.json", std::process::id()));
    assert!(run(
        &mut docs,
        &format!(r#"{{"command":"save","path":"{}"}}"#, saved.display())
    )
    .is_ok());
    let mesh =
        genos_meshkernel::Mesh::load_text(&std::fs::read_to_string(&saved).unwrap_or_default())
            .unwrap_or_default();
    assert!(
        (y_at(&mesh, 0.0, 0.002) - 0.002).abs() < 1e-9,
        "full height 2 mm off the path"
    );
    assert!(y_at(&mesh, 0.0, 0.005).abs() < 1e-9, "nothing past 5 mm");
    assert!(y_at(&mesh, 0.0, 0.004) > 0.0, "the shoulder");
    assert!(
        run(
            &mut docs,
            r#"{"command":"layer_along","points":[[0,0,0],[0.01,0,0]],"height_mm":1,"width":0.004}"#
        )
        .is_err(),
        "mixing millimetres and the old keys is refused"
    );
}
