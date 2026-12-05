//! `select_skin` keeps a box or sphere selection to the outer skin: with a
//! pocket (walls and a floor) in a sphere, the plain selection takes the
//! inner layers and the skin filter drops them, while the skin round the
//! pocket stays.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn selected(extra: &str, tag: &str) -> Vec<f64> {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 64, 48).unwrap_or_default())
        .ok();
    let pocket = r#"[{"command":"select_mode","mode":"face"},{"command":"select","by":"box","min":[-0.08,-0.04,0.3],"max":[0.08,0.04,1]},
        {"command":"select_inset_region","amount":0.02},{"command":"select_move","delta":[0,0,-0.05]}]"#;
    assert!(go(&mut docs, pocket).is_ok());
    let around = format!(
        r#"[{{"command":"select_mode","mode":"vertex"}},{{"command":"select","by":"box","min":[-0.2,-0.12,0.2],"max":[0.2,0.12,1]}}{extra},{{"command":"selection_save","name":"s"}}]"#
    );
    assert!(go(&mut docs, &around).is_ok(), "{extra}");
    let saved =
        common::unique_temp_dir().join(format!("genos-skin-{}-{tag}.json", std::process::id()));
    assert!(go(
        &mut docs,
        &format!(r#"{{"command":"save","path":"{}"}}"#, saved.display())
    )
    .is_ok());
    let text = std::fs::read_to_string(&saved).unwrap_or_default();
    let mesh = Mesh::load_text(&text).unwrap_or_default();
    let ids: Vec<u64> = parse(&text)
        .ok()
        .and_then(|v| {
            v.get("mesh")
                .and_then(|m| m.get("selection"))
                .and_then(|s| s.get("vertices"))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_u64).collect())
        })
        .unwrap_or_default();
    ids.iter()
        .filter_map(|v| mesh.model.vertices.get(v))
        .map(|p| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt())
        .collect()
}

#[test]
fn the_plain_box_takes_the_pocket_and_the_skin_filter_does_not() {
    let plain = selected("", "plain");
    assert!(
        plain.iter().any(|r| *r < 0.49),
        "the box should reach the pocket's walls and floor"
    );
    let skin = selected(r#",{"command":"select_skin","direction":[0,0,1]}"#, "skin");
    assert!(
        skin.len() > 50,
        "the skin round the pocket stays: {} (plain {})",
        skin.len(),
        plain.len()
    );
    assert!(
        skin.iter().all(|r| *r > 0.495),
        "an inner layer was kept: min radius {}",
        skin.iter().fold(1.0, |a: f64, r| a.min(*r))
    );
}

#[test]
fn a_sharp_turn_limit_decides_whether_the_rim_chain_reaches_the_walls() {
    let wide = selected(
        r#",{"command":"select_skin","direction":[0,0,1],"angle":85,"max_turn":179}"#,
        "wide",
    );
    assert!(
        wide.iter().any(|r| *r < 0.49),
        "with no turn limit the chain walks down the walls"
    );
}

#[test]
fn a_zero_direction_is_refused() {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 16, 12).unwrap_or_default())
        .ok();
    assert!(go(
        &mut docs,
        r#"{"command":"select_skin","direction":[0,0,0]}"#
    )
    .is_err());
}
