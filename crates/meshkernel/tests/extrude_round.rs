//! A patch picked from a mixed triangle and quad grid (after a local
//! subdivision) extrudes with a stepped, spiky wall; with `round_outline` its
//! raised rim is round.

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::primitives;

/// The spread of the raised rim's distance from the axis, as a share of its
/// mean: 0 is a perfect circle.
fn rim_spread(patch: f64, round: Option<u32>) -> f64 {
    let mut docs = Documents::new();
    docs.open("g", primitives::grid(2.0, 2.0, 16, 16).unwrap_or_default())
        .ok();
    let mut go = |text: &str| docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None);
    let pick = format!(
        r#"{{"command":"select","by":"sphere","center":[0,0,0],"radius":[{patch},1,{patch}]}}"#
    );
    assert!(go(r#"{"command":"select_mode","mode":"face"}"#).is_ok());
    assert!(
        go(r#"{"command":"select","by":"sphere","center":[0,0,0],"radius":[0.8,1,0.8]}"#).is_ok()
    );
    assert!(go(r#"{"command":"select_subdivide"}"#).is_ok());
    assert!(go(&pick).is_ok());
    let extrude = match round {
        Some(n) => {
            format!(r#"{{"command":"select_extrude","direction":[0,0.2,0],"round_outline":{n}}}"#)
        }
        None => r#"{"command":"select_extrude","direction":[0,0.2,0]}"#.to_owned(),
    };
    assert!(go(&extrude).is_ok());
    let read = go(r#"{"command":"read"}"#).unwrap_or(Value::Null);
    let reply = read.get("reply").unwrap_or(&read);
    let Some(Value::Object(pairs)) = reply.get("vertices") else {
        return f64::NAN;
    };
    // The outermost raised point in each of 32 directions round the axis.
    let mut outer = [0.0_f64; 32];
    for (_, v) in pairs {
        let Some(list) = v.as_array() else { continue };
        let p: Vec<f64> = list.iter().filter_map(Value::as_f64).collect();
        if p[1] > 0.1 {
            let turn = (p[2].atan2(p[0]) / std::f64::consts::TAU + 0.5) * 32.0;
            let bin = (0..32_usize)
                .find(|b| f64::from(u32::try_from(*b + 1).unwrap_or(32)) > turn)
                .unwrap_or(31);
            outer[bin] = outer[bin].max(p[0].hypot(p[2]));
        }
    }
    let mean = outer.iter().sum::<f64>() / 32.0;
    let hi = outer.iter().copied().fold(f64::MIN, f64::max);
    let lo = outer.iter().copied().fold(f64::MAX, f64::min);
    (hi - lo) / mean
}

#[test]
fn round_outline_makes_the_raised_rim_round() {
    for patch in [0.3, 0.55] {
        let stepped = rim_spread(patch, None);
        let round = rim_spread(patch, Some(20));
        assert!(
            round < 0.6 * stepped,
            "patch {patch}: stepped {stepped}, round {round}"
        );
    }
}

#[test]
fn round_outline_zero_is_off() {
    assert!((rim_spread(0.3, Some(0)) - rim_spread(0.3, None)).abs() < 1e-12);
}
