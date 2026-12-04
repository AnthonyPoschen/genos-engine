//! A rim shaped by a profile that varies around it: the start of the rim
//! keeps still, the far side rises, width pushes outward, and the surface
//! inside the falloff follows.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn grid() -> Documents {
    let mut docs = Documents::new();
    docs.open("g", primitives::grid(2.0, 2.0, 20, 20).unwrap_or_default())
        .ok();
    docs
}

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

/// Vertex positions as (x, y, z).
fn points(docs: &mut Documents) -> Vec<[f64; 3]> {
    let read = go(docs, r#"{"command":"read"}"#).unwrap_or(Value::Null);
    let Some(Value::Object(pairs)) = read.get("vertices") else {
        return Vec::new();
    };
    pairs
        .iter()
        .filter_map(|(_, v)| {
            let p: Vec<f64> = v.as_array()?.iter().filter_map(Value::as_f64).collect();
            Some([p[0], p[1], p[2]])
        })
        .collect()
}

fn highest_near(points: &[[f64; 3]], x: f64, z: f64) -> f64 {
    points
        .iter()
        .filter(|p| (p[0] - x).hypot(p[2] - z) < 0.06)
        .map(|p| p[1])
        .fold(f64::MIN, f64::max)
}

fn pick_disk(docs: &mut Documents) {
    assert!(go(docs, r#"{"command":"select_mode","mode":"face"}"#).is_ok());
    assert!(go(
        docs,
        r#"{"command":"select","by":"sphere","center":[0,0,0],"radius":[0.5,1,0.5]}"#
    )
    .is_ok());
}

#[test]
fn height_varies_round_the_rim_from_start() {
    let mut docs = grid();
    pick_disk(&mut docs);
    let reply = go(
        &mut docs,
        r#"{"command":"select_loop_profile","start":[0.5,0,0],"height":[[0,0],[0.5,0.2]]}"#,
    );
    assert!(reply.is_ok(), "{reply:?}");
    let p = points(&mut docs);
    let at_start = highest_near(&p, 0.45, 0.0);
    let far = highest_near(&p, -0.45, 0.0);
    assert!(at_start.abs() < 0.02, "start rose {at_start}");
    assert!((far - 0.2).abs() < 0.03, "far side rose {far}");
}

#[test]
fn falloff_carries_the_surface_and_width_pushes_out() {
    let mut docs = grid();
    pick_disk(&mut docs);
    let before = points(&mut docs);
    let reach = |p: &[[f64; 3]]| p.iter().filter(|q| q[1].abs() < 1e-9).count();
    assert!(go(
        &mut docs,
        r#"{"command":"select_loop_profile","height":[[0,0.1]],"falloff":0.3}"#
    )
    .is_ok());
    let after = points(&mut docs);
    let inside = highest_near(&after, 0.3, 0.0);
    assert!(
        inside > 0.0 && inside < 0.1,
        "inside the rim follows partly: {inside}"
    );
    assert!(reach(&after) < reach(&before));
    let mut wide = grid();
    pick_disk(&mut wide);
    assert!(go(
        &mut wide,
        r#"{"command":"select_loop_profile","width":[[0,0.1]]}"#
    )
    .is_ok());
    let out = points(&mut wide)
        .iter()
        .map(|q| q[0].hypot(q[2]))
        .filter(|r| *r < 0.75)
        .fold(0.0, f64::max);
    assert!(out > 0.55, "the rim moved outward: {out}");
}

#[test]
fn a_profile_needs_keys_and_a_rim() {
    let mut docs = grid();
    assert!(go(
        &mut docs,
        r#"{"command":"select_loop_profile","height":[[0,0.1]]}"#
    )
    .is_err());
    pick_disk(&mut docs);
    assert!(go(&mut docs, r#"{"command":"select_loop_profile"}"#).is_err());
    assert!(go(
        &mut docs,
        r#"{"command":"select_loop_profile","height":[[2,0.1]]}"#
    )
    .is_err());
}

#[test]
fn toward_sets_which_way_round_t_runs() {
    let rise_at = |toward: &str| {
        let mut docs = grid();
        pick_disk(&mut docs);
        let cmd = format!(
            r#"{{"command":"select_loop_profile","start":[0.5,0,0],"toward":{toward},"height":[[0,0],[0.25,0.2],[0.5,0]]}}"#
        );
        assert!(go(&mut docs, &cmd).is_ok());
        let p = points(&mut docs);
        (highest_near(&p, 0.0, 0.45), highest_near(&p, 0.0, -0.45))
    };
    let (plus, minus) = rise_at("[0,0,0.5]");
    assert!(plus > 0.15 && minus < 0.05, "toward +z: {plus} {minus}");
    let (plus, minus) = rise_at("[0,0,-0.5]");
    assert!(minus > 0.15 && plus < 0.05, "toward -z: {plus} {minus}");
}

#[test]
fn of_two_loops_the_one_nearest_start_is_shaped() {
    let mut docs = grid();
    assert!(go(&mut docs, r#"{"command":"select_mode","mode":"face"}"#).is_ok());
    assert!(go(
        &mut docs,
        r#"{"command":"select","by":"sphere","center":[0,0,0],"radius":[0.6,1,0.6]}"#
    )
    .is_ok());
    assert!(go(&mut docs, r#"{"command":"select","by":"sphere","op":"subtract","center":[0,0,0],"radius":[0.3,1,0.3]}"#).is_ok());
    assert!(go(
        &mut docs,
        r#"{"command":"select_loop_profile","start":[0.25,0,0],"height":[[0,0.1]]}"#
    )
    .is_ok());
    let p = points(&mut docs);
    assert!(highest_near(&p, 0.25, 0.0) > 0.09);
    assert!(highest_near(&p, 0.6, 0.0) < 0.01);
}

#[test]
fn relative_values_are_fractions_of_the_rim_span() {
    let mut docs = grid();
    pick_disk(&mut docs);
    let reply = go(
        &mut docs,
        r#"{"command":"select_loop_profile","height":[[0,0.1]],"relative":true}"#,
    )
    .unwrap_or(Value::Null);
    let span = reply.get("span").and_then(Value::as_f64).unwrap_or(0.0);
    assert!(span > 0.8 && span < 1.1, "span {span}");
    let p = points(&mut docs);
    let rise = highest_near(&p, 0.45, 0.0);
    assert!(
        (rise - 0.1 * span).abs() < 0.02,
        "rise {rise} for span {span}"
    );
}
