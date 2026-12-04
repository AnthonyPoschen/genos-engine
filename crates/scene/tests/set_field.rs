//! One-field writes. A write reports whether the bits changed, and a dead generation writes nothing.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_scene::{EditError, Floor, Scene, SceneHandle, Shape, Solid, Vec3};

fn room() -> Scene {
    Scene::from_lists(
        Floor {
            position: Vec3::new(0.0, 0.0, 0.0),
            half_x: 4.0,
            half_z: 4.0,
            color: [1.0, 1.0, 1.0],
        },
        Vec::new(),
        vec![Solid {
            shape: Shape::Square,
            position: Vec3::new(1.0, 0.0, 0.0),
            size: 1.0,
            height: 2.0,
            color: [1.0, 1.0, 1.0],
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
        }],
        Vec::new(),
    )
}

#[test]
fn a_write_reports_whether_the_bits_changed_and_clones_nothing() {
    let mut scene = room();
    let handle = scene.solid_handle(0).expect("solid");
    assert_eq!(scene.solid(0).position.x.to_bits(), 1.0_f32.to_bits());
    assert!(scene.set_field(handle, "x", "4").expect("set"));
    assert_eq!(scene.solid(0).position.x.to_bits(), 4.0_f32.to_bits());
    assert_eq!(scene.get_field(handle, "x").expect("field"), "4");
    assert!(!scene.set_field(handle, "x", "4").expect("same bits"));
    assert_eq!(scene.full_compares, 0);
}

#[test]
fn stale_handle_writes_nothing() {
    let mut scene = room();
    let handle = scene.solid_handle(0).expect("solid");
    scene.remove_solid(0);
    assert_eq!(scene.solid_len(), 0);
    assert_eq!(scene.set_field(handle, "x", "9"), Err(EditError::Stale));
    assert_eq!(scene.full_compares, 0);
    let stale =
        SceneHandle::new(handle.index(), handle.generation().wrapping_add(1)).expect("generation");
    assert_eq!(scene.set_field(stale, "x", "9"), Err(EditError::Stale));
    assert_eq!(scene.solid_len(), 0);
}
