#![allow(
    clippy::panic,
    reason = "a fixture that cannot be built has nothing to assert"
)]
//! `loop_report` passes an even rim and fails a jagged one (a zigzag along
//! the loop) and a lumpy band (the ring beside the rim pushed in and out).

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

const R: f64 = 0.05;

/// A sphere (poles on y) with a round hole at its top cap, and the rim's ids in order of
/// angle round the hole, and the ring next to it.
fn holed() -> (Mesh, Vec<u64>, Vec<u64>) {
    let mut mesh = primitives::uv_sphere(R, 48, 24).unwrap_or_else(|e| panic!("{e}"));
    let cap: Vec<u64> = mesh
        .model
        .faces
        .iter()
        .filter(|(_, c)| {
            c.iter().map(|v| mesh.model.vertices[v][1]).sum::<f64>()
                / f64::from(u32::try_from(c.len()).unwrap_or(1))
                > R * 0.92
        })
        .map(|(f, _)| *f)
        .collect();
    mesh.delete_faces(&cap).unwrap_or_else(|e| panic!("{e}"));
    let zs: Vec<f64> = mesh.model.vertices.values().map(|p| p[1]).collect();
    let top = zs.iter().copied().fold(f64::MIN, f64::max);
    let by_angle = |z: f64| {
        let mut ids: Vec<u64> = mesh
            .model
            .vertices
            .iter()
            .filter(|(_, p)| (p[1] - z).abs() < 1e-9)
            .map(|(v, _)| *v)
            .collect();
        ids.sort_by(|a, b| {
            let (p, q) = (mesh.model.vertices[a], mesh.model.vertices[b]);
            p[2].atan2(p[0]).total_cmp(&q[2].atan2(q[0]))
        });
        ids
    };
    let rim = by_angle(top);
    let below = zs
        .iter()
        .copied()
        .filter(|z| *z < top - 1e-9)
        .fold(f64::MIN, f64::max);
    let ring = by_angle(below);
    (mesh, rim, ring)
}

fn report(mesh: Mesh) -> Value {
    let mut docs = Documents::new();
    docs.open("l", mesh).ok();
    let reply = docs
        .execute(
            "l",
            "agent",
            &parse(r#"[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"boundary"},{"command":"loop_report","rings":2}]"#).unwrap_or(Value::Null),
            None,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    reply
        .get("reply")
        .unwrap_or(&reply)
        .get("replies")
        .and_then(Value::as_array)
        .and_then(|r| r.last())
        .cloned()
        .unwrap_or(Value::Null)
}

fn num(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn ring_p95(v: &Value, i: usize) -> f64 {
    v.get("rings")
        .and_then(Value::as_array)
        .and_then(|r| r.get(i))
        .map_or(f64::NAN, |r| num(r, "p95_deg"))
}

#[test]
fn an_even_rim_passes() {
    let (mesh, rim, _) = holed();
    let r = report(mesh);
    assert_eq!(r.get("smooth"), Some(&Value::Bool(true)), "{r:?}");
    assert!((num(&r, "vertices") - f64::from(u32::try_from(rim.len()).unwrap_or(0))).abs() < 0.5);
    assert!(
        num(&r, "jag_p95_deg") < 1.0 && num(&r, "turn_mean_deg") > 5.0,
        "a tight, even curve: {r:?}"
    );
}

#[test]
fn a_zigzag_rim_fails_on_jag() {
    let (mut mesh, rim, _) = holed();
    for (k, v) in rim.iter().enumerate() {
        let p = mesh.model.vertices[v];
        let s = if k % 2 == 0 { 1.15 } else { 0.87 };
        mesh.model.vertices.insert(*v, [p[0] * s, p[1], p[2] * s]);
    }
    let r = report(mesh);
    assert_eq!(r.get("smooth"), Some(&Value::Bool(false)), "{r:?}");
    assert!(num(&r, "jag_p95_deg") > 20.0, "{r:?}");
    let worst = r
        .get("worst")
        .and_then(Value::as_array)
        .map_or(0, <[Value]>::len);
    assert!(worst > 0);
}

#[test]
fn a_lumpy_band_fails_on_its_ring() {
    let (mut mesh, _, ring) = holed();
    for (k, v) in ring.iter().enumerate() {
        let p = mesh.model.vertices[v];
        let s = if k % 2 == 0 { 1.08 } else { 0.94 };
        mesh.model
            .vertices
            .insert(*v, [p[0] * s, p[1] * s, p[2] * s]);
    }
    let r = report(mesh);
    assert_eq!(r.get("smooth"), Some(&Value::Bool(false)), "{r:?}");
    assert!(
        num(&r, "jag_p95_deg") < 1.0,
        "the rim itself is still even: {r:?}"
    );
    assert!(ring_p95(&r, 0) > 25.0, "{r:?}");
}

#[test]
fn a_selection_that_is_not_a_loop_is_refused() {
    let (mesh, _, _) = holed();
    let mut docs = Documents::new();
    docs.open("l", mesh).ok();
    let err = docs
        .execute("l", "agent", &parse(r#"[{"command":"select","by":"sphere","center":[0,-0.05,0],"radius":0.01},{"command":"loop_report"}]"#).unwrap_or(Value::Null), None)
        .err()
        .unwrap_or_default();
    assert!(err.contains("select one edge loop"), "{err}");
}
