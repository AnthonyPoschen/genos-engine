//! `pole_report` finds poles near a feature's border and says whether the
//! rings round it keep its shape. Fault cases: a pole on the border (half a
//! sphere's pole fan selected), a pole inside the feature (the whole cap),
//! a pinched border (two squares meeting at a corner), and a clean grid
//! patch that must come back clean.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn report(mesh: genos_meshkernel::Mesh, select: &str, extra: &str) -> Value {
    let mut docs = Documents::new();
    docs.open("g", mesh).ok();
    let setup = format!(r#"[{{"command":"select_mode","mode":"face"}},{select}]"#);
    let go = |docs: &mut Documents, text: &str| docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None);
    assert!(go(&mut docs, &setup).is_ok(), "{select}");
    go(&mut docs, &format!(r#"{{"command":"pole_report"{extra}}}"#)).unwrap_or(Value::Null)
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(-1.0)
}

fn flag(v: &Value, key: &str) -> Option<bool> {
    v.get(key).and_then(Value::as_bool)
}

const PATCH: &str = r#"{"command":"select","by":"box","min":[-0.21,-1,-0.21],"max":[0.21,1,0.21]}"#;

#[test]
fn a_clean_grid_patch_has_no_poles_and_circling_rings() {
    let r = report(primitives::grid(1.0, 1.0, 10, 10).unwrap_or_default(), PATCH, "");
    assert_eq!(num(&r, "border_loops"), 1.0, "{r:?}");
    assert_eq!(num(&r, "border_edges"), 16.0);
    assert_eq!(flag(&r, "circles"), Some(true), "{r:?}");
    assert_eq!(r.get("poles").and_then(Value::as_array).map(<[Value]>::len), Some(0));
    let rings = r.get("rings").and_then(Value::as_array).map_or(0, <[Value]>::len);
    assert!(rings >= 4, "three steps out and one in at least: {rings}");
}

#[test]
fn two_squares_meeting_at_a_corner_pinch_the_border() {
    let two = r#"{"command":"select","by":"box","min":[-0.21,-1,-0.21],"max":[-0.09,1,-0.09]},
        {"command":"select","by":"box","min":[-0.01,-1,-0.01],"max":[0.11,1,0.11],"op":"add"}"#;
    let r = report(primitives::grid(1.0, 1.0, 10, 10).unwrap_or_default(), two, "");
    assert_eq!(flag(&r, "circles"), Some(false), "{r:?}");
}

#[test]
fn a_pole_on_the_border_is_reported_with_its_valence() {
    let half = r#"{"command":"select","by":"box","min":[0,0.3,-1],"max":[1,1,1]}"#;
    let r = report(primitives::uv_sphere(0.5, 24, 12).unwrap_or_default(), half, "");
    assert!(num(&r, "poles_on_border") >= 1.0, "{r:?}");
    let first = r.get("poles").and_then(Value::as_array).and_then(|a| a.first()).cloned().unwrap_or(Value::Null);
    assert_eq!(num(&first, "valence"), 24.0, "{first:?}");
    assert_eq!(flag(&first, "on_border"), Some(true));
}

#[test]
fn a_pole_inside_the_feature_is_away_from_the_border() {
    let cap = r#"{"command":"select","by":"box","min":[-1,0.3,-1],"max":[1,1,1]}"#;
    let r = report(primitives::uv_sphere(0.5, 24, 12).unwrap_or_default(), cap, "");
    assert_eq!(num(&r, "poles_on_border"), 0.0, "{r:?}");
    let first = r.get("poles").and_then(Value::as_array).and_then(|a| a.first()).cloned().unwrap_or(Value::Null);
    assert_eq!(flag(&first, "inside"), Some(true), "{r:?}");
    assert!(num(&first, "border_distance") > 0.05);
}

#[test]
fn no_border_or_no_faces_is_refused() {
    let all = r#"{"command":"select","by":"box","min":[-9,-9,-9],"max":[9,9,9]}"#;
    let r = report(primitives::uv_sphere(0.5, 12, 6).unwrap_or_default(), all, "");
    assert_eq!(r, Value::Null, "a closed mesh has no border");
}

fn pole_distance(extra: &str) -> (f64, Option<bool>) {
    let cap = r#"{"command":"select","by":"box","min":[-1,0.3,-1],"max":[1,1,1]}"#;
    let r = report(primitives::uv_sphere(0.5, 24, 12).unwrap_or_default(), cap, &format!(r#","reach":1000,"limit":500{extra}"#));
    let top = r.get("poles").and_then(Value::as_array).and_then(|a| a.iter().find(|p| (num(p, "valence") - 24.0).abs() < 0.5)).cloned().unwrap_or(Value::Null);
    assert!(top != Value::Null, "{extra}: {r:?}");
    (num(&top, "border_distance"), flag(&top, "on_border"))
}

#[test]
fn distance_can_be_measured_from_a_drawn_border_instead_of_the_selection_edge() {
    let (own, _) = pole_distance("");
    assert!(own > 0.4, "to the cap edge, well beyond the drawn ring: {own}");
    // viewed from above, a circle of radius 0.3 round the pole
    let ring = "[[0.3,0],[0.212,0.212],[0,0.3],[-0.212,0.212],[-0.3,0],[-0.212,-0.212],[0,-0.3],[0.212,-0.212],[0.3,0]]";
    let (drawn, on) = pole_distance(&format!(r#","outline":{ring},"yaw":0,"pitch":90,"center":[0,0,0],"border":"outline""#));
    assert!((drawn - 0.3).abs() < 0.03, "to the drawn ring: {drawn}");
    assert_eq!(on, Some(false));
    let through = r#","outline":[[-0.1,0],[0.1,0]],"yaw":0,"pitch":90,"center":[0,0,0],"border":"outline""#;
    let (zero, on) = pole_distance(through);
    assert!(zero < 0.01, "{zero}");
    assert_eq!(on, Some(true), "a line through the pole puts it on the border");
}

#[test]
fn a_capped_pole_list_says_it_is_capped_and_the_total() {
    let half = r#"{"command":"select","by":"box","min":[0,0.3,-1],"max":[1,1,1]}"#;
    let capped = report(primitives::uv_sphere(0.5, 24, 12).unwrap_or_default(), half, r#","limit":1,"reach":50"#);
    let listed = capped.get("poles").and_then(Value::as_array).map_or(0, <[Value]>::len);
    let total = num(&capped, "poles_in_reach");
    assert!(total >= 2.0, "the sphere has two poles in reach: {capped:?}");
    assert_eq!(listed, 1);
    assert_eq!(flag(&capped, "truncated"), Some(true), "{capped:?}");
    assert_eq!(num(&capped, "poles_listed"), 1.0);
    let all = report(primitives::uv_sphere(0.5, 24, 12).unwrap_or_default(), half, r#","reach":50"#);
    assert_eq!(flag(&all, "truncated"), Some(false));
}
