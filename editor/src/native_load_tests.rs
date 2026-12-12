//! The same native asset in a game world and in the editor. Run the two
//! soldier probes in separate release processes for first-load timings.
use super::empty_studio_world;
use crate::{Editor, MESH_SOURCE};
use genos_render::DrawKind;
use genos_scene_program::native_mesh::{NativeScene, Transform};
use std::path::Path;
use std::time::Instant;

const SOLDIER: &str = "assets/source/soldier/dressed_cage.gmesh";

#[test]
fn spawning_after_preload_never_needs_the_source() -> Result<(), String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let dir = root.join(format!("genos-debug/native-load-{}", std::process::id()));
    let path = dir.join("head.json");
    let mut game = NativeScene::new(empty_studio_world());
    assert!(game.spawn(&path, Transform::IDENTITY).is_err());
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::copy(root.join("crates/meshkernel/tests/fixtures/base_head_2026-12-08.json"), &path).map_err(|e| e.to_string())?;
    let result = game.preload(&path);
    std::fs::remove_file(&path).map_err(|e| e.to_string())?;
    std::fs::remove_dir(&dir).map_err(|e| e.to_string())?;
    result?;
    game.preload(&path)?;
    let a = game.spawn(&path, Transform::IDENTITY)?;
    let b = game.spawn(
        &path,
        Transform {
            translation: [5.0, 0.0, 0.0],
            ..Transform::IDENTITY
        },
    )?;
    assert_ne!(a.handle, b.handle);
    assert!(!a.objects.is_empty());
    assert_eq!(a.objects.len(), b.objects.len());
    assert_eq!(a.objects.end, b.objects.start);
    let objects = &game.world().objects;
    assert!((objects[b.objects.start].bounds.center[0] - objects[a.objects.start].bounds.center[0] - 5.0).abs() < 0.001);
    Ok(())
}

#[test]
#[ignore = "requires the LFS soldier, maps and linked assets"]
fn native_game_load() -> Result<(), String> {
    let path = Path::new(SOLDIER);
    let mut game = NativeScene::new(empty_studio_world());
    let start = Instant::now();
    game.preload(path)?;
    eprintln!("native preload {:?}", start.elapsed());
    let atlas = game.world().color_atlas.rgba.as_ptr();
    let surfaces = game.world().surfaces.len();
    let mut times = Vec::new();
    let mut last = None;
    for _ in 0..11 {
        let start = Instant::now();
        let instance = game.spawn(path, Transform::IDENTITY)?;
        times.push(start.elapsed());
        assert!(instance.skin.is_none() || last != instance.skin);
        last = instance.skin;
        assert_eq!(atlas, game.world().color_atlas.rgba.as_ptr());
        assert_eq!(surfaces, game.world().surfaces.len());
    }
    times.sort_unstable();
    eprintln!("resident CPU spawn median {:?}, max {:?} in 11 instances", times[5], times[10]);
    Ok(())
}

#[test]
#[ignore = "requires the LFS soldier, maps and linked assets"]
fn native_viewer_load() -> Result<(), String> {
    let mut editor = Editor::new();
    editor.set_viewer_gpu(true);
    editor.set_mesh_checks(genos_scene_program::mesh_gpu_checks);
    editor.set_mesh_source(genos_editor_dock::MeshSource {
        revision: genos_scene_program::mesh_gpu_revision,
        snapshot: genos_scene_program::mesh_gpu_snapshot,
        ..MESH_SOURCE
    });
    for pass in 1..=2 {
        let start = Instant::now();
        let name = genos_scene_program::mesh_view_open_file(SOLDIER)?;
        eprintln!("viewer {pass} read {:?}", start.elapsed());
        editor.open_viewer(&name)?;
        eprintln!("viewer {pass} snapshot {:?}", start.elapsed());
        let viewer = super::ViewerWorld::prepare(&editor.viewer_state().ok_or("missing viewer")?);
        eprintln!("viewer {pass} CPU world {:?}", start.elapsed());
        if pass == 1 {
            continue;
        }
        let mut game = NativeScene::new(empty_studio_world());
        let path = Path::new(SOLDIER);
        game.preload(path)?;
        let spawn = game.spawn(path, Transform::IDENTITY)?;
        let (preview, runtime) = (viewer.world(), game.world());
        assert_eq!(preview.color_atlas.key, runtime.color_atlas.key);
        assert_eq!(preview.normal_atlas.key, runtime.normal_atlas.key);
        assert_eq!(preview.surfaces.len(), runtime.surfaces.len());
        assert_eq!(preview.objects.len() - 1, spawn.objects.len());
        for (shown, spawned) in preview.objects[1..].iter().zip(&runtime.objects[spawn.objects]) {
            match (&shown.kind, &spawned.kind) {
                (
                    DrawKind::Mesh {
                        vertices,
                        normals,
                        texcoords,
                        surface,
                        colors,
                        ..
                    },
                    DrawKind::Mesh {
                        vertices: points,
                        normals: directions,
                        texcoords: uvs,
                        surface: material,
                        colors: tints,
                        ..
                    },
                ) => {
                    assert!(vertices == points && normals == directions && texcoords == uvs && surface == material && colors == tints);
                }
                (
                    DrawKind::SkinnedMesh {
                        vertices,
                        normals,
                        texcoords,
                        surface,
                        joints,
                        weights,
                        ..
                    },
                    DrawKind::SkinnedMesh {
                        vertices: points,
                        normals: directions,
                        texcoords: uvs,
                        surface: material,
                        joints: indices,
                        weights: influences,
                        ..
                    },
                ) => {
                    assert!(
                        vertices == points
                            && normals == directions
                            && texcoords == uvs
                            && surface == material
                            && joints == indices
                            && weights == influences
                    );
                }
                _ => return Err("different editor and game geometry".into()),
            }
        }
    }
    Ok(())
}
