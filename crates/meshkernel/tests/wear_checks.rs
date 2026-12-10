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

#[test]
fn skin_under_cloth_that_a_vest_hides_is_covered_by_that_cloth() {
    let (mut mesh, coat) = coated();
    let front: Vec<u64> = coat.iter().copied().filter(|v| mesh.model.vertices[v][2] > 0.0).collect();
    let vest = mesh.append(&primitives::uv_sphere(0.19, 16, 12).unwrap_or_default()).added_vertices;
    assert!(mesh.add_part("coat_under_vest", Some("coat"), &front, &[]).is_ok());
    assert!(mesh.add_part("vest", None, &vest, &[]).is_ok());
    let command = r#"{"command":"set_slot","name":"vest","order":3,"optional":true,"default":"vest","options":[{"name":"vest","parts":["vest"],"hides":["coat_under_vest"]}]}"#;
    assert!(mesh.run(&parse(command).unwrap_or(genos_json::Value::Null)).is_ok());
    let rest = mesh.model.vertices.clone();
    assert_eq!(mesh.exposed(&rest), 0, "the hidden coat front still covers the chest, and the vest covers it");
    let mut posed = rest.clone();
    for v in &vest {
        if let Some(p) = posed.get_mut(v) {
            p[1] += 0.4;
        }
    }
    assert!(mesh.exposed(&posed) > 10, "the vest moved off the hidden coat front");
}

#[test]
fn a_region_on_a_top_that_is_not_worn_is_not_judged() {
    let (mut mesh, _) = coated();
    // A loose blouse outside the vest: the vest hides its front, but the coat is worn.
    let blouse = mesh.append(&primitives::uv_sphere(0.25, 16, 12).unwrap_or_default()).added_vertices;
    let front: Vec<u64> = blouse.iter().copied().filter(|v| mesh.model.vertices[v][2] > 0.0).collect();
    let vest = mesh.append(&primitives::uv_sphere(0.19, 16, 12).unwrap_or_default()).added_vertices;
    assert!(mesh.add_part("blouse", None, &blouse, &[]).is_ok());
    assert!(mesh.add_part("blouse_under_vest", Some("blouse"), &front, &[]).is_ok());
    assert!(mesh.add_part("vest", None, &vest, &[]).is_ok());
    for command in [
        r#"{"command":"set_slot","name":"coat","order":2,"optional":true,"default":"coat","options":[{"name":"coat","parts":["coat"],"hides":["chest"]},{"name":"blouse","parts":["blouse"]}]}"#,
        r#"{"command":"set_slot","name":"vest","order":3,"optional":true,"default":"vest","options":[{"name":"vest","parts":["vest"],"hides":["blouse_under_vest"]}]}"#,
    ] {
        assert!(mesh.run(&parse(command).unwrap_or(genos_json::Value::Null)).is_ok(), "{command}");
    }
    let rest = mesh.model.vertices.clone();
    assert_eq!(mesh.exposed(&rest), 0, "the blouse is not worn, so its front under the vest is not judged");
    assert!(mesh.set_active("coat", "blouse").is_ok());
    assert!(mesh.exposed(&rest) > 10, "worn, the blouse front lies outside the vest and is exposed");
}
