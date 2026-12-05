//! `select_knife_project` casts an outline drawn in a view onto the surface
//! and cuts along it. On a sphere seen from the front, a square outline
//! cuts a ring whose vertices sit on the sphere in front, on the square's
//! projection; an outline off the mesh, or a lone point, is refused and
//! leaves the mesh alone.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn open() -> Documents {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 96, 64).unwrap_or_default())
        .ok();
    docs
}

fn saved(docs: &mut Documents, tag: &str) -> (Mesh, Vec<u64>) {
    let path =
        common::unique_temp_dir().join(format!("genos-kp-{}-{tag}.json", std::process::id()));
    assert!(go(
        docs,
        &format!(r#"{{"command":"save","path":"{}"}}"#, path.display())
    )
    .is_ok());
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let ids = parse(&text)
        .ok()
        .and_then(|v| {
            v.get("mesh")
                .and_then(|m| m.get("selection"))
                .and_then(|s| s.get("vertices"))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_u64).collect())
        })
        .unwrap_or_default();
    (Mesh::load_text(&text).unwrap_or_default(), ids)
}

#[test]
fn a_square_outline_is_cut_onto_the_front_of_a_sphere() {
    let mut docs = open();
    let cut = r#"{"command":"select_knife_project","outline":[[-0.1,-0.1],[0.1,-0.1],[0.1,0.1],[-0.1,0.1]],"closed":true,"yaw":0,"pitch":0,"center":[0,0,0]}"#;
    let done = go(&mut docs, cut);
    assert!(done.is_ok(), "{done:?}");
    let (mesh, ids) = saved(&mut docs, "after");
    assert!(ids.len() >= 8, "the cut edges are selected: {}", ids.len());
    for id in ids {
        let p = mesh.model.vertices[&id];
        assert!(p[2] > 0.4, "on the front: {p:?}");
        let off_square = (p[0].abs().max(p[1].abs()) - 0.1).abs();
        assert!(
            off_square < 0.01,
            "{p:?} is {off_square} off the projected square"
        );
    }
}

#[test]
fn an_outline_off_the_mesh_or_a_lone_point_is_refused() {
    let mut docs = open();
    let before = saved(&mut docs, "before2").0.model.vertices.len();
    let miss = r#"{"command":"select_knife_project","outline":[[2,2],[3,2],[3,3]],"yaw":0,"pitch":0,"center":[0,0,0]}"#;
    assert!(go(&mut docs, miss).is_err());
    let lone = r#"{"command":"select_knife_project","outline":[[0,0]],"yaw":0,"pitch":0,"center":[0,0,0]}"#;
    assert!(go(&mut docs, lone).is_err());
    assert_eq!(saved(&mut docs, "after2").0.model.vertices.len(), before);
}
