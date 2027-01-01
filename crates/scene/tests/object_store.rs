//! Live rows in the scene store.
//!
//! A script load is the world. A move writes that row. A menu edit is not a row.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_ecs::StoreError;
use genos_scene::load_str;

const ROOM: &str = r#"
floor(0, 0, 4, 4);
wall(0, 2, 4, 0.2, 2);
wall(0, -2, 4, 0.2, 2);
solid("square", 1, 1, 0.5, 1, 0, 0);
solid("square", -1, 1, 0.5, 0, 1, 0);
solid("circle", 0, -1, 0.4, 0, 0, 1);
light(0, 2, 0, 1, 1, 1);
"#;

fn handles(scene: &genos_scene::Scene) -> Vec<genos_ecs::SceneHandle> {
    let mut out = vec![scene.floor_handle()];
    for index in 0..scene.wall_len() {
        out.push(scene.wall_handle(index).expect("wall"));
    }
    for index in 0..scene.solid_len() {
        out.push(scene.solid_handle(index).expect("solid"));
    }
    for index in 0..scene.light_len() {
        out.push(scene.light_handle(index).expect("light"));
    }
    out
}

#[test]
fn a_script_load_repeats_the_same_handles() {
    let first = load_str(ROOM).expect("script");
    let second = load_str(ROOM).expect("script");
    let left = handles(&first);
    let right = handles(&second);
    assert_eq!(left, right);
    assert_eq!(left.len(), 7);
    assert_eq!(first.object_world().stats().alive, 7);
}

#[test]
fn a_moved_solid_emits_geometry_and_transform() {
    let mut scene = load_str(ROOM).expect("script");
    let solid = scene.solid_handle(0).expect("solid");
    let cursor = scene.object_world().clock();
    scene.move_object(solid, 3.0, 0.0, 1.0).expect("move");
    let deltas = scene.object_world().changes_since(cursor);
    assert_eq!(deltas.len(), 2);
    assert!(deltas
        .iter()
        .any(|delta| delta.component == "solid" && delta.handle == solid));
    assert!(deltas
        .iter()
        .any(|delta| delta.component == "transform" && delta.handle == solid));
    assert_eq!(
        scene
            .object_world()
            .changes_since(scene.object_world().clock())
            .len(),
        0
    );
}

#[test]
fn an_unchanged_move_emits_nothing_and_the_draw_list_stays() {
    let mut scene = load_str(ROOM).expect("script");
    let before = handles(&scene);
    let solid = scene.solid_handle(0).expect("solid");
    let row = scene.solid(0).clone();
    let cursor = scene.object_world().clock();
    scene
        .move_object(solid, row.position.x, row.position.y, row.position.z)
        .expect("same");
    assert_eq!(scene.object_world().changes_since(cursor).len(), 0);
    scene.move_object(solid, 3.0, 0.0, 1.0).expect("move");
    assert_eq!(scene.solid(0).position.x.to_bits(), 3.0_f32.to_bits());
    assert_eq!(handles(&scene), before);
}

#[test]
fn a_menu_edit_emits_none() {
    let mut scene = load_str(ROOM).expect("script");
    let cursor = scene.object_world().clock();
    let visible = scene.menu.visible;
    let text = if visible { "hidden" } else { "shown" };
    scene.menu.set_key("visible", text).expect("menu");
    assert_eq!(scene.object_world().changes_since(cursor).len(), 0);
}

#[test]
fn a_stale_move_is_counted_and_writes_nothing() {
    let mut scene = load_str(ROOM).expect("script");
    let handle = scene.solid_handle(0).expect("solid");
    let before = scene.object_world().stats().stale_rejects;
    let _removed = scene.remove_solid(0);
    let err = scene.move_object(handle, 0.0, 0.0, 0.0);
    assert_eq!(err, Err(StoreError::Stale));
    assert_eq!(scene.object_world().stats().stale_rejects, before + 1);
    assert!(scene
        .object_world()
        .get::<genos_scene::Solid>(handle)
        .is_none());
}

#[test]
fn scene_copies_detect_independent_edits_and_agree_after_matching_edits() {
    let original = load_str(ROOM).expect("script");
    let solid = original.solid_handle(0).expect("solid");
    let mut left = original.clone();
    let mut right = original.clone();
    left.move_object(solid, 3.0, 0.0, 1.0).expect("move");
    right.move_object(solid, 4.0, 0.0, 1.0).expect("move");
    assert_ne!(left, original);
    assert_ne!(left, right);
    right.move_object(solid, 3.0, 0.0, 1.0).expect("move");
    assert_eq!(left, right);

    let mut settings = original.clone();
    settings.floor.half_x += 1.0;
    assert_ne!(settings, original);
}

#[test]
fn a_light_edit_and_removal_leave_other_snapshots_intact() {
    let mut live = load_str(ROOM).expect("script");
    let before = live.clone();
    let handle = before.light_handle(0).expect("light");
    live.light_mut(0).color = [0.25, 0.5, 0.75];
    let mut edited = live.clone();
    edited.remove_light(0);
    assert_eq!(before.light(0).color.map(f32::to_bits), [1_f32.to_bits(); 3]);
    assert_eq!(live.light(0).color.map(f32::to_bits), [0.25, 0.5, 0.75].map(f32::to_bits));
    assert!(live.object_world().alive(handle));
    assert!(!edited.object_world().alive(handle));
    assert_eq!(edited.light_len(), 0);
}
