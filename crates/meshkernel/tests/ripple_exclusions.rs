//! Ripple with intended form left out: an opening's rim and a marked parting
//! crease are not scored, so the face can be gated again after the eyes and
//! mouth are cut, while a real dent away from them still shows.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn go(docs: &mut Documents, text: &str) -> Value {
    let reply = docs
        .execute("r", "agent", &parse(text).unwrap_or(Value::Null), None)
        .unwrap_or(Value::Null);
    reply.get("reply").cloned().unwrap_or(reply)
}

/// (p95, max) at the 40 mm scale over the front of the sphere.
fn front_ripple(docs: &mut Documents, extra: &str) -> (f64, f64) {
    let r = go(
        docs,
        &format!(
            r#"[{{"command":"select_mode","mode":"vertex"}},{{"command":"select","by":"box","min":[-0.4,-0.4,0.2],"max":[0.4,0.4,0.6]}},{{"command":"ripple_report","scales":[0.02,0.04]{extra}}}]"#
        ),
    );
    let last = r
        .get("replies")
        .and_then(Value::as_array)
        .and_then(|a| a.last().cloned())
        .unwrap_or(Value::Null);
    let scale = last
        .get("scales")
        .and_then(Value::as_array)
        .and_then(|a| a.get(1).cloned())
        .unwrap_or(Value::Null);
    let num = |k: &str| scale.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
    (num("p95_deg"), num("max_deg"))
}

#[test]
fn openings_and_partings_are_left_out_and_a_dent_still_shows() {
    let mut docs = Documents::new();
    docs.open("r", primitives::uv_sphere(0.5, 64, 48).unwrap_or_default())
        .ok();
    let (_, clean_max) = front_ripple(&mut docs, "");
    // An eye opening and a mouth parting on the front.
    go(
        &mut docs,
        r#"{"command":"outline_patch","center":[0,0,0],"yaw":0,"outline":[[-0.2,0.12],[-0.14,0.16],[-0.08,0.12],[-0.14,0.09]],"open":0.4,"rings":3}"#,
    );
    go(
        &mut docs,
        r#"{"command":"outline_patch","center":[0,0,0],"yaw":0,
      "outline":[[0.16,-0.15],[0.1,-0.1],[0,-0.09],[-0.1,-0.1],[-0.16,-0.15],[-0.1,-0.2],[0,-0.21],[0.1,-0.2]],
      "parting":[[0.15,-0.15],[0,-0.15],[-0.15,-0.15]],"parting_depth":0.01,"rings":3}"#,
    );
    let (_, raw_max) = front_ripple(&mut docs, "");
    let masks = r#","exclude_openings":true,"exclude_intended":true"#;
    let (_, kept_max) = front_ripple(&mut docs, masks);
    assert!(
        raw_max > clean_max + 10.0,
        "the cut features read as ripple unmasked: {raw_max} vs clean {clean_max}"
    );
    assert!(
        kept_max < raw_max * 0.6,
        "masked, the rims and the parting no longer dominate: {kept_max} vs {raw_max}"
    );
    // A dent away from the features is still caught with the masks on.
    go(
        &mut docs,
        r#"[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[0.12,0.08,0.3],"max":[0.2,0.16,0.6]},{"command":"select_move","delta":[0,0,-0.03]}]"#,
    );
    let (_, dented_max) = front_ripple(&mut docs, masks);
    assert!(
        dented_max > kept_max + 5.0,
        "a real dent shows through the masks: {dented_max} vs {kept_max}"
    );
}
