//! Of an annulus's two outline loops, the one nearest the point is selected,
//! and a rim tool then shapes only that one.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn annulus() -> Documents {
    let mut docs = Documents::new();
    docs.open("g", primitives::grid(2.0, 2.0, 20, 20).unwrap_or_default())
        .ok();
    assert!(go(&mut docs, r#"{"command":"select_mode","mode":"face"}"#).is_ok());
    assert!(go(
        &mut docs,
        r#"{"command":"select","by":"sphere","center":[0,0,0],"radius":[0.6,1,0.6]}"#
    )
    .is_ok());
    assert!(go(&mut docs, r#"{"command":"select","by":"sphere","op":"subtract","center":[0,0,0],"radius":[0.3,1,0.3]}"#).is_ok());
    docs
}

fn edges(reply: &Value) -> u64 {
    reply.get("edges").and_then(Value::as_u64).unwrap_or(0)
}

#[test]
fn the_loop_nearest_the_point_is_selected() {
    let mut inner = annulus();
    let small = go(
        &mut inner,
        r#"{"command":"select_outline_loop","point":[0.05,0,0]}"#,
    )
    .unwrap_or(Value::Null);
    let mut outer = annulus();
    let large = go(
        &mut outer,
        r#"{"command":"select_outline_loop","point":[0.9,0,0]}"#,
    )
    .unwrap_or(Value::Null);
    assert!(edges(&small) >= 8, "inner {small:?}");
    assert!(
        edges(&large) > edges(&small),
        "outer {} vs inner {}",
        edges(&large),
        edges(&small)
    );
    assert!(go(
        &mut inner,
        r#"{"command":"select_loop_profile","height":[[0,0.1]]}"#
    )
    .is_ok());
}

#[test]
fn it_needs_selected_faces() {
    let mut docs = Documents::new();
    docs.open("g", primitives::grid(1.0, 1.0, 4, 4).unwrap_or_default())
        .ok();
    assert!(go(
        &mut docs,
        r#"{"command":"select_outline_loop","point":[0,0,0]}"#
    )
    .is_err());
}
