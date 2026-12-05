//! `select_shrink_fatten` with `proportional`: pushing a cap of a sphere
//! in leaves a hard step at the cap's edge without a falloff, and a smooth
//! slope with one. Vertices beyond the radius, and ones with no edge route
//! to the selection when `connected` is on, stay put.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn radii(extra: &str, tag: &str) -> Vec<(f64, f64)> {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 48, 32).unwrap_or_default())
        .ok();
    let cmd = format!(
        r#"[{{"command":"select_mode","mode":"vertex"}},{{"command":"select","by":"box","min":[-1,-1,0.47],"max":[1,1,1]}},
        {{"command":"select_shrink_fatten","distance":-0.04{extra}}}]"#
    );
    assert!(go(&mut docs, &cmd).is_ok(), "{extra}");
    let path =
        common::unique_temp_dir().join(format!("genos-sf-{}-{tag}.json", std::process::id()));
    assert!(go(
        &mut docs,
        &format!(r#"{{"command":"save","path":"{}"}}"#, path.display())
    )
    .is_ok());
    let mesh =
        Mesh::load_text(&std::fs::read_to_string(&path).unwrap_or_default()).unwrap_or_default();
    // (polar angle, radius) of every vertex
    mesh.model
        .vertices
        .values()
        .map(|p| {
            (
                (p[0] * p[0] + p[1] * p[1]).sqrt().atan2(p[2]),
                (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt(),
            )
        })
        .collect()
}

/// The biggest radius change between vertices that are close in polar angle.
fn steepest(points: &[(f64, f64)]) -> f64 {
    let mut sorted = points.to_vec();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    sorted
        .windows(2)
        .map(|w| (w[0].1 - w[1].1).abs())
        .fold(0.0, f64::max)
}

#[test]
fn without_a_falloff_the_cap_edge_is_a_hard_step() {
    let plain = radii("", "plain");
    assert!(
        steepest(&plain) > 0.035,
        "the whole cap moved 0.04 and its neighbours did not"
    );
}

#[test]
fn a_falloff_turns_the_step_into_a_slope_and_stops_at_the_radius() {
    let soft = radii(
        r#","proportional":{"radius":0.25,"falloff":"smooth"}"#,
        "soft",
    );
    assert!(
        steepest(&soft) < 0.015,
        "the step is spread over the radius: {}",
        steepest(&soft)
    );
    // Beyond the cap edge plus the radius nothing moved: the radius is on the sphere's equator side.
    let far: Vec<&(f64, f64)> = soft.iter().filter(|(a, _)| *a > 2.0).collect();
    assert!(
        !far.is_empty() && far.iter().all(|(_, r)| (r - 0.5).abs() < 1e-9),
        "far vertices stay on the sphere"
    );
    // And the cap itself moved in by the full distance.
    assert!(soft
        .iter()
        .filter(|(a, _)| *a < 0.05)
        .all(|(_, r)| (r - 0.46).abs() < 1e-6));
}

#[test]
fn a_bad_radius_is_refused() {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 16, 8).unwrap_or_default())
        .ok();
    let setup = r#"[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[-1,-1,0.3],"max":[1,1,1]}]"#;
    assert!(go(&mut docs, setup).is_ok());
    let bad = r#"{"command":"select_shrink_fatten","distance":-0.01,"proportional":{"radius":0}}"#;
    assert!(go(&mut docs, bad).is_err());
}
