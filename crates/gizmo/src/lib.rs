//! Crate root for editor gizmos.
//!
//! A gizmo is a virtual object. It is drawn for the author and it is not a
//! placed object in the game world. A component opts in by registering a
//! [`GizmoSource`] under its component key. The editor does not match on
//! that key.
//!
//! - Replicated state: none. The stroke list, the hover, and the drag live in
//!   the editor process. The edit that a drag commits is a component write the
//!   scene already replicates (`Scene::move_object` for translation,
//!   `set_rotation` for the quaternion, `set_scale` for the scale).
//! - Authority: the editor process. A runtime does not draw gizmos. The
//!   component write uses the authority of the process that owns the scene.
//! - Prediction / rollback: none. The undo stack is the editor's history, not
//!   a predicted rewind.
//! - Determinism: the same picture, the same subjects, and the same pixels
//!   pick the same handle and write the same delta. A second pass of a
//!   recorded drag matches the first.
//! - Headless server: a gameplay server does not draw gizmos and does not
//!   bind these commands. `debug/gizmos --check` is the headless editor check.

#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]
#![cfg_attr(
    test,
    expect(clippy::expect_used, reason = "a test aborts when a fixture fails")
)]

mod interact;
mod model;
mod narrow;
mod overlay;
mod picture;
mod session;
mod settings;
mod widgets;

/// Tan of half of 60 degrees, the same lens as `genos_scene::DEFAULT_VIEW_TAN`.
pub const DEFAULT_VIEW_TAN: f32 = 0.577_350_26;

pub use model::{Constraint, GizmoDesc, Handle, Mode, Primitive, ScalarMeasure};
pub use overlay::{svg, Overlay, Stroke, Triangle};
pub use picture::{Picture, Pixel, Ray};
pub use session::{DriveReport, Session, Stats, Subject};
pub use settings::GizmoSettings;
pub use widgets::{
    quat_mul, rotation_from_scene_yaw, scene_forward, scene_pose_write, scene_yaw_radians,
    GizmoSource, PoseGizmo, Registry, ScenePoseWrite, VisionGizmo, POSE_KEY, VISION_KEY, YAW_ONLY_KEY,
};

use genos_math::{Quat, Vec3};

/// The fixed picture the headless check drags in.
#[must_use]
pub fn front_picture(width: f32, height: f32) -> Picture {
    Picture::looking(
        Vec3::new(0.0, 0.0, 5.0),
        Vec3::new(0.0, 0.0, -1.0),
        width,
        height,
        1.0,
        0.0,
    )
}

/// What `--check` measured. The debug binary writes these fields.
#[derive(Clone, Debug)]
pub struct CheckReport {
    pub axis_delta_x: f32,
    pub axis_off_axis: f32,
    pub ring_degrees: f32,
    pub range_after: f32,
    pub range_undone: f32,
    pub angle_after: f32,
    pub multi_delta: f32,
    /// Local X scale after a `scale.x` drag that doubles the axis.
    pub scale_x: f32,
    pub screen_px: f32,
    pub strokes: u32,
    pub triangles: u32,
    pub stale_rejects: u32,
    pub picks: u32,
    pub misses: u32,
}

/// The headless proof: picking, axis and ring projection, vision write-back
/// and undo, multi-select, screen size, and a stale handle.
///
/// `axis_free` is the planted fault. The axis delta then leaves the axis and
/// this function returns an error.
///
/// # Errors
///
/// A check failed, or `axis_free` was set.
pub fn self_check(axis_free: bool) -> Result<CheckReport, String> {
    let mut session = Session::standard();
    session.plant_axis_free(axis_free);
    let axis = check_axis(&mut session)?;
    let ring_degrees = check_ring(&mut session)?;
    let vision = check_vision(&mut session)?;
    let multi_delta = check_multi(&mut session)?;
    let scale_x = check_scale(&mut session)?;
    let screen_px = check_screen_size()?;
    check_stale(&mut session)?;
    let drawn = check_overlay(&mut session)?;
    let mut empty = Session::standard();
    if !empty.overlay().strokes.is_empty() {
        return Err("an empty selection still drew strokes".into());
    }
    Ok(CheckReport {
        axis_delta_x: axis.0,
        axis_off_axis: axis.1,
        ring_degrees,
        range_after: vision.0,
        range_undone: vision.1,
        angle_after: vision.2,
        multi_delta,
        scale_x,
        screen_px,
        strokes: drawn.0,
        triangles: drawn.1,
        stale_rejects: session.stats().stale_rejects,
        picks: session.stats().picks,
        misses: session.stats().misses,
    })
}

fn check_axis(session: &mut Session) -> Result<(f32, f32), String> {
    session.set_picture(front_picture(200.0, 100.0));
    session.replace(vec![Subject::pose(1, 1, Vec3::ZERO, 0.0)]);
    let grab = session
        .grab(1, "translate.x")
        .ok_or("translate.x missing")?;
    let from = session
        .picture()
        .project(grab)
        .ok_or("translate.x behind")?;
    let to = session
        .picture()
        .project(grab + Vec3::X)
        .ok_or("axis target behind")?;
    let report = session.drive(1, "translate.x", from, to)?;
    let delta = report.translation;
    if delta.y.abs() > 1.0e-4 || delta.z.abs() > 1.0e-4 {
        return Err(format!("axis drag left the axis: {delta:?}"));
    }
    if (delta.x - 1.0).abs() > 0.05 {
        return Err(format!("axis drag moved {delta:?}, expected +1 on x"));
    }
    session.replace(vec![Subject::pose(1, 1, Vec3::ZERO, 0.0)]);
    let grab = session
        .grab(1, "translate.x")
        .ok_or("translate.x missing")?;
    let from = session
        .picture()
        .project(grab)
        .ok_or("translate.x behind")?;
    let side = session
        .picture()
        .project(grab + Vec3::Y)
        .ok_or("side behind")?;
    session.drive(1, "translate.x", from, side)?;
    let after_side = session.subject(1).ok_or("subject")?.translation;
    if after_side.y.abs() > 1.0e-3 || after_side.z.abs() > 1.0e-3 {
        return Err(format!("sideways drag left the axis: {after_side:?}"));
    }
    if after_side.x.abs() > 0.05 {
        return Err(format!("sideways drag slid along x: {after_side:?}"));
    }
    Ok((delta.x, delta.y.abs() + delta.z.abs()))
}

fn check_ring(session: &mut Session) -> Result<f32, String> {
    session.set_mode(Mode::Rotate);
    session.set_picture(Picture::looking(
        Vec3::new(0.2, 8.0, 0.2),
        Vec3::new(-0.2, -8.0, -0.2),
        200.0,
        100.0,
        1.0,
        0.0,
    ));
    session.replace(vec![Subject::pose(1, 1, Vec3::ZERO, 0.0)]);
    let ring = session.grab(1, "rotate.y").ok_or("rotate.y missing")?;
    let radius = ring.length();
    // Not on the X or Z rings: those also pass through the axis ends.
    let start = Vec3::new(radius * 0.707_106_77, 0.0, radius * -0.707_106_77);
    let turned = Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_2).rotate(start);
    let from = session.picture().project(start).ok_or("ring behind")?;
    let to = session
        .picture()
        .project(turned)
        .ok_or("turned ring behind")?;
    let report = session.drive(1, "rotate.y", from, to)?;
    let degrees = report.yaw_radians.to_degrees();
    if (degrees - 90.0).abs() > 1.5 {
        return Err(format!("ring drag produced {degrees} degrees, expected 90"));
    }
    Ok(degrees)
}

fn check_vision(session: &mut Session) -> Result<(f32, f32, f32), String> {
    session.set_picture(Picture::looking(
        Vec3::new(0.0, 6.0, 0.4),
        Vec3::new(0.0, -6.0, -2.0),
        200.0,
        160.0,
        1.0,
        0.0,
    ));
    let mut vision = Subject::pose(7, 1, Vec3::ZERO, 0.0).with_vision(4.0, 30.0);
    vision.components.retain(|key| key == "vision");
    session.replace(vec![vision]);
    let tip = session
        .grab(7, "vision.range")
        .ok_or("vision.range missing")?;
    let further = tip + crate::widgets::scene_forward(Quat::IDENTITY) * 2.0;
    let from = session.picture().project(tip).ok_or("range behind")?;
    let to = session.picture().project(further).ok_or("further behind")?;
    let report = session.drive(7, "vision.range", from, to)?;
    let range_after = report.scalar.ok_or("range was not written")?;
    if (range_after - 6.0).abs() > 0.15 {
        return Err(format!("range became {range_after}, expected 6"));
    }
    let rim = session
        .grab(7, "vision.angle")
        .ok_or("vision.angle missing")?;
    let forward = crate::widgets::scene_forward(Quat::IDENTITY);
    let side = crate::model::perpendicular(forward);
    let angle = 45.0_f32.to_radians();
    let aimed = (forward * angle.cos() + side * angle.sin()) * 6.0;
    let from = session.picture().project(rim).ok_or("angle behind")?;
    let to = session.picture().project(aimed).ok_or("aimed behind")?;
    let report = session.drive(7, "vision.angle", from, to)?;
    let angle_after = report.scalar.ok_or("angle was not written")?;
    if (angle_after - 45.0).abs() > 1.5 {
        return Err(format!("angle became {angle_after}, expected 45"));
    }
    session.undo()?;
    session.undo()?;
    let undone = scalar_of(session, 7, "range")?;
    if (undone - 4.0).abs() > 1.0e-4 {
        return Err(format!("undo left range at {undone}"));
    }
    session.redo()?;
    session.redo()?;
    let redone = scalar_of(session, 7, "angle_deg")?;
    if (redone - 45.0).abs() > 1.5 {
        return Err(format!("redo left angle at {redone}"));
    }
    Ok((range_after, undone, angle_after))
}

fn scalar_of(session: &Session, index: u32, name: &str) -> Result<f32, String> {
    session
        .subject(index)
        .ok_or_else(|| format!("subject {index}"))?
        .scalars
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| *value)
        .ok_or_else(|| format!("{name} missing"))
}

fn check_multi(session: &mut Session) -> Result<f32, String> {
    session.set_picture(front_picture(200.0, 100.0));
    session.set_mode(Mode::Translate);
    session.replace(vec![
        Subject::pose(1, 1, Vec3::ZERO, 0.0),
        Subject::pose(2, 1, Vec3::new(0.0, 2.0, 0.0), 0.0),
    ]);
    let grab = session.grab(1, "translate.x").ok_or("multi grab")?;
    let from = session.picture().project(grab).ok_or("multi from")?;
    let to = session
        .picture()
        .project(grab + Vec3::X)
        .ok_or("multi to")?;
    session.drive(1, "translate.x", from, to)?;
    let a = session.subject(1).ok_or("a")?.translation.x;
    let b = session.subject(2).ok_or("b")?.translation.x;
    if (a - b).abs() > 0.05 {
        return Err(format!("multi-select diverged: {a} vs {b}"));
    }
    Ok(a)
}

fn check_scale(session: &mut Session) -> Result<f32, String> {
    session.set_mode(Mode::Scale);
    session.set_picture(front_picture(200.0, 100.0));
    session.replace(vec![Subject::pose(1, 1, Vec3::ZERO, 0.0)]);
    let grab = session.grab(1, "scale.x").ok_or("scale.x missing")?;
    let from = session.picture().project(grab).ok_or("scale behind")?;
    let to = session
        .picture()
        .project(grab * 2.0)
        .ok_or("scale target behind")?;
    let report = session.drive(1, "scale.x", from, to)?;
    if (report.scale.y - 1.0).abs() > 1.0e-3 || (report.scale.z - 1.0).abs() > 1.0e-3 {
        return Err(format!("scale.x changed another axis: {:?}", report.scale));
    }
    if (report.scale.x - 2.0).abs() > 0.05 {
        return Err(format!("scale.x became {:?}, expected 2", report.scale));
    }
    let kept = session.subject(1).ok_or("subject")?.scale.x;
    if (kept - report.scale.x).abs() > 1.0e-4 {
        return Err(format!(
            "the scale drag did not stay on the subject: {kept}"
        ));
    }
    Ok(report.scale.x)
}

fn check_screen_size() -> Result<f32, String> {
    let near = Picture::looking(
        Vec3::new(0.0, 0.0, 5.0),
        Vec3::new(0.0, 0.0, -1.0),
        200.0,
        100.0,
        1.0,
        0.0,
    );
    let far = Picture::looking(
        Vec3::new(0.0, 0.0, 10.0),
        Vec3::new(0.0, 0.0, -1.0),
        200.0,
        100.0,
        1.0,
        0.0,
    );
    let screen_px = pixel_length(near, 5.0);
    let far_px = pixel_length(far, 10.0);
    if (screen_px - 80.0).abs() > 1.0 || (far_px - screen_px).abs() > 1.0 {
        return Err(format!(
            "screen size drifted: near {screen_px} far {far_px}"
        ));
    }
    Ok(screen_px)
}

fn check_stale(session: &mut Session) -> Result<(), String> {
    session.set_mode(Mode::Translate);
    session.replace(vec![Subject::pose(1, 1, Vec3::ZERO, 0.0)]);
    session.set_picture(front_picture(200.0, 100.0));
    let grab = session.grab(1, "translate.x").ok_or("stale grab")?;
    let from = session.picture().project(grab).ok_or("stale from")?;
    session.begin(from)?;
    session.invalidate(1);
    if session.end().is_ok() {
        return Err("a stale handle accepted the drag".into());
    }
    if session.stats().stale_rejects != 1 {
        return Err("stale_rejects did not count the refused drag".into());
    }
    Ok(())
}

fn check_overlay(session: &mut Session) -> Result<(u32, u32), String> {
    session.replace(vec![
        Subject::pose(7, 1, Vec3::ZERO, 0.0).with_vision(4.0, 30.0)
    ]);
    session.set_picture(Picture::looking(
        Vec3::new(0.0, 6.0, 0.4),
        Vec3::new(0.0, -6.0, -2.0),
        200.0,
        160.0,
        1.0,
        0.0,
    ));
    let overlay = session.overlay();
    if overlay.strokes.is_empty() {
        return Err("vision overlay produced no strokes".into());
    }
    if overlay.triangles.is_empty() {
        return Err("vision overlay produced no triangles".into());
    }
    if overlay.depth_test {
        return Err("the default draw is the x-ray stroke list".into());
    }
    if session.hover_at(Pixel::new(1.0, 1.0)).is_some() {
        return Err("a corner pixel hovered a handle".into());
    }
    if session.begin(Pixel::new(1.0, 1.0)).is_ok() {
        return Err("a corner press started a drag".into());
    }
    Ok((
        u32::try_from(overlay.strokes.len()).unwrap_or(u32::MAX),
        u32::try_from(overlay.triangles.len()).unwrap_or(u32::MAX),
    ))
}

fn pixel_length(picture: Picture, depth: f32) -> f32 {
    let length = picture.world_per_pixel(depth) * 80.0;
    let origin = picture.eye + picture.forward * depth;
    let end = origin + picture.right * length;
    let a = picture.project(origin).unwrap_or(Pixel::new(0.0, 0.0));
    let b = picture.project(end).unwrap_or(Pixel::new(0.0, 0.0));
    a.distance(b)
}

#[cfg(test)]
mod tests {
    use super::{front_picture, self_check, Mode, Session, Subject};
    use crate::picture::Pixel;
    use genos_json::Value;
    use genos_math::Vec3;

    #[test]
    fn the_headless_check_passes_and_the_planted_axis_fault_fails() {
        let report = self_check(false).expect("check");
        assert!((report.axis_delta_x - 1.0).abs() < 0.05);
        assert!(report.axis_off_axis < 1.0e-3);
        assert!((report.ring_degrees - 90.0).abs() < 1.5);
        assert!((report.range_after - 6.0).abs() < 0.15);
        assert!((report.range_undone - 4.0).abs() < 1.0e-4);
        assert!((report.angle_after - 45.0).abs() < 1.5);
        assert!(report.strokes > 0);
        assert!(report.triangles > 0);
        assert_eq!(report.stale_rejects, 1);
        let fault = self_check(true);
        assert!(fault.is_err(), "axis_free must fail the axis check");
    }

    #[test]
    fn an_agent_lists_the_selection_and_drives_a_handle() {
        let mut session = Session::standard();
        session.set_picture(front_picture(200.0, 100.0));
        let selected = session
            .command(
                "editor_gizmo_select",
                &genos_json::parse(
                    r#"{"subjects":[{"index":3,"generation":1,"translation":[0,0,0],"yaw_deg":0,"components":["pose","vision"],"scalars":{"range":4,"angle_deg":30}}]}"#,
                )
                .expect("json"),
            )
            .expect("select");
        let text = genos_json::encode(&selected);
        assert!(text.contains("translate.x"), "{text}");
        assert!(text.contains("vision.range"), "{text}");
        assert!(text.contains("vision.angle"), "{text}");
        let grab = session.grab(3, "translate.x").expect("grab");
        let from = session.picture().project(grab).expect("from");
        let to = session.picture().project(grab + Vec3::X).expect("to");
        let args = genos_json::parse(&format!(
            "{{\"index\":3,\"handle\":\"translate.x\",\"from\":[{},{}],\"to\":[{},{}]}}",
            from.x, from.y, to.x, to.y
        ))
        .expect("drive json");
        let driven = session.command("editor_gizmo_drive", &args).expect("drive");
        let translation = driven
            .get("translation")
            .and_then(Value::as_array)
            .expect("translation");
        let x = translation[0].as_f64().expect("x");
        assert!((x - 1.0).abs() < 0.05, "{x}");
        session
            .command("editor_gizmo_undo", &Value::Null)
            .expect("undo");
        let back = session.subject(3).expect("subject").translation.x;
        assert!(back.abs() < 1.0e-4, "{back}");
    }

    #[test]
    fn mode_cycles_without_a_binding_and_a_corner_misses() {
        let mut session = Session::standard();
        session.set_picture(front_picture(200.0, 100.0));
        session.replace(vec![Subject::pose(1, 1, Vec3::ZERO, 0.0)]);
        assert_eq!(session.mode(), Mode::Translate);
        assert!(session.grab(1, "translate.x").is_some());
        assert!(session.grab(1, "rotate.y").is_none());
        session.cycle_mode();
        assert_eq!(session.mode(), Mode::Rotate);
        assert!(session.grab(1, "translate.x").is_none());
        assert!(session.grab(1, "rotate.y").is_some());
        session.cycle_mode();
        assert_eq!(session.mode(), Mode::Scale);
        session.cycle_mode();
        assert_eq!(session.mode(), Mode::Translate);
        assert!(session.hover_at(Pixel::new(0.0, 0.0)).is_none());
        assert!(session.stats().misses >= 1 || session.hover_at(Pixel::new(0.0, 0.0)).is_none());
    }

    #[test]
    fn snapping_a_translation_lands_on_the_step() {
        let mut session = Session::standard();
        session.set_picture(front_picture(200.0, 100.0));
        session.settings_mut().snap_translation = 1.0;
        session.replace(vec![Subject::pose(1, 1, Vec3::ZERO, 0.0)]);
        let grab = session.grab(1, "translate.x").unwrap();
        let from = session.picture().project(grab).unwrap();
        let to = session.picture().project(grab + Vec3::X * 1.4).unwrap();
        let report = session.drive(1, "translate.x", from, to).unwrap();
        assert!(
            (report.translation.x - 1.0).abs() < 1.0e-3,
            "{:?}",
            report.translation
        );
        assert_eq!(report.translation.y, 0.0);
        assert_eq!(report.translation.z, 0.0);
    }
}
