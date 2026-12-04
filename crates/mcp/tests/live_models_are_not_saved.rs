//! A live mesh-document row is not written into the scene file.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "a test aborts when a fixture fails"
)]

use std::path::PathBuf;

use genos_mcp::inspect;
use genos_scene::{Floor, Model, Scene, Vec3, DOCUMENT_SOURCE};

fn model(name: &str, source: &str) -> Model {
    Model {
        name: name.to_owned(),
        asset: "crate.glb".into(),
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
fn a_live_mesh_document_is_not_written_into_the_scene_file() {
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/live-models-not-saved.gscene");
    let _ = std::fs::remove_file(&file);
    inspect::set_scene_file(&file);
    let mut scene = Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 4.0,
        half_z: 4.0,
        color: [0.4; 3],
    });
    scene.spawn_model(model("Crate", "gltf")).expect("cooked");
    scene
        .spawn_model(model("live-box", &format!("{DOCUMENT_SOURCE}live-box")))
        .expect("live");
    inspect::save_scene(&scene).expect("save");
    let written = std::fs::read_to_string(&file).expect("scene file");
    assert!(written.contains("genos-scene 1"), "{written}");
    assert!(written.contains("Crate"), "{written}");
    assert!(!written.contains("mesh_doc:"), "{written}");
    assert!(!written.contains("live-box"), "{written}");
    let _ = std::fs::remove_file(&file);
}
