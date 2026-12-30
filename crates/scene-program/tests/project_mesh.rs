#![cfg(feature = "mesh")]
#![expect(clippy::expect_used, reason = "tests fail by panicking")]

#[path = "../../../tests/scratch.rs"]
mod scratch;

use std::{collections::BTreeMap, fs, path::PathBuf};

use genos_assets::AssetRef;
use genos_docstore::Editable;
use genos_meshkernel::{primitives, surface::Projection, Mesh};
use genos_render::{DrawKind, World};
use genos_scene::{Floor, Scene, Vec3};
use genos_scene_program::native_mesh::AnimatedMesh;
use genos_scene_program::{mesh_gpu_snapshot, mesh_view_open_file, mesh_view_pose};

fn linked_box() -> (PathBuf, Mesh) {
    let root = scratch::unique_temp_dir();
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
    (assets.join("models/box.gmesh"), mesh)
}

#[test]
fn project_mesh_plays_linked_clips_and_animator_with_its_texture() {
    let (file, mesh) = linked_box();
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
}

#[test]
fn load_wearing_applies_a_shape_only_slot_to_the_draw_and_binds_its_socket() -> Result<(), String> {
    let (file, mut mesh) = linked_box();
    let id = mesh
        .model
        .vertices
        .iter()
        .find(|(_, v)| v[1] > 0.0)
        .expect("top corner")
        .0;
    let lift = format!(
        r#"{{"command":"add_corrective_shape","name":"lift","driver":"slots","deltas":{{"{id}":[0,0.25,0]}}}}"#
    );
    mesh.run(&genos_json::parse(&lift)?)?;
    mesh.run(&genos_json::parse(
        r#"{"command":"set_slot","name":"cover","order":1,"optional":true,
        "options":[{"name":"raised","parts":[],"shapes":{"lift":1},
        "sockets":[{"name":"top","bone":"root","position":[0,0.75,0]}]},
        {"name":"broken","parts":[],"clip_sets":["assets/missing.clips"]}]}"#,
    )?)?;
    mesh.save_file(&file)?;

    let wearing = |slot: &str, option: &str| {
        AnimatedMesh::load_wearing(&file, &BTreeMap::from([(slot.into(), option.into())]))
    };
    assert!(wearing("cover", "broken").is_err_and(|why| why.contains("missing.clips")));
    assert!(wearing("cover", "unknown").is_err());
    assert!(wearing("unknown", "raised").is_err());
    for (loaded, raised) in [
        (wearing("cover", "raised")?, true),
        (wearing("cover", "none")?, false),
        (AnimatedMesh::load(&file)?, false),
    ] {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 1.0,
            half_z: 1.0,
            color: [0.5; 3],
        }));
        let expected = if raised { 0.75 } else { 0.5 };
        let rest_high = loaded
            .rest_positions()
            .iter()
            .map(|v| v[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!((rest_high - expected).abs() < 1e-6);
        let mut actor = loaded.attach(&mut world)?;
        assert_eq!(actor.animator_mut().socket("top").is_some(), raised);
        let draw = world.objects.last().expect("draw");
        let DrawKind::SkinnedMesh { vertices, .. } = &draw.kind else {
            return Err("the linked box lost its GPU skin".into());
        };
        let high = vertices
            .iter()
            .map(|v| v[1])
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            (high - expected).abs() < 1e-6,
            "draw reaches {high}, expected {expected}"
        );
    }
    Ok(())
}

#[test]
fn duplicates_share_materials_and_move_independently() -> Result<(), String> {
    use genos_scene_program::native_mesh::Transform;

    let (file, mesh) = linked_box();
    mesh.save_file(&file)?;
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 1.0,
        half_z: 1.0,
        color: [0.5; 3],
    }));
    let base = world.objects.len();
    let mut original = AnimatedMesh::load(&file)?.attach(&mut world)?;
    original.update(&mut world, 0.0, Transform::IDENTITY, true)?;
    let first_copy = world.objects.len();
    let surfaces = world.surfaces.len();
    let atlas = world.color_atlas.rgba.len();
    let first_pose = world.skins[0].clone();
    let mut copy = original.duplicate(&mut world)?;
    for (a, b) in world.objects[base..first_copy]
        .iter()
        .zip(&world.objects[first_copy..])
    {
        let DrawKind::SkinnedMesh {
            vertices: source, ..
        } = &a.kind
        else {
            return Err("expected original skinned draw".into());
        };
        let DrawKind::SkinnedMesh {
            vertices: shared, ..
        } = &b.kind
        else {
            return Err("expected duplicate skinned draw".into());
        };
        assert!(std::sync::Arc::ptr_eq(source, shared));
    }
    assert_eq!(world.surfaces.len(), surfaces);
    assert_eq!(world.color_atlas.rgba.len(), atlas);
    assert!(world.objects[first_copy..].iter().all(|o| o.hidden));
    let moved = Transform {
        translation: [3.0, 0.0, 0.0],
        ..Transform::IDENTITY
    };
    copy.update(&mut world, 0.5, moved, true)?;
    assert_eq!(world.skins[0], first_pose);
    assert_ne!(world.skins[1], first_pose);
    assert!(world.objects[base..first_copy]
        .iter()
        .all(|o| !o.hidden && o.bounds.center[0] < 1.0));
    assert!(world.objects[first_copy..]
        .iter()
        .all(|o| !o.hidden && o.bounds.center[0] > 2.0));
    copy.remove(&mut world);
    assert_eq!(world.objects.len(), first_copy);
    assert_eq!(world.surfaces.len(), surfaces);
    original.update(&mut world, 0.5, Transform::IDENTITY, true)?;
    original.remove(&mut world);
    assert_eq!(world.objects.len(), base);
    assert_eq!(world.skins.len(), 0);
    Ok(())
}

#[test]
fn weighted_ik_reaches_the_palette_without_accumulating_between_ticks() -> Result<(), String> {
    use genos_scene_program::native_mesh::Transform;

    let (file, mesh) = linked_box();
    mesh.save_file(&file)?;
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 1.0,
        half_z: 1.0,
        color: [0.5; 3],
    }));
    let mut actor = AnimatedMesh::load(&file)?.attach(&mut world)?;
    let original = world.skins[0].clone();
    let mut frames = Vec::new();
    for _ in 0..2 {
        actor.update_with_pose(&mut world, 0.0, Transform::IDENTITY, true, |animator| {
            let (skeleton, pose) = animator.pose_mut().expect("bound rig");
            genos_scene::ik::turn_end(
                skeleton,
                pose,
                0,
                genos_math::Quat::new(1.0, 0.0, 0.0, 0.0),
                0.5,
                &mut frames,
            );
        })?;
        let quarter_turn = std::f32::consts::FRAC_1_SQRT_2;
        assert!((world.skins[0][0].real[0].abs() - quarter_turn).abs() < 1e-5);
    }
    actor.update(&mut world, 0.0, Transform::IDENTITY, true)?;
    assert_eq!(world.skins[0], original);
    Ok(())
}

#[test]
fn sampling_on_workers_matches_the_individual_layer_updates() -> Result<(), String> {
    use genos_scene_program::native_mesh::{AnimatedInstance, Transform};

    let (file, mesh) = linked_box();
    mesh.save_file(&file)?;
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 1.0,
        half_z: 1.0,
        color: [0.5; 3],
    }));
    let original = AnimatedMesh::load(&file)?.attach(&mut world)?;
    let mut worker = [
        original.duplicate(&mut world)?,
        original.duplicate(&mut world)?,
    ];
    let mut direct = [
        original.duplicate(&mut world)?,
        original.duplicate(&mut world)?,
    ];
    let adjust = |index: usize, animator: &mut genos_scene::animator::Animator| {
        let (_, pose) = animator.pose_mut().expect("bound skeleton");
        pose[0].translation.x += if index == 0 { 0.2 } else { -0.1 };
    };
    for elapsed in [0.05, 0.0, 0.02, 0.2] {
        let before = world.skins.clone();
        std::thread::scope(|scope| {
            scope
                .spawn(|| AnimatedInstance::sample_group(&mut worker, elapsed, adjust))
                .join()
                .expect("worker")
        })?;
        assert_eq!(world.skins, before);
        for (index, layer) in direct.iter_mut().rev().enumerate() {
            layer.update_with_pose(&mut world, elapsed, Transform::IDENTITY, true, |a| {
                adjust(index, a);
            })?;
        }
        AnimatedInstance::present_group(&mut worker, &mut world, Transform::IDENTITY, true)?;
        assert_ne!(world.skins[1], world.skins[2]);
        assert_eq!(world.skins[1..3], world.skins[3..5]);
        AnimatedInstance::present_group(&mut worker, &mut world, Transform::IDENTITY, false)?;
        assert_eq!(world.skins[1..3], world.skins[3..5]);
    }
    for layer in direct.into_iter().rev().chain(worker.into_iter().rev()) {
        layer.remove(&mut world);
    }
    original.remove(&mut world);
    assert_eq!(world.skins.len(), 0);
    Ok(())
}

#[test]
fn gpu_copies_share_offsets_but_choose_detail_independently() -> Result<(), String> {
    use genos_scene_program::native_mesh::Transform;
    use std::sync::Arc;

    let (file, mut mesh) = linked_box();
    let deltas = mesh
        .model
        .vertices
        .keys()
        .map(|id| format!(r#""{id}":[0.0,0.25,0.0]"#))
        .collect::<Vec<_>>()
        .join(",");
    mesh.run(&genos_json::parse(&format!(
        r#"{{"command":"add_corrective_shape","name":"tip","bone":"root","axis":"z","trigger_deg":90,"falloff_deg":45,"deltas":{{{deltas}}}}}"#
    ))?)?;
    mesh.save_file(&file)?;
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 1.0,
        half_z: 1.0,
        color: [0.5; 3],
    }));
    let original = AnimatedMesh::load(&file)?.attach_gpu(&mut world)?;
    let mut copy = original.duplicate(&mut world)?;
    assert_eq!(original.objects().end, copy.objects().start);
    assert!(Arc::ptr_eq(&world.correctives[&0], &world.correctives[&1]));
    // All eight vertices share one driver. A copy only adds one bone and one driver.
    assert_eq!(world.skins[0].len(), 2);
    assert_eq!(world.skins[0][1].dual, [0.0; 4]);
    copy.set_correctives_enabled(false);
    copy.update(&mut world, 0.0, Transform::IDENTITY, true)?;
    assert_eq!(world.skins[1].len(), 1);
    assert_eq!(world.skins[0].len(), 2);
    copy.set_correctives_enabled(true);
    copy.update(&mut world, 0.0, Transform::IDENTITY, true)?;
    assert_eq!(world.skins[1], world.skins[0]);
    let mut frames = Vec::new();
    copy.update_with_pose(&mut world, 0.0, Transform::IDENTITY, true, |animator| {
        let (skeleton, pose) = animator.pose_mut().expect("bound rig");
        genos_scene::ik::turn_end(
            skeleton,
            pose,
            0,
            genos_math::Quat::new(0.0, 0.0, 1.0, 0.0),
            0.5,
            &mut frames,
        );
    })?;
    assert!((world.skins[1][1].dual[0] - 1.0).abs() < 1e-5);
    assert_eq!(world.skins[0][1].dual, [0.0; 4]);
    copy.remove(&mut world);
    assert_eq!(world.correctives.len(), 1);
    original.remove(&mut world);
    assert!(world.correctives.is_empty());
    let cpu = AnimatedMesh::load(&file)?.attach(&mut world)?;
    assert!(world.correctives.is_empty());
    assert_eq!(world.skins[0].len(), 9);
    cpu.remove(&mut world);
    Ok(())
}

#[test]
fn one_body_pose_drives_clothing_after_an_independent_attachment() -> Result<(), String> {
    use genos_scene_program::native_mesh::{AnimatedInstance, Transform};

    let (file, mut mesh) = linked_box();
    let mut body_mesh = mesh.clone();
    body_mesh.add_bone("attachment", Some("root"), [0.0, 1.0, 0.0], Some([0.0, 2.0, 0.0]))?;
    body_mesh.save_file(&file)?;
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 1.0,
        half_z: 1.0,
        color: [0.5; 3],
    }));
    let body = AnimatedMesh::load(&file)?.attach_gpu(&mut world)?;
    let id = mesh.model.vertices.keys().next().expect("corner");
    mesh.run(&genos_json::parse(&format!(
        r#"{{"command":"add_corrective_shape","name":"bend","bone":"root","axis":"z","trigger_deg":90,"falloff_deg":45,"deltas":{{"{id}":[0.0,0.25,0.0]}}}}"#
    ))?)?;
    mesh.save_file(&file)?;
    let shirt = AnimatedMesh::load(&file)?.attach_gpu(&mut world)?;
    let attachment = body.duplicate(&mut world)?;
    let mut layers = [body, shirt, attachment];
    assert_eq!(AnimatedInstance::share_skeleton(&mut layers[..2]), 1);
    let mut reference = AnimatedMesh::load(&file)?.attach_gpu(&mut world)?;
    let adjust = |animator: &mut genos_scene::animator::Animator| {
        let (_, pose) = animator.pose_mut().expect("rig");
        pose[0].translation.x += 0.3;
    };
    for seconds in [0.1, 0.0, 0.5, 0.05] {
        let mut calls = Vec::new();
        AnimatedInstance::update_group(
            &mut layers,
            &mut world,
            seconds,
            Transform::IDENTITY,
            true,
            |index, a| {
                calls.push(index);
                if index == 2 {
                    adjust(a);
                }
            },
        )?;
        assert_eq!(calls, [0, 2]);
        reference.update_with_pose(&mut world, seconds, Transform::IDENTITY, true, adjust)?;
        assert_ne!(world.skins[0], world.skins[2]);
        assert_eq!(world.skins[0].len(), 2);
        assert_eq!(world.skins[0][..1], world.skins[1][..1]);
        assert_eq!(world.skins[1].len(), 2);
        assert_eq!(world.skins[1], world.skins[3]);
        assert_eq!(
            layers[1].animator_mut().pose(),
            reference.animator_mut().pose()
        );
    }
    Ok(())
}

#[test]
fn texture_projection_follows_the_actor_across_copy_removal_and_slot_reuse() -> Result<(), String> {
    use genos_scene_program::native_mesh::{AnimatedInstance, Transform};

    let (file, mesh) = linked_box();
    mesh.save_file(&file)?;
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 1.0,
        half_z: 1.0,
        color: [0.5; 3],
    }));
    let base = world.objects.len();
    let body = AnimatedMesh::load(&file)?.attach_gpu(&mut world)?;
    let gear = body.duplicate(&mut world)?;
    let weapon = body.duplicate(&mut world)?;
    let mut original = [body, gear, weapon];
    assert_eq!(AnimatedInstance::share_skeleton(&mut original[..2]), 1);
    let show = |layers: &mut [AnimatedInstance], world: &mut World| {
        AnimatedInstance::present_group(layers, world, Transform::IDENTITY, true)
    };
    show(&mut original, &mut world)?;
    let second = world.objects.len();
    let mut copy = original
        .iter()
        .map(|l| l.duplicate(&mut world))
        .collect::<Result<Vec<_>, _>>()?;
    for i in second..world.objects.len() {
        assert_eq!(world.texture_group(i), i);
    }
    show(&mut copy, &mut world)?;
    show(&mut copy, &mut world)?;
    for i in 0..world.objects.len() {
        let expected = if i < base {
            i
        } else if i < second {
            base
        } else {
            second
        };
        assert_eq!(world.texture_group(i), expected);
    }
    assert!(world.set_texture_group(copy[0].objects(), world.objects.len()).is_err());
    // Reassigning a former leader cannot leave a chain of group references.
    world.set_texture_group(copy[0].objects(), base)?;
    assert_eq!(world.texture_group(second), base);
    for i in copy[1].objects().chain(copy[2].objects()) {
        assert_eq!(world.texture_group(i), i);
    }
    show(&mut copy, &mut world)?;
    for layer in copy.into_iter().rev() {
        layer.remove(&mut world);
    }
    let mut loose = original[0].duplicate(&mut world)?;
    let reused = original[0].duplicate(&mut world)?;
    assert_eq!(loose.objects().start, second);
    for i in reused.objects() {
        assert_eq!(world.texture_group(i), i);
    }
    // A standalone update detaches a member, even in a non-contiguous group.
    world.set_texture_group(loose.objects(), base)?;
    loose.update(&mut world, 0., Transform::IDENTITY, true)?;
    assert_eq!(world.texture_group(second), second);
    reused.remove(&mut world);
    loose.remove(&mut world);
    // A hidden leader left in an interior slot must release dependent draws.
    let [body, gear, weapon] = original;
    body.remove(&mut world);
    for i in gear.objects().chain(weapon.objects()) {
        assert_eq!(world.texture_group(i), i);
    }
    weapon.remove(&mut world);
    gear.remove(&mut world);
    Ok(())
}

#[test]
fn rigid_placement_moves_a_weighted_prop_and_releases_its_palette() -> Result<(), String> {
    use genos_scene_program::native_mesh::{StaticMesh, Transform};
    let (file, mesh) = linked_box();
    mesh.save_file(&file).expect("mesh");
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 10.,
        half_z: 10.,
        color: [0.; 3],
    }));
    let start = world.objects.len();
    let prop = StaticMesh::load(&file)?.attach(&mut world)?;
    let placement = Transform { translation: [3., 1., -7.], ..Transform::IDENTITY };
    prop.set_transform(&mut world, placement, true);
    let draw = &world.objects[start];
    assert!(!draw.hidden);
    let (DrawKind::SkinnedMesh { pose, .. } | DrawKind::Mesh { pose, .. }) = &draw.kind else {
        return Err("expected prop geometry".into());
    };
    assert_eq!(&pose[12..15], &[3., 1., -7.]);
    prop.remove(&mut world);
    assert_eq!(world.objects.len(), start);
    assert_eq!(world.skins.len(), 0);
    Ok(())
}

#[test]
fn prepared_layers_reuse_matching_tiles_and_release_the_changed_suffix() -> Result<(), String> {
    use genos_scene_program::native_mesh::PreparedAnimatedMesh;

    let (file, mut mesh) = linked_box();
    mesh.save_file(&file)?;
    let red = AnimatedMesh::load(&file)?;
    mesh.texture = Some("assets/green.png".into());
    let assets = file.parent().and_then(|p| p.parent()).expect("asset directory");
    fs::write(
        assets.join("green.png"),
        genos_debug::png::encode_png(2, 2, &[0, 255, 0, 255].repeat(4)),
    ).map_err(|e| e.to_string())?;
    let other = file.with_file_name("green.gmesh");
    mesh.save_file(&other)?;
    let green = AnimatedMesh::load(&other)?;
    let base = || {
        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 1.,
            half_z: 1.,
            color: [0.5; 3],
        }));
        world.add_color_surface(1, 1, vec![127; 4]).expect("background");
        world
    };
    let mut world = base();
    let start = world.objects.len();
    let key = world.color_atlas.key;
    let mut old = Vec::new();
    for second in [&green, &green, &red, &green, &red] {
        let mut direct = base();
        red.clone().attach_gpu(&mut direct)?;
        second.clone().attach_gpu(&mut direct)?;
        let layers = vec![red.clone().prepare_gpu()?, second.clone().prepare_gpu()?];
        old = PreparedAnimatedMesh::replace_gpu(layers, old, &mut world)?;
        assert_eq!(world.skins, direct.skins);
        assert_eq!(world.surfaces.len(), direct.surfaces.len());
        assert_eq!(world.objects.len(), direct.objects.len());
        assert_eq!(world.color_atlas.key, direct.color_atlas.key);
        for (a, b) in world.objects[start..].iter().zip(&direct.objects[start..]) {
            let binding = |kind: &DrawKind| {
                if let DrawKind::SkinnedMesh { skin, surface: Some(slot), .. } = kind {
                    Some((*skin, *slot))
                } else {
                    None
                }
            };
            assert!(binding(&a.kind).is_some());
            assert_eq!(binding(&a.kind), binding(&b.kind));
        }
    }
    for layer in old.into_iter().rev() {
        layer.remove(&mut world);
    }
    assert_eq!(world.objects.len(), start);
    assert!(world.skins.is_empty());
    assert_eq!(world.surfaces.len(), 1);
    assert_eq!(world.color_atlas.key, key);
    Ok(())
}
