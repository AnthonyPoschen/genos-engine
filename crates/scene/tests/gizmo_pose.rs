//! A gizmo drag written back through the scene transform API.
//!
//! Translation goes through `Scene::move_object`. Rotation goes through
//! `set_rotation` and is read back with `local_yaw` and `world_yaw`. Scale
//! goes through `set_scale` and stays on the local transform. The gizmo crate
//! is a dev-dependency: the scene does not depend on the editor.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_gizmo::{front_picture, scene_pose_write, Mode, Picture, Session, Subject};
use genos_math::Quat;
use genos_scene::{load_str, world_yaw, LocalTransform, Vec3};

const ROOM: &str = r#"
floor(0, 0, 4, 4);
wall(0, 2, 4, 0.2, 2);
wall(0, -2, 4, 0.2, 2);
solid("square", 1, 1, 0.5, 1, 0, 0);
solid("square", -1, 1, 0.5, 0, 1, 0);
solid("circle", 0, -1, 0.4, 0, 0, 1);
light(0, 2, 0, 1, 1, 1);
"#;

#[test]
fn a_pose_drag_writes_the_placed_solid_and_undo_restores_it() {
    let mut scene = load_str(ROOM).expect("script");
    let handle = scene.solid_handle(0).expect("solid");
    let before = scene.solid(0).clone();
    let yaw = scene.local_yaw(handle);

    let mut session = Session::standard();
    session.set_picture(front_picture(200.0, 100.0));
    session.replace(vec![Subject::pose(
        handle.index(),
        handle.generation(),
        before.position,
        yaw,
    )]);
    let grab = session.grab(handle.index(), "translate.x").expect("grab");
    let from = session.picture().project(grab).expect("from");
    let to = session.picture().project(grab + Vec3::X).expect("to");
    let report = session
        .drive(handle.index(), "translate.x", from, to)
        .expect("drive");
    let write = scene_pose_write(report.translation, report.rotation, report.scale);
    scene
        .move_object(
            handle,
            write.translation.x,
            write.translation.y,
            write.translation.z,
        )
        .expect("move");

    let stored = scene.local_transform(handle);
    assert!((stored.translation.x - (before.position.x + 1.0)).abs() < 0.05);
    assert!((stored.translation.y - before.position.y).abs() < 1.0e-3);
    assert!((stored.translation.z - before.position.z).abs() < 1.0e-3);
    assert!((scene.solid(0).position.x - stored.translation.x).abs() < 1.0e-4);
    assert!((scene.local_yaw(handle) - yaw).abs() < 1.0e-3);
    assert!((world_yaw(&scene, handle) - yaw).abs() < 1.0e-3);

    session.undo().expect("undo");
    let restored = session
        .subject(handle.index())
        .expect("subject")
        .translation;
    scene
        .move_object(handle, restored.x, restored.y, restored.z)
        .expect("restore");
    let stored = scene.local_transform(handle);
    assert!((stored.translation.x - before.position.x).abs() < 1.0e-3);
    assert!((stored.translation.y - before.position.y).abs() < 1.0e-3);
    assert!((stored.translation.z - before.position.z).abs() < 1.0e-3);
}

#[test]
fn a_ring_drag_writes_scene_yaw() {
    let mut scene = load_str(ROOM).expect("script");
    let handle = scene.solid_handle(0).expect("solid");
    let before = scene.solid(0).clone();
    let mut session = Session::standard();
    session.set_mode(Mode::Rotate);
    let eye = before.position + Vec3::new(0.2, 8.0, 0.2);
    session.set_picture(Picture::looking(
        eye,
        before.position - eye,
        200.0,
        100.0,
        1.0,
        0.0,
    ));
    session.replace(vec![Subject::pose(
        handle.index(),
        handle.generation(),
        before.position,
        scene.local_yaw(handle),
    )]);
    let grab = session.grab(handle.index(), "rotate.y").expect("grab");
    let radial = grab - before.position;
    let radius = radial.length();
    let start = before.position + Vec3::new(radius * 0.707_106_77, 0.0, radius * -0.707_106_77);
    let turned = before.position
        + Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_2)
            .rotate(start - before.position);
    let from = session.picture().project(start).expect("from");
    let to = session.picture().project(turned).expect("to");
    let report = session
        .drive(handle.index(), "rotate.y", from, to)
        .expect("drive");
    let write = scene_pose_write(report.translation, report.rotation, report.scale);
    scene.set_rotation(handle, write.rotation).expect("turn");
    let yaw = world_yaw(&scene, handle);
    assert!((yaw.to_degrees() - 90.0).abs() < 1.5, "{yaw}");
    assert!((scene.local_yaw(handle) - yaw).abs() < 1.0e-4);
    assert!((write.translation.x - before.position.x).abs() < 0.05);
    assert!((write.translation.z - before.position.z).abs() < 0.05);
}

#[test]
fn a_scale_drag_persists_on_the_local_transform() {
    let mut scene = load_str(ROOM).expect("script");
    let handle = scene.solid_handle(0).expect("solid");
    let before = scene.local_transform(handle);
    let mut session = Session::standard();
    session.set_mode(Mode::Scale);
    session.set_picture(front_picture(200.0, 100.0));
    session.replace(vec![Subject::pose(
        handle.index(),
        handle.generation(),
        before.translation,
        scene.local_yaw(handle),
    )]);
    let grab = session.grab(handle.index(), "scale.x").expect("grab");
    let doubled = before.translation + (grab - before.translation) * 2.0;
    let from = session.picture().project(grab).expect("from");
    let to = session.picture().project(doubled).expect("to");
    let report = session
        .drive(handle.index(), "scale.x", from, to)
        .expect("drive");
    scene.set_scale(handle, report.scale).expect("scale");
    let stored = scene.local_transform(handle).scale;
    let row = scene
        .object_world()
        .get::<LocalTransform>(handle)
        .expect("transform")
        .scale;
    assert!((stored.x - 2.0).abs() < 0.05, "{stored:?}");
    assert!((stored.y - 1.0).abs() < 1.0e-3, "{stored:?}");
    assert!((stored.z - 1.0).abs() < 1.0e-3, "{stored:?}");
    assert!((row.x - stored.x).abs() < 1.0e-4);
    assert!((scene.local_transform(handle).translation.x - before.translation.x).abs() < 1.0e-3);
}
