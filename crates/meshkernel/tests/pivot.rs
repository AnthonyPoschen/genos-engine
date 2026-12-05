//! `select_scale`, `select_rotate` pivots: `origin` is the world origin, and
//! a bad pivot says what it got and what is accepted.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn bounds_max_x(docs: &mut Documents) -> f64 {
    let reply = go(docs, r#"{"command":"selection_inspect"}"#).unwrap_or(Value::Null);
    reply
        .get("bounds")
        .and_then(|b| b.get("max"))
        .and_then(|m| m.as_array())
        .and_then(|a| a.first())
        .and_then(Value::as_f64)
        .unwrap_or(f64::NAN)
}

fn open() -> Documents {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 16, 8).unwrap_or_default()).ok();
    docs
}

#[test]
fn origin_pivot_scales_about_the_world_origin() {
    let mut docs = open();
    go(&mut docs, r#"{"command":"select_mode","mode":"vertex"}"#).ok();
    go(&mut docs, r#"{"command":"select","by":"all"}"#).ok();
    go(&mut docs, r#"{"command":"select_move","delta":[1,0,0]}"#).ok();
    go(&mut docs, r#"{"command":"select","by":"all"}"#).ok();
    go(&mut docs, r#"{"command":"select_scale","factor":2,"pivot":"world_origin"}"#).ok();
    go(&mut docs, r#"{"command":"select","by":"all"}"#).ok();
    let max_x = bounds_max_x(&mut docs);
    assert!((max_x - 3.0).abs() < 1e-6, "sphere at x 1 scaled 2x about the origin reaches 3, got {max_x}");
}

#[test]
fn a_bad_pivot_names_the_value_and_the_accepted_forms() {
    let mut docs = open();
    go(&mut docs, r#"{"command":"select","by":"all"}"#).ok();
    let error = go(&mut docs, r#"{"command":"select_scale","factor":2,"pivot":"corner"}"#).err().unwrap_or_default();
    assert!(error.contains("corner") && error.contains("origin") && error.contains("median"), "{error}");
}
