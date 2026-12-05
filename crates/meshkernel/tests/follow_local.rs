//! `follow` stays on the outer skin: with a lip-like pocket in a sphere
//! (inner walls and a floor behind the opening), a band of skin spread
//! sideways snaps back to the sphere, never onto the pocket's walls, floor,
//! or the far side. Excluded vertices neither move nor serve as targets.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn radius(p: &[f64; 3]) -> f64 {
    (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()
}

/// A sphere with a 0.06-deep pocket in front, a band of outer skin around
/// it spread sideways with the given `follow`; the saved mesh, and the ids
/// of the band's vertices.
fn spread(follow: &str, tag: &str) -> (Mesh, Vec<u64>) {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 64, 48).unwrap_or_default())
        .ok();
    let pocket = r#"[{"command":"select_mode","mode":"face"},{"command":"select","by":"box","min":[-0.08,-0.04,0.3],"max":[0.08,0.04,1]},
        {"command":"select_inset_region","amount":0.02},{"command":"select_move","delta":[0,0,-0.05]}]"#;
    assert!(go(&mut docs, pocket).is_ok());
    let band = r#"[{"command":"select_mode","mode":"vertex"},{"command":"select","by":"box","min":[-0.2,-0.12,0.3],"max":[0.2,0.12,1]},
        {"command":"select","by":"box","min":[-0.1,-0.06,0.3],"max":[0.1,0.06,1],"op":"subtract"},
        {"command":"select","by":"normal","direction":[0,0,1],"angle":60,"op":"intersect"},
        {"command":"selection_save","name":"band"}]"#;
    assert!(go(&mut docs, band).is_ok());
    let dir = common::unique_temp_dir();
    let (old, new) = (
        dir.join(format!("genos-fl-{}-{tag}-old.json", std::process::id())),
        dir.join(format!("genos-fl-{}-{tag}-new.json", std::process::id())),
    );
    assert!(go(
        &mut docs,
        &format!(r#"{{"command":"save","path":"{}"}}"#, old.display())
    )
    .is_ok());
    let moved = format!(
        r#"[{{"command":"select_move","delta":[0.03,0,0]{follow}}},{{"command":"save","path":"{}"}}]"#,
        new.display()
    );
    assert!(go(&mut docs, &moved).is_ok());
    let load = |p: &std::path::Path| {
        Mesh::load_text(&std::fs::read_to_string(p).unwrap_or_default()).unwrap_or_default()
    };
    let (before, mesh) = (load(&old), load(&new));
    let ids = mesh
        .model
        .vertices
        .iter()
        .filter(|(v, p)| {
            before
                .model
                .vertices
                .get(v)
                .is_some_and(|q| (0..3).any(|k| (p[k] - q[k]).abs() > 1e-9))
        })
        .map(|(v, _)| *v)
        .collect();
    (mesh, ids)
}

fn worst(mesh: &Mesh, ids: &[u64]) -> f64 {
    ids.iter()
        .filter_map(|v| mesh.model.vertices.get(v))
        .map(|p| (radius(p) - 0.5).abs())
        .fold(0.0, f64::max)
}

#[test]
fn a_band_round_a_pocket_wraps_the_outer_skin_not_the_inner_walls() {
    let (free, ids) = spread("", "free");
    assert!(ids.len() > 10, "{}", ids.len());
    assert!(
        worst(&free, &ids) > 0.004,
        "the spread should leave the sphere without follow: {}",
        worst(&free, &ids)
    );
    let (kept, ids) = spread(r#","follow":{"min_dot":0.6,"rings":6}"#, "local");
    assert!(
        worst(&kept, &ids) < 0.004,
        "band left the outer skin by {}",
        worst(&kept, &ids)
    );
}

#[test]
fn the_unlimited_snap_is_the_fault_the_limits_fix() {
    let (loose, ids) = spread(r#","follow":{"min_dot":-1,"rings":100000}"#, "loose");
    let (tight, _) = spread(r#","follow":{"min_dot":0.6,"rings":6}"#, "tight");
    assert!(
        worst(&loose, &ids) >= worst(&tight, &ids),
        "{} vs {}",
        worst(&loose, &ids),
        worst(&tight, &ids)
    );
}

#[test]
fn a_bad_min_dot_is_refused() {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 16, 12).unwrap_or_default())
        .ok();
    let bad = r#"[{"command":"select","by":"all"},{"command":"select_move","delta":[0.1,0,0],"follow":{"min_dot":3}}]"#;
    assert!(go(&mut docs, bad).is_err());
}

#[test]
fn an_excluded_set_stays_where_the_move_put_it() {
    let (mesh, ids) = spread(r#","follow":{"exclude":"band"}"#, "excl");
    assert!(
        worst(&mesh, &ids) > 0.004,
        "excluded vertices were snapped: {}",
        worst(&mesh, &ids)
    );
}
