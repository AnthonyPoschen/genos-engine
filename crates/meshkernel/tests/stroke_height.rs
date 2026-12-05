//! A stroke given a height raises its centre line by that much, whatever
//! the dab spacing; a plain strength builds up with the dab count.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn open() -> Documents {
    let mut docs = Documents::new();
    docs.open("s", primitives::uv_sphere(1.0, 128, 96).unwrap_or_default())
        .ok();
    docs
}

/// How far the stroke raised the surface near the middle of its path.
fn raise(command: &str) -> f64 {
    let mut docs = open();
    assert!(
        docs.execute("s", "agent", &json(command), None).is_ok(),
        "{command}"
    );
    let read = docs
        .execute("s", "agent", &json(r#"{"command":"read"}"#), None)
        .unwrap_or(Value::Null);
    let reply = read.get("reply").unwrap_or(&read);
    let Some(Value::Object(pairs)) = reply.get("vertices") else {
        return f64::NAN;
    };
    pairs
        .iter()
        .filter_map(|(_, v)| {
            let p: Vec<f64> = v.as_array()?.iter().filter_map(Value::as_f64).collect();
            (p[0].abs() < 0.02 && p[1].abs() < 0.02 && p[2] > 0.0)
                .then(|| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt() - 1.0)
        })
        .fold(f64::MIN, f64::max)
}

fn stroke(kind: &str, extra: &str) -> String {
    format!(
        r#"{{"command":"brush_stroke","kind":"{kind}","path":[[-0.3,0,0.954],[0.3,0,0.954]],"radius":0.1,{extra}}}"#
    )
}

#[test]
fn height_is_the_raise_at_any_spacing() {
    for spacing in [0.1, 0.25, 0.5] {
        let r = raise(&stroke(
            "inflate",
            &format!(r#""height":0.01,"spacing":{spacing}"#),
        ));
        assert!((r - 0.01).abs() < 0.0015, "spacing {spacing}: raised {r}");
    }
    let built = raise(&stroke("inflate", r#""strength":0.01"#));
    assert!(built > 0.025, "strength builds up over the dabs: {built}");
}

#[test]
fn height_is_only_for_draw_and_inflate_and_not_with_strength() {
    let mut docs = open();
    for bad in [
        stroke("draw", r#""height":0.01,"strength":0.01"#),
        stroke("smooth", r#""height":0.01"#),
    ] {
        assert!(
            docs.execute("s", "agent", &json(&bad), None).is_err(),
            "{bad}"
        );
    }
}
