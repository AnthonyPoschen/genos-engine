//! Parent links. A root with zero Y keeps the picture's old vertical center.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_scene::{
    set_parent, update, Actions, Camera, Codimation, Easing, Floor, HierarchyError, Quat, Scene,
    Shape, Solid, Vec3,
};

fn solid_at(position: Vec3) -> Solid {
    Solid {
        shape: Shape::Square,
        position,
        size: 1.0,
        height: 2.0,
        color: [1.0, 1.0, 1.0],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    }
}

fn turn(scene: &mut Scene, index: usize, yaw: f32) {
    let handle = scene.solid_handle(index).expect("solid");
    scene
        .set_rotation(handle, Quat::from_axis_angle(Vec3::Y, yaw))
        .expect("turn");
}

fn room(solids: Vec<Solid>) -> Scene {
    Scene::from_lists(
        Floor {
            position: Vec3::new(0.0, 0.0, 0.0),
            half_x: 4.0,
            half_z: 4.0,
            color: [1.0, 1.0, 1.0],
        },
        Vec::new(),
        solids,
        Vec::new(),
    )
}

#[test]
fn child_follows_parent() {
    let mut scene = room(vec![
        solid_at(Vec3::new(1.0, 2.0, 3.0)),
        solid_at(Vec3::new(4.0, 0.0, 0.0)),
    ]);
    turn(&mut scene, 0, std::f32::consts::FRAC_PI_2);
    let parent = scene.solid_handle(0).expect("parent");
    let child = scene.solid_handle(1).expect("child");
    set_parent(&mut scene, child, parent).expect("link");

    let place = scene.world_point(child, scene.solid(1).position);
    // Yaw +90 about +Y sends local +X to -Z. Parent y is added.
    assert!((place.x - 1.0).abs() < 1.0e-5, "x {}", place.x);
    assert!((place.y - 2.0).abs() < 1.0e-5, "y {}", place.y);
    assert!((place.z - (3.0 - 4.0)).abs() < 1.0e-5, "z {}", place.z);
    let yaw = scene.world_yaw(child);
    assert!(
        (yaw - std::f32::consts::FRAC_PI_2).abs() < 1.0e-5,
        "yaw {yaw}"
    );

    // A root at y 0 still draws its center at half the height.
    let mut flat = room(vec![solid_at(Vec3::new(2.0, 0.0, -1.0))]);
    turn(&mut flat, 0, 0.4);
    let handle = flat.solid_handle(0).expect("flat");
    let center = flat.world_point(handle, Vec3::new(2.0, 1.0, -1.0));
    assert_eq!(center, Vec3::new(2.0, 1.0, -1.0));
}

#[test]
fn a_cycle_is_rejected() {
    let mut scene = room(vec![
        solid_at(Vec3::ZERO),
        solid_at(Vec3::new(1.0, 0.0, 0.0)),
    ]);
    let parent = scene.solid_handle(0).expect("parent");
    let child = scene.solid_handle(1).expect("child");
    set_parent(&mut scene, child, parent).expect("first link");
    let error = set_parent(&mut scene, parent, child).expect_err("cycle");
    assert_eq!(error, HierarchyError::Cycle);
    assert_eq!(scene.cycle_rejects, 1);
    assert_eq!(scene.object_world().stats().cycle_rejects, 1);
    let still = scene.object_world().get::<genos_scene::Parent>(child);
    assert_eq!(still.map(|link| link.of), Some(parent));
    assert!(scene
        .object_world()
        .get::<genos_scene::Parent>(parent)
        .is_none());
}

#[test]
fn codimate_handle_names_the_solid() {
    let scene = room(vec![solid_at(Vec3::ZERO)]);
    let handle = scene.solid_handle(0).expect("solid");
    let motion = Codimation::new(
        vec![Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)],
        Easing::Linear,
        1.0,
    )
    .expect("path");
    let mut camera = Camera::new(0.0, 0.0, 0.0);
    assert!(camera.codimate_handle(&scene, handle, motion.clone()));
    let stale = genos_ecs::SceneHandle::new(9, 1).expect("handle");
    assert!(!camera.codimate_handle(&scene, stale, motion));
}

#[test]
fn despawn_keeps_the_child_at_its_world_position() {
    let mut scene = room(vec![
        solid_at(Vec3::new(1.0, 2.0, 3.0)),
        solid_at(Vec3::new(4.0, 0.0, 0.0)),
    ]);
    turn(&mut scene, 0, std::f32::consts::FRAC_PI_2);
    let parent = scene.solid_handle(0).expect("parent");
    let child = scene.solid_handle(1).expect("child");
    set_parent(&mut scene, child, parent).expect("link");
    let before = scene.world_point(child, scene.solid(1).position);
    scene.remove_solid(0);
    let child = scene.solid_handle(0).expect("orphan");
    let after = scene.world_point(child, scene.solid(0).position);
    assert!(
        (after.x - before.x).abs() < 1.0e-5 && (after.y - before.y).abs() < 1.0e-5,
        "world x y moved from {before:?} to {after:?}"
    );
    assert!(
        (after.z - before.z).abs() < 1.0e-5,
        "world z moved from {before:?} to {after:?}"
    );
    assert!(scene
        .object_world()
        .get::<genos_scene::Parent>(child)
        .is_none());
    assert!(
        (scene.local_yaw(child) - std::f32::consts::FRAC_PI_2).abs() < 1.0e-4,
        "baked yaw {}",
        scene.local_yaw(child)
    );
}

#[test]
fn a_codimated_child_stays_under_a_turned_parent() {
    let mut scene = room(vec![
        solid_at(Vec3::new(10.0, 0.0, 0.0)),
        solid_at(Vec3::new(4.0, 0.0, 0.0)),
    ]);
    turn(&mut scene, 0, std::f32::consts::FRAC_PI_2);
    let parent = scene.solid_handle(0).expect("parent");
    let child = scene.solid_handle(1).expect("child");
    set_parent(&mut scene, child, parent).expect("link");
    let before = scene.world_point(child, scene.solid(1).position);
    let motion = Codimation::new(
        vec![Vec3::new(4.0, 0.0, 0.0), Vec3::new(4.0, 0.0, 0.0)],
        Easing::Linear,
        1.0,
    )
    .expect("path");
    let mut camera = Camera::new(0.0, 2.0, 8.0);
    camera.attach_scene(&scene);
    assert!(camera.codimate(&scene, 1, motion));
    for _ in 0..30 {
        update(&mut camera, &mut scene, &Actions::default(), 1.0 / 60.0);
    }
    let child = scene.solid_handle(1).expect("child");
    let after = scene.world_point(child, scene.solid(1).position);
    assert!(
        (after.x - before.x).abs() < 1.0e-3
            && (after.y - before.y).abs() < 1.0e-3
            && (after.z - before.z).abs() < 1.0e-3,
        "world moved from {before:?} to {after:?}"
    );
    let local = scene.solid(1).position;
    assert!(
        (local.x - 4.0).abs() < 1.0e-3 && local.y.abs() < 1.0e-3 && local.z.abs() < 1.0e-3,
        "local drifted to {local:?}"
    );
}

#[test]
fn a_stale_parent_writes_nothing() {
    let mut scene = room(vec![solid_at(Vec3::ZERO)]);
    let child = scene.solid_handle(0).expect("child");
    let missing = genos_ecs::SceneHandle::new(9, 1).expect("missing");
    let error = set_parent(&mut scene, child, missing).expect_err("stale");
    assert_eq!(error, HierarchyError::Stale);
    assert!(scene
        .object_world()
        .get::<genos_scene::Parent>(child)
        .is_none());
    assert_eq!(scene.object_world().stats().stale_rejects, 1);
    assert_eq!(scene.cycle_rejects, 0);
}

#[test]
fn random_parent_links_stay_a_forest() {
    let solids: Vec<_> = (0..8).map(|_| solid_at(Vec3::ZERO)).collect();
    let mut scene = room(solids);
    let handles: Vec<_> = (0..8)
        .map(|index| scene.solid_handle(index).expect("solid"))
        .collect();
    let mut state = 0xC0FF_EE00_u64;
    let mut rejects = 0u32;
    for _ in 0..200 {
        let child = handles[pick(&mut state, handles.len())];
        let parent = handles[pick(&mut state, handles.len())];
        let error = set_parent(&mut scene, child, parent);
        assert_ne!(error, Err(HierarchyError::Stale), "live handles were stale");
        if error == Err(HierarchyError::Cycle) {
            rejects += 1;
        }
        assert!(!parent_cycle(&scene, &handles));
        scene.object_world().audit().expect("audit");
    }
    assert_eq!(scene.cycle_rejects, rejects);
    assert_eq!(scene.object_world().stats().cycle_rejects, rejects);
    assert!(rejects > 0);
}

fn parent_cycle(scene: &Scene, handles: &[genos_ecs::SceneHandle]) -> bool {
    for start in handles {
        let mut cursor = *start;
        let mut seen = Vec::new();
        for _ in 0..=handles.len() {
            if seen.contains(&cursor) {
                return true;
            }
            seen.push(cursor);
            match scene.object_world().get::<genos_scene::Parent>(cursor) {
                Some(link) => cursor = link.of,
                None => break,
            }
        }
    }
    false
}

fn pick(state: &mut u64, len: usize) -> usize {
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1);
    // The low bits of this generator are a short cycle. The high bits are not.
    let mixed = *state >> 33;
    let width = u64::try_from(len).unwrap_or(1).max(1);
    usize::try_from(mixed % width).unwrap_or(0)
}
