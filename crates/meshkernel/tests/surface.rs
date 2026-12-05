//! UVs and skin on a native mesh, graded by the checks.

use genos_json::{parse, Value};
use genos_meshcheck::{skin, uv};
use genos_meshkernel::document::{starting_mesh, Documents};
use genos_meshkernel::surface::Projection;
use genos_meshkernel::{primitives, Mesh};

fn uv_failures(mesh: &Mesh) -> Vec<String> {
    uv::check(&mesh.model, Some(1024.0)).failures(2.0, 3.0)
}

#[test]
fn a_box_projection_maps_every_face_with_no_mirroring_and_no_stretch() {
    let mut cube = primitives::cuboid([2.0, 3.0, 4.0]).unwrap_or_default();
    assert!(cube.project_uvs(&[], Projection::Box, 2.0).is_ok());
    let found = uv::check(&cube.model, Some(1024.0));
    assert!(!found.unmapped);
    assert_eq!(found.mapped_faces, 6);
    assert_eq!(found.incomplete_faces.len(), 0);
    assert_eq!(found.mirrored_faces, 0);
    assert!(found.stretch_p95 < 1.0001, "{}", found.stretch_p95);
    assert_eq!(uv_failures(&cube).len(), 0);
}

#[test]
fn walls_from_an_extrude_are_unmapped_until_projected() {
    let mut cube = primitives::cuboid([2.0, 2.0, 2.0]).unwrap_or_default();
    cube.project_uvs(&[], Projection::Box, 2.0).ok();
    cube.extrude_faces(&[6], 1.0).ok();
    let found = uv::check(&cube.model, None);
    assert_eq!(found.incomplete_faces.len(), 4, "the four walls");
    assert_ne!(uv_failures(&cube).len(), 0);
    assert!(cube.project_uvs(&[], Projection::Box, 2.0).is_ok());
    assert_eq!(uv_failures(&cube).len(), 0);
}

#[test]
fn a_planar_projection_keeps_a_grid_square() {
    let mut plane = primitives::grid(4.0, 2.0, 4, 2).unwrap_or_default();
    assert!(plane.project_uvs(&[], Projection::Planar(1), 4.0).is_ok());
    let found = uv::check(&plane.model, Some(1024.0));
    assert!(found.stretch_p95 < 1.0001);
    assert_eq!(found.mirrored_faces, 0);
    let density = found.density.map_or(0.0, |d| d.ratio);
    assert!((density - 1.0).abs() < 1e-9, "{density}");
}

#[test]
fn a_projection_of_some_faces_leaves_the_rest_alone() {
    let mut cube = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    assert!(cube.project_uvs(&[1, 2], Projection::Box, 1.0).is_ok());
    assert_eq!(cube.model.uvs.len(), 2);
}

#[test]
fn bad_projections_are_refused() {
    let mut cube = primitives::cuboid([1.0, 1.0, 1.0]).unwrap_or_default();
    assert!(cube.project_uvs(&[], Projection::Box, 0.0).is_err());
    assert!(cube.project_uvs(&[], Projection::Box, f64::NAN).is_err());
    assert!(cube.project_uvs(&[], Projection::Planar(3), 1.0).is_err());
    assert!(cube.project_uvs(&[99], Projection::Box, 1.0).is_err());
    assert_eq!(cube.model.uvs.len(), 0);
}

fn tube() -> Mesh {
    let mut tube = primitives::cylinder(0.5, 3.0, 12).unwrap_or_default();
    for (name, parent, y) in [
        ("hip", None, -1.5),
        ("spine", Some("hip"), -0.5),
        ("head", Some("spine"), 0.5),
    ] {
        assert!(tube
            .add_bone(name, parent, [0.0, y, 0.0], Some([0.0, y + 1.0, 0.0]))
            .is_ok());
    }
    tube
}

#[test]
fn automatic_weights_pass_the_skin_check() {
    let mut mesh = tube();
    assert_eq!(mesh.auto_weights(&[], 2), Ok(24));
    let found = skin::check(&mesh.model);
    assert_eq!(found.failures().len(), 0, "{:?}", found.failures());
    assert_eq!(found.weighted_vertices, 24);
    assert_eq!(found.over_influence_vertices, 0);
    let pose = skin::stress(&mesh.model, 1.5);
    assert_eq!(pose.failures().len(), 0, "{:?}", pose.failures());
}

#[test]
fn explicit_weights_are_validated() {
    let mut mesh = tube();
    let one = [("hip".to_owned(), 1.0)];
    assert!(mesh.set_weights(&[1, 2], &one).is_ok());
    assert_eq!(mesh.model.weights.len(), 2);
    let half = [("hip".to_owned(), 0.5), ("spine".to_owned(), 0.5)];
    assert!(mesh.set_weights(&[1], &half).is_ok());
    let before = mesh.clone();
    assert!(
        mesh.set_weights(&[1], &[("hip".to_owned(), 0.5)]).is_err(),
        "sum"
    );
    assert!(
        mesh.set_weights(&[1], &[("tail".to_owned(), 1.0)]).is_err(),
        "unknown bone"
    );
    assert!(
        mesh.set_weights(&[1], &[("hip".to_owned(), 1.5), ("spine".to_owned(), -0.5)])
            .is_err(),
        "negative"
    );
    assert!(
        mesh.set_weights(&[1], &[("hip".to_owned(), 0.5), ("hip".to_owned(), 0.5)])
            .is_err(),
        "repeat"
    );
    assert!(mesh.set_weights(&[999], &one).is_err(), "unknown vertex");
    assert!(mesh.set_weights(&[1], &[]).is_err(), "none");
    let five: Vec<(String, f64)> = ["hip", "spine", "head", "a", "b"]
        .iter()
        .map(|n| ((*n).to_owned(), 0.2))
        .collect();
    assert!(mesh.set_weights(&[1], &five).is_err(), "five");
    assert_eq!(mesh, before);
}

#[test]
fn bones_are_refused_when_duplicate_or_parentless() {
    let mut mesh = Mesh::new();
    assert!(mesh.add_bone("root", None, [0.0; 3], None).is_ok());
    assert!(mesh.add_bone("root", None, [0.0; 3], None).is_err());
    assert!(mesh.add_bone("", None, [0.0; 3], None).is_err());
    assert!(mesh
        .add_bone("arm", Some("shoulder"), [0.0; 3], None)
        .is_err());
    assert!(mesh.auto_weights(&[], 2).is_err() || mesh.model.vertices.is_empty());
    let mut bare = primitives::cuboid([1.0; 3]).unwrap_or_default();
    assert!(bare.auto_weights(&[], 2).is_err(), "no bones");
}

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

#[test]
fn a_rigged_textured_mesh_is_built_and_graded_through_a_document() {
    let mut docs = Documents::new();
    let mesh = starting_mesh(&json(
        r#"{"primitive":{"kind":"cylinder","radius":0.5,"height":3,"segments":12}}"#,
    ))
    .unwrap_or_default();
    docs.open("tube", mesh).ok();
    let build = r#"[
        {"command":"add_bone","name":"hip","position":[0,-1.5,0],"tail":[0,-0.5,0]},
        {"command":"add_bone","name":"spine","parent":"hip","position":[0,-0.5,0],"tail":[0,0.5,0]},
        {"command":"add_bone","name":"head","parent":"spine","position":[0,0.5,0],"tail":[0,1.5,0]},
        {"command":"auto_weights","count":2},
        {"command":"project_uvs","projection":"box","size":2}
    ]"#;
    assert!(docs.execute("tube", "agent", &json(build), None).is_ok());
    let said = docs
        .execute(
            "tube",
            "agent",
            &json(r#"{"command":"check","texture_size":1024}"#),
            None,
        )
        .unwrap_or(Value::Null);
    let failures = said
        .get("failures")
        .and_then(Value::as_array)
        .map(<[Value]>::len);
    assert_eq!(failures, Some(0), "{said:?}");
    assert_eq!(docs.revision("tube"), Ok(2), "the check moved nothing");
    assert!(docs.undo("tube", "agent").is_ok());
    let after = docs
        .execute("tube", "agent", &json(r#"{"command":"check"}"#), None)
        .unwrap_or(Value::Null);
    assert!(after.get("failures").and_then(Value::as_array).is_some());
    let bad =
        json(r#"{"command":"set_weights","vertices":[1],"weights":[{"bone":"x","weight":1}]}"#);
    assert!(docs.execute("tube", "agent", &bad, None).is_err());
    let typo = json(r#"{"command":"project_uvs","projection":"sphere"}"#);
    assert!(docs.execute("tube", "agent", &typo, None).is_err());
}
