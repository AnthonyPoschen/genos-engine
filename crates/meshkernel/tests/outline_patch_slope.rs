//! `outline_patch` on surface turning away from the view: an opening laid
//! on a sphere 0° to 70° off the view axis must not fold or collapse faces
//! (gated by `junk_report`), as the outer eye corner on the side of a face.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

const R: f64 = 0.5;

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("s", "agent", &parse(text).unwrap_or(Value::Null), None)
        .map(|v| v.get("reply").cloned().unwrap_or(v))
}

/// Folds and degenerate faces near an opening cut `deg` off the view axis.
fn junk_at(deg: f64) -> (f64, f64, String) {
    let mut docs = Documents::new();
    docs.open("s", primitives::uv_sphere(R, 96, 64).unwrap_or_default())
        .ok();
    let tilt = deg.to_radians();
    let (cx, half_w, half_h) = (R * tilt.sin(), 0.08 * tilt.cos(), 0.05);
    let outline: Vec<String> = (0..24)
        .map(|k| {
            let t = std::f64::consts::TAU * f64::from(k) / 24.0;
            format!("[{:.5},{:.5}]", cx + half_w * t.cos(), half_h * t.sin())
        })
        .collect();
    let patch = format!(
        r#"{{"command":"outline_patch","center":[0,0,0],"yaw":0,"outline":[{}],"open":0.4,"rings":4,"depth":0.05}}"#,
        outline.join(",")
    );
    if let Err(e) = go(&mut docs, &patch) {
        return (f64::NAN, f64::NAN, e);
    }
    let centre = [R * tilt.sin(), 0.0, R * tilt.cos()];
    let report = go(
        &mut docs,
        &format!(r#"[{{"command":"select_mode","mode":"vertex"}},{{"command":"select","by":"sphere","center":[{},{},{}],"radius":0.2}},{{"command":"junk_report","top":3}}]"#, centre[0], centre[1], centre[2]),
    )
    .unwrap_or(Value::Null);
    let last = report
        .get("replies")
        .and_then(Value::as_array)
        .and_then(|r| r.last())
        .cloned()
        .unwrap_or(Value::Null);
    let n = |k: &str| last.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
    (n("folds"), n("degenerate"), genos_json::encode(&last))
}

#[test]
fn an_opening_on_surface_turning_away_from_the_view_does_not_fold() {
    for deg in [0.0, 45.0, 60.0, 70.0] {
        let (folds, degenerate, said) = junk_at(deg);
        assert!(
            folds == 0.0 && degenerate == 0.0,
            "{deg}° off the view: {said}"
        );
    }
}
