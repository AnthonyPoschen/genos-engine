//! A quality check scoped to a ball or the selection sees a local bump that
//! the whole-mesh check waters down.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn num(reply: &Value, key: &str) -> f64 {
    reply.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

#[test]
fn a_ball_scoped_check_measures_only_the_ball_and_sees_the_bump() {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 48, 32).unwrap_or_default())
        .ok();
    for c in [
        r#"{"command":"select","by":"sphere","mode":"vertex","center":[0,0,0.5],"radius":0.04}"#,
        r#"{"command":"select_move","delta":[0,0,0.02]}"#,
        r#"{"command":"select","by":"none"}"#,
    ] {
        assert!(go(&mut docs, c).is_ok(), "{c}");
    }
    let whole = go(&mut docs, r#"{"command":"surface_quality"}"#).unwrap_or(Value::Null);
    let local = go(
        &mut docs,
        r#"{"command":"surface_quality","ball":{"center":[0,0,0.5],"radius":0.15}}"#,
    )
    .unwrap_or(Value::Null);
    assert!(
        num(&local, "measured") < num(&whole, "measured") / 5.0,
        "{local:?}"
    );
    assert!(
        num(&local, "p95_degrees") > num(&whole, "p95_degrees") * 2.0,
        "the bump dominates the local check: {} vs {}",
        num(&local, "p95_degrees"),
        num(&whole, "p95_degrees")
    );
    assert!(go(
        &mut docs,
        r#"{"command":"select","by":"sphere","mode":"vertex","center":[0,0,0.5],"radius":0.15}"#
    )
    .is_ok());
    let picked = go(
        &mut docs,
        r#"{"command":"surface_quality","selection":true}"#,
    )
    .unwrap_or(Value::Null);
    assert_eq!(num(&picked, "measured"), num(&local, "measured"));
}
