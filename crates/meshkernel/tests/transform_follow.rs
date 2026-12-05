//! `follow` keeps a spread or slide on the surface: a patch widened across
//! a sphere wraps round it instead of standing off it as a shelf.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

/// Largest distance of any vertex from the sphere of radius 0.5.
fn off_sphere(mesh: &Mesh) -> f64 {
    mesh.model
        .vertices
        .values()
        .map(|p| ((p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt() - 0.5).abs())
        .fold(0.0, f64::max)
}

fn widened(follow: &str) -> f64 {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 64, 48).unwrap_or_default())
        .ok();
    let spread = format!(
        r#"[{{"command":"select","by":"box","min":[-0.15,-0.1,0.3],"max":[0.15,0.1,1]}},{{"command":"select_scale","factor":[1.8,1,1],"pivot":"bounds","proportional":{{"radius":0.1}}{follow}}}]"#
    );
    assert!(go(&mut docs, &spread).is_ok());
    let saved = common::unique_temp_dir().join(
        format!(
            "genos-follow-{}-{:?}-{}.json",
            std::process::id(),
            std::thread::current().id(),
            follow.len()
        )
        .replace(['(', ')'], ""),
    );
    assert!(go(
        &mut docs,
        &format!(r#"{{"command":"save","path":"{}"}}"#, saved.display())
    )
    .is_ok());
    Mesh::load_text(&std::fs::read_to_string(&saved).unwrap_or_default())
        .map_or(f64::NAN, |m| off_sphere(&m))
}

#[test]
fn a_widened_patch_stands_off_the_curve_without_follow_and_wraps_with_it() {
    let free = widened("");
    let wrapped = widened(r#","follow":true"#);
    assert!(
        free > 0.02,
        "the fault the option fixes should show: {free}"
    );
    assert!(
        wrapped < 0.004,
        "followed patch left the sphere by {wrapped}"
    );
}

#[test]
fn half_follow_lands_between_and_bad_strengths_are_refused() {
    let half = widened(r#","follow":0.5"#);
    assert!(half > 0.004 && half < widened(""), "{half}");
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 16, 12).unwrap_or_default())
        .ok();
    assert!(go(&mut docs, r#"[{"command":"select","by":"all"},{"command":"select_move","delta":[0.1,0,0],"follow":2}]"#).is_err());
}
