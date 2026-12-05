//! `select_extrude` with a `direction` and a `distance` moves the faces
//! `distance` along the direction (it used to treat the direction as the
//! whole move and ignore the distance); a direction alone is still the move.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

fn top_after(command: &str) -> f64 {
    let mut docs = Documents::new();
    docs.open("g", primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default())
        .ok();
    let run = |docs: &mut Documents, text: &str| {
        docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
    };
    run(&mut docs, r#"{"command":"select_mode","mode":"face"}"#).ok();
    run(
        &mut docs,
        r#"{"command":"select","by":"normal","direction":[0,1,0],"angle":10}"#,
    )
    .ok();
    run(&mut docs, command).ok();
    let last = run(&mut docs, r#"{"command":"select","by":"all"}"#).unwrap_or(Value::Null);
    last.get("bounds")
        .and_then(|b| b.get("max"))
        .and_then(Value::as_array)
        .and_then(|m| m[1].as_f64())
        .unwrap_or(f64::NAN)
}

#[test]
fn direction_with_distance_moves_that_far() {
    let top = top_after(r#"{"command":"select_extrude","direction":[0,5,0],"distance":0.25}"#);
    assert!(
        (top - 0.75).abs() < 1e-9,
        "a 0.25 extrude of a face at 0.5 reaches 0.75, got {top}"
    );
}

#[test]
fn a_direction_alone_is_still_the_whole_move() {
    let top = top_after(r#"{"command":"select_extrude","direction":[0,0.25,0]}"#);
    assert!((top - 0.75).abs() < 1e-9, "got {top}");
}
