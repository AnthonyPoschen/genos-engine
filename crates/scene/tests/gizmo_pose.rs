//! A gizmo drag written back through the scene pose API.
//!
//! Translation goes through `move_placed`. Yaw goes through `Solid.yaw`, which
//! `world_yaw` reads. The gizmo crate is a dev-dependency: the scene does not
//! depend on the editor.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_gizmo::{front_picture, scene_pose_write, Mode, Picture, Session, Subject};
use genos_math::Quat;
use genos_scene::{load_str, move_placed, publish, world_yaw, Vec3};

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
    let before = scene.solid_at(0).expect("solid").clone();
    let mut world = publish(&scene).expect("publish");

    let mut session = Session::standard();
    session.set_picture(front_picture(200.0, 100.0));
    session.replace(vec![Subject::pose(
        handle.index(),
        handle.generation(),
        before.position,
        before.yaw,
    )]);
    let grab = session.grab(handle.index(), "translate.x").expect("grab");
    let from = session.picture().project(grab).expect("from");
    let to = session.picture().project(grab + Vec3::X).expect("to");
    let report = session
        .drive(handle.index(), "translate.x", from, to)
        .expect("drive");
    let write = scene_pose_write(report.translation, report.rotation, report.scale);
    move_placed(
        &mut world,
        handle,
        write.translation.x,
        write.translation.y,
        write.translation.z,
    )
    .expect("move");
    {
        let solid = scene.solid_mut(0);
        solid.position = write.translation;
        solid.yaw = write.yaw_radians;
    }

    let stored = world
        .get::<genos_scene::Solid>(handle)
        .expect("row")
        .clone();
    assert!((stored.position.x - (before.position.x + 1.0)).abs() < 0.05);
    assert!((stored.position.y - before.position.y).abs() < 1.0e-3);
    assert!((stored.position.z - before.position.z).abs() < 1.0e-3);
    assert!(!write.scale_held);
    assert!((world_yaw(&scene, handle) - before.yaw).abs() < 1.0e-3);

    session.undo().expect("undo");
    let restored = session
        .subject(handle.index())
        .expect("subject")
        .translation;
    move_placed(&mut world, handle, restored.x, restored.y, restored.z).expect("restore");
    let stored = world
        .get::<genos_scene::Solid>(handle)
        .expect("row")
        .clone();
    assert!((stored.position.x - before.position.x).abs() < 1.0e-3);
    assert!((stored.position.y - before.position.y).abs() < 1.0e-3);
    assert!((stored.position.z - before.position.z).abs() < 1.0e-3);
}

#[test]
fn a_ring_drag_writes_scene_yaw() {
    let mut scene = load_str(ROOM).expect("script");
    let handle = scene.solid_handle(0).expect("solid");
    let before = scene.solid_at(0).expect("solid").clone();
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
        before.yaw,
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
    scene.solid_mut(0).yaw = write.yaw_radians;
    let yaw = world_yaw(&scene, handle);
    assert!((yaw.to_degrees() - 90.0).abs() < 1.5, "{yaw}");
    assert!((write.translation.x - before.position.x).abs() < 0.05);
    assert!((write.translation.z - before.position.z).abs() < 0.05);
}
