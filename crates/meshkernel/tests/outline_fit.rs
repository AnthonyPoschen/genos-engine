//! The gross-form check is trusted only if it sees gross-form faults: a
//! feature made wider, narrower, thinner or thicker than its traced outline
//! must drop the overlap and move the matching ratio, while the untouched
//! feature scores near a perfect fit.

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

/// A patch of sphere facing the front view, and the outline traced from it.
fn feature() -> (Documents, String) {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 64, 48).unwrap_or_default())
        .ok();
    go(
        &mut docs,
        r#"[{"command":"select_mode","mode":"face"},{"command":"select","by":"box","min":[-0.2,-0.1,0.3],"max":[0.2,0.1,1]}]"#,
    );
    let probe = go(
        &mut docs,
        r#"{"command":"outline_fit","outline":[[-0.1,-0.1],[0.1,-0.1],[0.1,0.1],[-0.1,0.1]],"radius":0.4}"#,
    );
    let b: Vec<f64> = probe
        .get("mesh_box")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_f64).collect());
    assert_eq!(b.len(), 4, "{probe:?}");
    let outline = format!(
        "[[{},{}],[{},{}],[{},{}],[{},{}]]",
        b[0], b[1], b[2], b[1], b[2], b[3], b[0], b[3]
    );
    (docs, outline)
}

fn fit(docs: &mut Documents, outline: &str) -> Value {
    go(
        docs,
        &format!(r#"{{"command":"outline_fit","outline":{outline},"radius":0.4}}"#),
    )
}

#[test]
fn the_traced_feature_itself_fits() {
    let (mut docs, outline) = feature();
    let f = fit(&mut docs, &outline);
    assert!(num(&f, "iou") > 0.9, "{f:?}");
    assert!((num(&f, "width_ratio") - 1.0).abs() < 0.05, "{f:?}");
    assert!((num(&f, "height_ratio") - 1.0).abs() < 0.05, "{f:?}");
}

#[test]
fn widening_narrowing_thinning_and_thickening_are_each_seen() {
    for (factor, width, height) in [
        ([1.4, 1.0], 1.4, 1.0),
        ([0.65, 1.0], 0.65, 1.0),
        ([1.0, 0.6], 1.0, 0.6),
        ([1.0, 1.4], 1.0, 1.4),
    ] {
        let (mut docs, outline) = feature();
        go(
            &mut docs,
            &format!(
                r#"{{"command":"select_scale","factor":[{},{},1],"pivot":"bounds"}}"#,
                factor[0], factor[1]
            ),
        );
        let f = fit(&mut docs, &outline);
        assert!(num(&f, "iou") < 0.8, "{factor:?}: {f:?}");
        assert!(
            (num(&f, "width_ratio") - width).abs() < 0.08,
            "{factor:?}: {f:?}"
        );
        assert!(
            (num(&f, "height_ratio") - height).abs() < 0.08,
            "{factor:?}: {f:?}"
        );
        assert!(
            (num(&f, "area_ratio") - width * height).abs() < 0.12,
            "{factor:?}: {f:?}"
        );
    }
}

#[test]
fn faces_turned_away_or_a_degenerate_outline_are_refused() {
    let (mut docs, outline) = feature();
    let away = docs.execute(
        "g",
        "agent",
        &parse(&format!(
            r#"{{"command":"outline_fit","outline":{outline},"radius":0.4,"yaw":180}}"#
        ))
        .unwrap_or(Value::Null),
        None,
    );
    assert!(away.is_err());
    let flat = docs.execute(
        "g",
        "agent",
        &parse(r#"{"command":"outline_fit","outline":[[0,0],[0.1,0]],"radius":0.4}"#)
            .unwrap_or(Value::Null),
        None,
    );
    assert!(flat.is_err());
}
