//! Lasso select takes the faces the viewer sees inside a drawn outline:
//! nothing outside it, nothing facing away, nothing hidden behind.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn go(docs: &mut Documents, text: &str) -> Value {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
        .unwrap_or(Value::Null)
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn bounds(v: &Value) -> Vec<f64> {
    let side = |k: &str| {
        v.get("bounds")
            .and_then(|b| b.get(k))
            .and_then(Value::as_array)
            .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect())
    };
    [side("min"), side("max")].concat()
}

#[test]
fn a_lasso_takes_only_the_visible_faces_inside_the_outline() {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 48, 32).unwrap_or_default())
        .ok();
    let r = go(
        &mut docs,
        r#"[{"command":"select_mode","mode":"face"},{"command":"select","by":"outline","outline":[[-0.2,-0.1],[0.2,-0.1],[0.2,0.1],[-0.2,0.1]]}]"#,
    );
    let reply = r
        .get("replies")
        .and_then(Value::as_array)
        .and_then(|a| a.last())
        .cloned()
        .unwrap_or(r);
    assert!(num(&reply, "faces") > 10.0, "{reply:?}");
    let b = bounds(&reply);
    assert_eq!(b.len(), 6, "{reply:?}");
    assert!(b[2] > 0.3, "a face facing away or behind was taken: {b:?}");
    assert!(
        b[0] > -0.23 && b[3] < 0.23 && b[1] > -0.13 && b[4] < 0.13,
        "a face outside the outline was taken: {b:?}"
    );
}

#[test]
fn the_lassoed_feature_is_measured_honestly_by_outline_fit() {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 64, 48).unwrap_or_default())
        .ok();
    let lasso = r#"{"command":"select","by":"outline","outline":[[-0.2,-0.1],[0.2,-0.1],[0.2,0.1],[-0.2,0.1]]}"#;
    go(&mut docs, r#"{"command":"select_mode","mode":"face"}"#);
    go(&mut docs, lasso);
    let fit = go(
        &mut docs,
        r#"{"command":"outline_fit","outline":[[-0.2,-0.1],[0.2,-0.1],[0.2,0.1],[-0.2,0.1]],"radius":0.4}"#,
    );
    assert!(num(&fit, "iou") > 0.8, "{fit:?}");
    let half = go(
        &mut docs,
        r#"{"command":"outline_fit","outline":[[-0.4,-0.1],[0.4,-0.1],[0.4,0.1],[-0.4,0.1]],"radius":0.45}"#,
    );
    assert!(
        (num(&half, "width_ratio") - 0.5).abs() < 0.08,
        "a feature half the reference's width: {half:?}"
    );
}
