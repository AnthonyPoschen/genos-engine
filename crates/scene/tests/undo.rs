//! One-field undo. The ring stores bits, and a dead generation writes nothing.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_math::Quat;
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
fn undo_restores_one_field() {
    let mut scene = room();
    let handle = scene.solid_handle(0).expect("solid");
    let original = scene.solid(0).position.x.to_bits();
    assert_eq!(original, 1.0_f32.to_bits());
    assert!(scene.set_field(handle, "x", "4").expect("set"));
    assert_eq!(scene.solid(0).position.x.to_bits(), 4.0_f32.to_bits());
    assert_eq!(scene.full_compares, 0);
    assert_eq!(scene.undo_len(), 1);
    assert_eq!(scene.redo_len(), 0);
    scene.undo().expect("undo");
    assert_eq!(scene.solid(0).position.x.to_bits(), original);
    assert_eq!(scene.undo_len(), 0);
    assert_eq!(scene.redo_len(), 1);
    assert_eq!(scene.full_compares, 0);
    scene.redo().expect("redo");
    assert_eq!(scene.solid(0).position.x.to_bits(), 4.0_f32.to_bits());
    assert_eq!(scene.get_field(handle, "x").expect("field"), "4");
}

#[test]
fn stale_handle_writes_nothing() {
    let mut scene = room();
    let handle = scene.solid_handle(0).expect("solid");
    scene.remove_solid(0);
    assert_eq!(scene.solid_len(), 0);
    assert_eq!(scene.set_field(handle, "x", "9"), Err(EditError::Stale));
    assert_eq!(scene.undo_len(), 0);
    assert_eq!(scene.full_compares, 0);
    let stale =
        SceneHandle::new(handle.index(), handle.generation().wrapping_add(1)).expect("generation");
    assert_eq!(scene.set_field(stale, "x", "9"), Err(EditError::Stale));
    assert_eq!(scene.solid_len(), 0);
}

#[test]
fn undo_restores_the_local_transform() {
    let mut scene = room();
    let handle = scene.solid_handle(0).expect("solid");
    let before = scene.local_transform(handle);
    let rotation = Quat::from_axis_angle(Vec3::Y, 0.5);
    let rotation_text = format!(
        "{} {} {} {}",
        rotation.x, rotation.y, rotation.z, rotation.w
    );
    assert!(scene.set_field(handle, "rotation", &rotation_text).expect("rotation"));
    assert!(scene.set_field(handle, "scale", "2 3 4").expect("scale"));
    let edited = scene.local_transform(handle);
    assert_eq!(edited.scale.x.to_bits(), 2.0_f32.to_bits());
    assert_eq!(edited.scale.y.to_bits(), 3.0_f32.to_bits());
    assert_eq!(edited.scale.z.to_bits(), 4.0_f32.to_bits());
    scene.undo().expect("scale");
    scene.undo().expect("rotation");
    let restored = scene.local_transform(handle);
    assert_eq!(restored.translation.x.to_bits(), before.translation.x.to_bits());
    assert_eq!(restored.translation.y.to_bits(), before.translation.y.to_bits());
    assert_eq!(restored.translation.z.to_bits(), before.translation.z.to_bits());
    assert_eq!(restored.rotation.x.to_bits(), before.rotation.x.to_bits());
    assert_eq!(restored.rotation.y.to_bits(), before.rotation.y.to_bits());
    assert_eq!(restored.rotation.z.to_bits(), before.rotation.z.to_bits());
    assert_eq!(restored.rotation.w.to_bits(), before.rotation.w.to_bits());
    assert_eq!(restored.scale.x.to_bits(), before.scale.x.to_bits());
    assert_eq!(restored.scale.y.to_bits(), before.scale.y.to_bits());
    assert_eq!(restored.scale.z.to_bits(), before.scale.z.to_bits());
    assert_eq!(scene.full_compares, 0);
}

#[test]
fn undo_of_a_removed_object_writes_nothing() {
    let mut scene = room();
    let handle = scene.solid_handle(0).expect("solid");
    assert!(scene.set_field(handle, "x", "4").expect("set"));
    scene.remove_solid(0);
    assert_eq!(scene.undo(), Err(EditError::Stale));
    assert_eq!(scene.undo_len(), 1);
    assert_eq!(scene.redo_len(), 0);
    assert_eq!(scene.full_compares, 0);
}
