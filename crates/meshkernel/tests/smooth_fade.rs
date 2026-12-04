//! Smoothing with fade leaves the selection's edge where it was, so the
//! smoothed patch meets the rest with no seam.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

/// The largest height change, after smoothing a raised plateau, among the
/// vertices on the selection's edge ring.
fn edge_shift(fade: Option<f64>) -> f64 {
    let mut docs = Documents::new();
    docs.open("g", primitives::grid(2.0, 2.0, 20, 20).unwrap_or_default())
        .ok();
    let pick = r#"{"command":"select","by":"sphere","center":[0,0,0],"radius":[0.5,1,0.5]}"#;
    assert!(go(&mut docs, r#"{"command":"select_mode","mode":"vertex"}"#).is_ok());
    assert!(go(&mut docs, pick).is_ok());
    assert!(go(&mut docs, r#"{"command":"select_move","delta":[0,0.1,0]}"#).is_ok());
    let smooth = match fade {
        Some(f) => format!(r#"{{"command":"select_smooth","factor":0.5,"repeat":5,"fade":{f}}}"#),
        None => r#"{"command":"select_smooth","factor":0.5,"repeat":5}"#.to_owned(),
    };
    assert!(go(&mut docs, &smooth).is_ok());
    let read = go(&mut docs, r#"{"command":"read"}"#).unwrap_or(Value::Null);
    let Some(Value::Object(pairs)) = read.get("vertices") else {
        return f64::NAN;
    };
    pairs
        .iter()
        .filter_map(|(_, v)| {
            let p: Vec<f64> = v.as_array()?.iter().filter_map(Value::as_f64).collect();
            let r = p[0].hypot(p[2]);
            (r > 0.4 && r < 0.48).then(|| (p[1] - 0.1).abs())
        })
        .fold(0.0, f64::max)
}

#[test]
fn fade_keeps_the_selection_edge_still() {
    let hard = edge_shift(None);
    let soft = edge_shift(Some(0.3));
    assert!(hard > 0.005, "without fade the edge moves: {hard}");
    assert!(soft < 0.2 * hard, "with fade it stays: {soft} vs {hard}");
}
