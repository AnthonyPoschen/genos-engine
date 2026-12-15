//! Live mesh-document rows are not among the models a scene file writes.

#![allow(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_scene::{saved::Overrides, Floor, Model, Scene, Vec3, DOCUMENT_SOURCE};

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
    let preview = scene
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
    let mut labels = Overrides::default();
    assert!(labels.rename(&scene, preview, "Temporary").is_err());
    assert!(labels.is_empty());
}

#[test]
fn an_instance_name_preserves_both_models_and_their_shared_asset() -> Result<(), String> {
    let mut scene = blank();
    let crate_model = model("Crate  #2 // Shared", "gltf");
    let first = scene.spawn_model(crate_model.clone()).expect("first");
    let second = scene.spawn_model(crate_model.clone()).expect("second");
    let file = "override model 1 name Near the stairs";
    let names = Overrides::parse(file)?;
    names.apply(&mut scene)?;
    assert_eq!(names.lines(), [file]);
    assert_eq!(
        names.instance_names(&scene).collect::<Vec<_>>(),
        [(second, "Near the stairs")]
    );
    assert_eq!(
        scene.models().map(|(_, m)| m).collect::<Vec<_>>(),
        [&crate_model, &crate_model]
    );
    let mut live = scene.clone();
    live.despawn_model(first).expect("remove neighbour");
    let mut renamed = Overrides::default();
    renamed.rename(&live, second, "Workshop")?;
    let mut saved = renamed.for_source(&live, &scene)?;
    assert_eq!(
        saved.instance_names(&scene).collect::<Vec<_>>(),
        [(second, "Workshop")]
    );
    let mut undo = Overrides::default();
    undo.rename(&live, second, &crate_model.name)?;
    saved.merge_changes(&undo.for_source(&live, &scene)?, &scene);
    assert!(
        saved.is_empty(),
        "undo must restore the original source name"
    );
    live.despawn_model(second).expect("remove named instance");
    live.spawn_model(crate_model).expect("replacement");
    assert!(renamed.instance_names(&live).next().is_none());
    assert!(renamed.rename(&live, second, "Stale target").is_err());
    Ok(())
}
