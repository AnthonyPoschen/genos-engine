//! The combination gate's posed checks: tears on garments and hidden faces
//! left exposed (ported from the S3b surface checks).

use genos_docstore::Editable;
use genos_json::parse;
use genos_meshkernel::{primitives, Mesh};

/// A body sphere with a `chest` region (its +z half) that a coat sphere
/// over it hides.
fn coated() -> (Mesh, Vec<u64>) {
    let mut mesh = primitives::uv_sphere(0.15, 16, 12).unwrap_or_default();
    let body: Vec<u64> = mesh.model.vertices.keys().copied().collect();
    let chest: Vec<u64> = body.iter().copied().filter(|v| mesh.model.vertices[v][2] > 0.02).collect();
    let coat = mesh.append(&primitives::uv_sphere(0.17, 16, 12).unwrap_or_default()).added_vertices;
    assert!(mesh.add_part("body", None, &body, &[]).is_ok());
    assert!(mesh.add_part("chest", Some("body"), &chest, &[]).is_ok());
    assert!(mesh.add_part("coat", None, &coat, &[]).is_ok());
    for command in [
        r#"{"command":"set_slot","name":"body","order":0,"options":[{"name":"body","parts":["body"]}]}"#,
        r#"{"command":"set_slot","name":"coat","order":2,"optional":true,"default":"coat","options":[{"name":"coat","parts":["coat"],"hides":["chest"]}]}"#,
    ] {
        assert!(mesh.run(&parse(command).unwrap_or(genos_json::Value::Null)).is_ok(), "{command}");
    }
    (mesh, coat)
}

#[test]
fn a_stretched_coat_vertex_is_a_visible_tear_and_the_body_is_not_judged() {
    let (mesh, coat) = coated();
    let rest = mesh.model.vertices.clone();
    assert_eq!(mesh.tears(&rest, &rest).visible, 0);
    let mut posed = rest.clone();
    let pulled = coat[40];
    if let Some(p) = posed.get_mut(&pulled) {
        *p = [p[0] * 1.6, p[1] * 1.6, p[2] * 1.6];
    }
    let t = mesh.tears(&rest, &posed);
    assert!(t.visible == 1 && t.edges >= 3 && t.max_ratio > TEAR_LONG, "{t:?}");
    let mut body_pulled = rest.clone();
    if let Some(p) = body_pulled.get_mut(&1) {
        *p = [p[0] * 1.6, p[1] * 1.6, p[2] * 1.6];
    }
    assert_eq!(mesh.tears(&rest, &body_pulled).edges, 0, "the body is not a garment");
}

const TEAR_LONG: f64 = genos_meshkernel::wear_checks::TEAR_LONG;

#[test]
fn a_hidden_chest_is_exposed_when_the_coat_moves_off_it() {
    let (mesh, coat) = coated();
    let rest = mesh.model.vertices.clone();
    assert_eq!(mesh.exposed(&rest), 0, "the coat covers the chest at rest");
    let mut posed = rest.clone();
    for v in &coat {
        if let Some(p) = posed.get_mut(v) {
            p[1] += 0.3;
        }
    }
    assert!(mesh.exposed(&posed) > 10, "the coat moved off the chest");
}
