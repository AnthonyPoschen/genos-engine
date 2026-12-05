//! Smoothing finer than the mesh can hold is clamped to two edges and says
//! so, instead of refusing.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

#[test]
fn a_scale_under_two_edges_is_clamped_and_reported() {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 24, 16).unwrap_or_default())
        .ok();
    assert!(go(&mut docs, r#"{"command":"select","by":"all"}"#).is_ok());
    let reply = go(
        &mut docs,
        r#"{"command":"select_smooth","mode":"taubin","scale":0.0001}"#,
    );
    let Ok(reply) = reply else {
        return assert!(reply.is_ok(), "{reply:?}");
    };
    let used = reply
        .get("scale_used")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    assert!(used > 0.05, "clamped to two edges of a 0.5 sphere: {used}");
    let note = reply.get("note").and_then(Value::as_str).unwrap_or("");
    assert!(note.contains("clamped"), "{note}");
}

#[test]
fn a_scale_above_two_edges_is_used_as_given() {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 24, 16).unwrap_or_default())
        .ok();
    assert!(go(&mut docs, r#"{"command":"select","by":"all"}"#).is_ok());
    let reply = go(
        &mut docs,
        r#"{"command":"select_smooth","mode":"taubin","scale":0.5}"#,
    );
    assert!(
        reply.as_ref().is_ok_and(|r| r.get("scale_used").is_none()),
        "{reply:?}"
    );
}

#[test]
fn the_clamp_is_loud_and_strict_refuses() {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 24, 16).unwrap_or_default())
        .ok();
    assert!(go(&mut docs, r#"{"command":"select","by":"all"}"#).is_ok());
    let reply = go(
        &mut docs,
        r#"{"command":"select_smooth","mode":"taubin","scale":0.0001}"#,
    )
    .unwrap_or(Value::Null);
    assert_eq!(
        reply.get("clamped").and_then(Value::as_bool),
        Some(true),
        "{reply:?}"
    );
    assert!(reply
        .get("warning")
        .and_then(Value::as_str)
        .is_some_and(|w| w.starts_with("CLAMPED")));
    assert_eq!(
        reply.get("scale_asked").and_then(Value::as_f64),
        Some(0.0001)
    );
    let strict = go(
        &mut docs,
        r#"{"command":"select_smooth","mode":"taubin","scale":0.0001,"strict":true}"#,
    );
    assert!(strict.is_err_and(|e| e.contains("strict")));
}
