//! A scale drag written through the scene, so `--check` sees that it persists.

use genos_gizmo::{front_picture, Mode, Session, Subject};
use genos_scene::{load_str, LocalTransform};

const ROOM: &str = r#"
floor(0, 0, 4, 4);
wall(0, 2, 4, 0.2, 2);
wall(0, -2, 4, 0.2, 2);
solid("square", 1, 1, 0.5, 1, 0, 0);
solid("square", -1, 1, 0.5, 0, 1, 0);
solid("circle", 0, -1, 0.4, 0, 0, 1);
light(0, 2, 0, 1, 1, 1);
"#;

/// Double `scale.x` and read it back from the local transform.
///
/// # Errors
///
/// The drag missed, the write was refused, or the stored scale is still unit.
pub fn scale_persists() -> Result<f32, String> {
    let mut scene = load_str(ROOM).map_err(|err| format!("script: {err}"))?;
    let handle = scene.solid_handle(0).ok_or("the room has no solid")?;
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
    let grab = session
        .grab(handle.index(), "scale.x")
        .ok_or("scale.x missing")?;
    let doubled = before.translation + (grab - before.translation) * 2.0;
    let from = session
        .picture()
        .project(grab)
        .ok_or("scale.x is behind the picture")?;
    let to = session
        .picture()
        .project(doubled)
        .ok_or("the doubled scale is behind the picture")?;
    let report = session.drive(handle.index(), "scale.x", from, to)?;
    scene
        .set_scale(handle, report.scale)
        .map_err(|err| err.to_string())?;
    let stored = scene
        .object_world()
        .get::<LocalTransform>(handle)
        .ok_or("the transform row is missing")?
        .scale;
    if (stored.x - 2.0).abs() > 0.05
        || (stored.y - 1.0).abs() > 1.0e-3
        || (stored.z - 1.0).abs() > 1.0e-3
    {
        return Err(format!("scale did not persist: {stored:?}"));
    }
    Ok(stored.x)
}
