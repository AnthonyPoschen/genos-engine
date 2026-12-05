//! `outline_fit` must not report a number that is true by construction: a
//! selection that is the lasso of the very outline being fitted is flagged
//! `circular` (and refused with `strict`), a part is fitted without the
//! warning, and `visible` limits a part to what the viewer sees first.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn run(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn sphere() -> Documents {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 40, 30).unwrap_or_default())
        .ok();
    docs
}

const OUTLINE: &str = "[[-0.15,-0.1],[0.15,-0.1],[0.15,0.1],[-0.15,0.1]]";

fn fit(extra: &str) -> String {
    format!(r#"{{"command":"outline_fit","outline":{OUTLINE},"radius":0.4{extra}}}"#)
}

#[test]
fn faces_lassoed_with_the_same_outline_are_flagged_circular() {
    let mut docs = sphere();
    let lasso = format!(
        r#"[{{"command":"select_mode","mode":"face"}},{{"command":"select","by":"outline","outline":{OUTLINE},"yaw":0,"pitch":0,"center":[0,0,0]}}]"#
    );
    assert!(run(&mut docs, &lasso).is_ok());
    let reply = run(&mut docs, &fit("")).unwrap_or(Value::Null);
    assert_eq!(
        reply.get("circular").and_then(Value::as_bool),
        Some(true),
        "{reply:?}"
    );
    assert!(reply
        .get("warning")
        .and_then(Value::as_str)
        .is_some_and(|w| w.starts_with("CIRCULAR")));
    let strict = run(&mut docs, &fit(r#","strict":true"#));
    assert!(strict.is_err_and(|e| e.contains("circular")));
}

#[test]
fn faces_picked_another_way_or_a_part_are_not_flagged() {
    let mut docs = sphere();
    let by_box = r#"[{"command":"select_mode","mode":"face"},{"command":"select","by":"box","min":[-0.3,-0.3,0.2],"max":[0.3,0.3,1]}]"#;
    assert!(run(&mut docs, by_box).is_ok());
    let reply = run(&mut docs, &fit("")).unwrap_or(Value::Null);
    assert_eq!(
        reply.get("circular").and_then(Value::as_bool),
        Some(false),
        "{reply:?}"
    );
    assert!(reply.get("warning").is_some_and(|w| *w == Value::Null));
    assert!(run(&mut docs, r#"{"command":"select_separate","name":"patch"}"#).is_ok());
    let part = run(&mut docs, &fit(r#","part":"patch""#)).unwrap_or(Value::Null);
    assert_eq!(
        part.get("circular").and_then(Value::as_bool),
        Some(false),
        "{part:?}"
    );
}

#[test]
fn visible_keeps_only_what_the_viewer_sees_first() {
    let mut docs = sphere();
    let all = r#"[{"command":"select_mode","mode":"face"},{"command":"select","by":"box","min":[-1,-1,-1],"max":[1,1,1]},{"command":"select_separate","name":"ball"}]"#;
    assert!(run(&mut docs, all).is_ok());
    let outline = "[[-0.6,-0.6],[0.6,-0.6],[0.6,0.6],[-0.6,0.6]]";
    let count = |docs: &mut Documents, extra: &str| {
        let text = format!(
            r#"{{"command":"outline_fit","outline":{outline},"radius":0.7,"part":"ball"{extra}}}"#
        );
        run(docs, &text)
            .ok()
            .and_then(|r| r.get("faces").and_then(Value::as_u64))
            .unwrap_or(0)
    };
    let every = count(&mut docs, "");
    let seen = count(&mut docs, r#","visible":true"#);
    assert!(
        seen > 0 && seen * 10 < every * 6,
        "front half only: {seen} of {every}"
    );
}
