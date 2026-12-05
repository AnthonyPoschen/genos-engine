//! `render_view` frames a close-up from `extent` (half the view's height)
//! or from `radius` around `center`; neither is silently ignored.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn render(docs: &mut Documents, extra: &str) -> Result<Value, String> {
    let png = common::unique_temp_dir().join("frame.png");
    let text = format!(
        r#"{{"command":"render_view","center":[0,0,0.5],"size":64,"png":"{}"{extra}}}"#,
        png.display()
    );
    docs.execute("r", "agent", &parse(&text).unwrap_or(Value::Null), None)
}

fn extent(reply: &Result<Value, String>) -> f64 {
    reply
        .as_ref()
        .ok()
        .and_then(|r| r.get("extent"))
        .and_then(Value::as_f64)
        .unwrap_or(f64::NAN)
}

#[test]
fn extent_and_radius_both_frame_a_close_up() {
    let mut docs = Documents::new();
    docs.open("r", primitives::uv_sphere(0.5, 24, 16).unwrap_or_default())
        .ok();
    let whole = extent(&render(&mut docs, ""));
    assert!(whole > 0.4, "the default frames the whole mesh: {whole}");
    let by_extent = extent(&render(&mut docs, r#","extent":0.05"#));
    assert!((by_extent - 0.05).abs() < 1e-12, "{by_extent}");
    let by_radius = render(&mut docs, r#","radius":0.05"#);
    assert!(
        (extent(&by_radius) - 0.05).abs() < 1e-12,
        "radius alone frames the close-up: {by_radius:?}"
    );
    let center = by_radius
        .as_ref()
        .ok()
        .and_then(|r| r.get("center"))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(genos_json::encode(&center), "[0,0,0.5]", "around center");
    let both = extent(&render(&mut docs, r#","radius":0.05,"extent":0.02"#));
    assert!(
        (both - 0.02).abs() < 1e-12,
        "extent still wins when both are given: {both}"
    );
    let wrong = render(&mut docs, r#","radius":0.05,"frame":"all""#);
    assert!(
        wrong.is_err_and(|e| e.contains("radius")),
        "a radius that would be ignored is refused"
    );
    assert!(
        render(&mut docs, r#","light":"headlight""#).is_ok(),
        "light is accepted"
    );
}
