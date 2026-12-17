#![cfg(feature = "mesh")]
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

use std::fs;

use genos_assets::AssetRef;
use genos_meshkernel::{primitives, surface::Projection};
use genos_scene_program::{mesh_gpu_snapshot, mesh_view_open_file, mesh_view_pose};

#[test]
fn project_mesh_plays_linked_clips_and_animator_with_its_texture() {
    let root = std::env::temp_dir().join(format!("genos-viewer-project-{}", std::process::id()));
    let assets = root.join("assets");
    fs::create_dir_all(&assets).expect("project");
    let mut mesh = primitives::cuboid([1.0; 3]).expect("box");
    mesh.add_bone("root", None, [0.0; 3], Some([0.0, 1.0, 0.0]))
        .expect("bone");
    mesh.auto_weights(&mesh.model.vertices.keys().copied().collect::<Vec<_>>(), 1)
        .expect("weights");
    mesh.project_uvs(
        &mesh.model.faces.keys().copied().collect::<Vec<_>>(),
        Projection::Box,
        1.0,
    )
    .expect("UVs");
    mesh.texture = Some("assets/red.png".into());
    mesh.links.skeleton = Some(AssetRef::path("assets/rig.skeleton"));
    mesh.links.clip_sets = vec![AssetRef::path("assets/move.clips")];
    mesh.links.anim = Some(AssetRef::path("assets/move.anim"));
    fs::write(
        assets.join("red.png"),
        genos_debug::png::encode_png(2, 2, &[0, 0, 255, 255].repeat(4)),
    )
    .expect("texture");
    fs::write(
        assets.join("rig.skeleton"),
        r#"{"format":"genos-skeleton","version":1,
        "bones":[{"name":"root","position":[0,0,0],"tail":[0,1,0]}],
        "groups":{"hinge":{"root":1}}}"#,
    )
    .expect("rig");
    fs::write(
        assets.join("move.clips"),
        r#"{"format":"genos-clip-set","version":1,"skeleton":"assets/rig.skeleton",
        "clips":[{"name":"level","duration":1,"tracks":[{"bone":"root","keys":[
        {"time":0,"rotation":[0,0,0]}]}]},
        {"name":"tip","duration":1,"tracks":[{"bone":"root","keys":[
        {"time":0,"rotation":[0,0,0]},{"time":1,"rotation":[0,0,90]}]}]}]}"#,
    )
    .expect("clips");
    fs::write(
        assets.join("move.anim"),
        r#"{"format":"genos-anim","version":1,
        "base":{"states":[{"name":"idle","clip":"level"}]},
        "layers":[{"name":"swing","mask":"hinge","graph":{"states":[{"name":"swing","clip":"tip"}]}}]}"#,
    )
    .expect("animator");
    let file = assets.join("models/box.gmesh");
    mesh.save_file(&file).expect("mesh");

    let name = mesh_view_open_file(&file.to_string_lossy()).expect("open project mesh");
    let snapshot = mesh_gpu_snapshot(&name).expect("snapshot");
    assert!(
        snapshot.clips.iter().any(|clip| clip.name == "tip"),
        "{:?}",
        snapshot.clips
    );
    assert_eq!(
        &snapshot.texture.expect("project texture").rgba[..4],
        &[255, 0, 0, 255]
    );
    for clip in ["tip", "animator"] {
        let pose = mesh_view_pose(&name, clip, 0.5).expect("project pose");
        let tip = pose.bones[0].tail.expect("tip");
        assert!(
            (tip[0] + std::f32::consts::FRAC_1_SQRT_2).abs() < 0.03,
            "{clip}: {tip:?}"
        );
    }
    fs::remove_dir_all(root).expect("remove project");
}
