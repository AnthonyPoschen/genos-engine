//! Live mesh-document rows are not among the models a scene file writes.

#![allow(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_scene::{Floor, Model, Scene, Vec3, DOCUMENT_SOURCE};

fn blank() -> Scene {
    Scene::empty(Floor {
        position: Vec3::new(0.0, 0.0, 0.0),
        half_x: 1.0,
        half_z: 1.0,
        color: [0.5; 3],
    })
}

fn model(name: &str, source: &str) -> Model {
    Model {
        name: name.to_owned(),
        asset: "assets/props/crate.glb".into(),
        source: source.to_owned(),
        translation: [1.0, 0.0, 1.0],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: [1.0; 3],
        vertices: 8,
        submeshes: 1,
        triangles: 12,
        materials: Vec::new(),
        clips: Vec::new(),
        joints: Vec::new(),
        skeleton: String::new(),
        center: [1.0, 0.0, 1.0],
        half: [0.5; 3],
    }
}

#[test]
fn a_live_mesh_document_row_is_left_out_of_the_saved_list() {
    let mut scene = blank();
    scene.spawn_model(model("Crate", "gltf")).expect("cooked");
    scene
        .spawn_model(model("live-box", &format!("{DOCUMENT_SOURCE}live-box")))
        .expect("live");
    let saved: Vec<&str> = scene
        .saved_models()
        .map(|(_, model)| model.name.as_str())
        .collect();
    let all: Vec<&str> = scene
        .models()
        .map(|(_, model)| model.name.as_str())
        .collect();
    assert_eq!(saved, ["Crate"]);
    assert_eq!(all, ["Crate", "live-box"]);
    let live = scene
        .models()
        .find(|(_, model)| model.name == "live-box")
        .map(|(_, model)| model);
    assert_eq!(live.and_then(Model::document), Some("live-box"));
}
