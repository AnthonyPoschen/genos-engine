//! Live scripts address a handle. Replay does not run them.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_physics::{step, World};
use genos_scene::{eval, set_parent, Floor, HierarchyError, Scene, Shape, Solid, Vec3};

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

fn room() -> Scene {
    Scene::from_lists(
        Floor {
            position: Vec3::ZERO,
            half_x: 4.0,
            half_z: 4.0,
            color: [1.0, 1.0, 1.0],
        },
        Vec::new(),
        vec![solid_at(Vec3::new(1.0, 0.0, 0.0)), solid_at(Vec3::new(2.0, 0.0, 0.0))],
        Vec::new(),
    )
}

#[test]
fn set_handle_emits_a_change_record() {
    let mut scene = room();
    let handle = scene.solid_handle(0).expect("solid");
    let cursor = scene.object_world().clock();
    let source = format!(
        "set({}, {}, \"x\", 4);",
        handle.index(),
        handle.generation()
    );
    eval(&mut scene, &source).expect("set");
    let deltas = scene.object_world().changes_since(cursor);
    assert_eq!(deltas.len(), 2);
    assert!(deltas.iter().any(|delta| delta.component == "solid" && delta.handle == handle));
    assert!(deltas.iter().any(|delta| delta.component == "transform" && delta.handle == handle));
    assert_eq!(scene.solid(0).position.x.to_bits(), 4.0_f32.to_bits());
    assert_eq!(scene.rhai_calls, 1);
    assert_eq!(scene.full_compares, 0);
    let read = format!("get({}, {}, \"x\")", handle.index(), handle.generation());
    eval(&mut scene, &read).expect("get");
    assert_eq!(scene.get_field(handle, "x").expect("field"), "4");
    assert_eq!(scene.rhai_calls, 2);
}

#[test]
fn replay_does_not_run_rhai() {
    let mut scene = room();
    let handle = scene.solid_handle(0).expect("solid");
    assert_eq!(scene.rhai_calls, 0);
    let mut world = World::new(Vec3::ZERO);
    step(&mut world, 1.0 / 60.0);
    let floor = scene.floor_handle();
    let _ = set_parent(&mut scene, handle, floor);
    assert_eq!(scene.rhai_calls, 0);
    let source = format!(
        "set({}, {}, \"x\", 9);",
        handle.index(),
        handle.generation().wrapping_add(1)
    );
    let error = eval(&mut scene, &source).expect_err("stale");
    assert!(error.contains("stale"), "{error}");
    assert_eq!(scene.solid(0).position.x.to_bits(), 1.0_f32.to_bits());
    assert_eq!(scene.rhai_calls, 1);
    assert_eq!(scene.undo_len(), 0);
}

#[test]
fn parent_rejects_a_cycle() {
    let mut scene = room();
    let child = scene.solid_handle(0).expect("child");
    let parent = scene.solid_handle(1).expect("parent");
    let source = format!(
        "parent({}, {}, {}, {});",
        child.index(),
        child.generation(),
        parent.index(),
        parent.generation()
    );
    eval(&mut scene, &source).expect("link");
    let back = format!(
        "parent({}, {}, {}, {});",
        parent.index(),
        parent.generation(),
        child.index(),
        child.generation()
    );
    let error = eval(&mut scene, &back).expect_err("cycle");
    assert!(error.contains("cycle"), "{error}");
    assert_eq!(
        set_parent(&mut scene, parent, child),
        Err(HierarchyError::Cycle)
    );
}
