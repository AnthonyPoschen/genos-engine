//! A loop picked by a point near it, with no vertex ids, and `focus`
//! reporting the edge length a region can hold detail at.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn grid() -> Documents {
    let mut docs = Documents::new();
    docs.open("g", primitives::grid(2.0, 2.0, 20, 20).unwrap_or_default())
        .ok();
    docs
}

#[test]
fn a_loop_is_selected_from_the_edge_nearest_a_point() {
    let mut docs = grid();
    assert!(go(&mut docs, r#"{"command":"select_mode","mode":"edge"}"#).is_ok());
    let reply = go(
        &mut docs,
        r#"{"command":"select","by":"loop","center":[0.05,0,0.0]}"#,
    );
    let edges = reply
        .as_ref()
        .ok()
        .and_then(|r| r.get("edges"))
        .and_then(Value::as_u64);
    assert_eq!(edges, Some(20), "the whole row across the grid: {reply:?}");
}

#[test]
fn focus_reports_the_region_edge_length() {
    let mut docs = grid();
    let set = r#"{"command":"region_set","name":"middle","center":[0,0,0],"radius":0.35,"details":["seam"]}"#;
    assert!(go(&mut docs, set).is_ok());
    let out = common::unique_temp_dir().join(format!("genos-loop-near-{}.png", std::process::id()));
    let focus = format!(
        r#"{{"command":"focus","region":"middle","size":32,"png":"{}"}}"#,
        out.display()
    );
    let reply = go(&mut docs, &focus).unwrap_or(Value::Null);
    let mean = reply
        .get("mean_edge")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    assert!((mean - 0.1).abs() < 1e-6, "grid cells are 0.1 wide: {mean}");
    assert!(reply.get("vertices").and_then(Value::as_u64).unwrap_or(0) > 20);
}
