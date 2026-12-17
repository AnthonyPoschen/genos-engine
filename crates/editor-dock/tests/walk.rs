//! Free flight, terrain walking, speed and precision in a large scene.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::{Editor, EditorInput, EditorKey, OrbitCamera};
use genos_scene::{look_direction, Vec3};

fn walk(editor: &mut Editor, walk: [f32; 3], frames: &[u64]) {
    for &now_ms in frames {
        editor
            .input(&EditorInput { x: -1.0, y: -1.0, walk, now_ms, ..EditorInput::default() })
            .expect("input");
    }
}

fn start() -> (Editor, OrbitCamera) {
    let mut editor = Editor::new();
    editor.open_demo();
    editor.set_viewport([1280.0, 720.0]);
    walk(&mut editor, [0.0, 0.0, 0.0], &[1000]);
    let before = editor.camera();
    (editor, before)
}

fn assert_only_position_moved(before: OrbitCamera, after: OrbitCamera) {
    assert_eq!((after.yaw, after.pitch, after.distance), (before.yaw, before.pitch, before.distance));
}

fn mode(editor: &Editor) -> String {
    genos_json::parse(&editor.inspect()).expect("inspect")
        .get("camera").and_then(|camera| camera.get("mode"))
        .and_then(genos_json::Value::as_str).expect("camera.mode").to_owned()
}

#[test]
fn walk_follows_the_slope_at_eye_height_and_stops_at_the_edge() -> Result<(), String> {
    let (mut editor, _) = start();
    editor.look_from(Vec3::new(0., 500., 0.), 0., -1.4);
    let slope = |eye: Vec3| (eye.z >= -5.).then_some(12. - eye.z * 0.5);
    editor.drive_on_terrain(r#"{"do":"camera","mode":"walk","speed_mps":20}"#, &slope)?;
    assert_eq!(mode(&editor), "walk");
    assert!((editor.camera().eye().y - 13.7).abs() < 0.001);
    let mut input = EditorInput {
        x: 640., y: 360., now_ms: 1100, walk: [0., 1., -1.], ..EditorInput::default()
    };
    editor.input_on_terrain(&input, &slope)?;
    assert!((editor.camera().eye() - Vec3::new(0., 14.7, -2.)).length() < 0.001);
    input.walk = [0.; 3];
    input.wheel = 1.;
    editor.input_on_terrain(&input, &slope)?;
    let last = editor.camera().eye();
    assert!((last - Vec3::new(0., 15.95, -4.5)).length() < 0.001);
    editor.input_on_terrain(&input, &slope)?;
    assert_eq!(editor.camera().eye(), last);
    input.wheel = -1.;
    editor.input_on_terrain(&input, &slope)?;
    assert!((editor.camera().eye() - Vec3::new(0., 14.7, -2.)).length() < 0.001);
    input.wheel = 0.;
    editor.input_on_terrain(&input, &|_| Some(30.))?;
    assert!((editor.camera().eye().y - 31.7).abs() < 0.001, "idle after a terrain update");
    Ok(())
}

#[test]
fn both_walking_and_scrolling_stop_at_a_parked_vehicle() -> Result<(), String> {
    use genos_scene::Mat4;
    use genos_terrain::collision::{Hull, Obstacles};
    use std::sync::Arc;

    let ground = |_: Vec3| Some(0.);
    let parked = Hull::new(Mat4::IDENTITY, Vec3::new(0., 1., -4.), Vec3::new(1., 0.9, 2.));
    for (wheel, forward) in [(1., 0.), (0., 1.)] {
        let (mut editor, _) = start();
        editor.look_from(Vec3::new(0., 2., 0.), 0., 0.);
        editor.set_obstacles(Some(&Arc::new(Obstacles::default())), Some(parked), None);
        editor.drive_on_terrain(r#"{"do":"camera","mode":"walk","speed_mps":40}"#, &ground)?;
        let mut input = EditorInput {
            x: 640., y: 360., now_ms: 1100, walk: [0., forward, 0.], wheel, ..EditorInput::default()
        };
        editor.input_on_terrain(&input, &ground)?;
        assert!((editor.camera().eye().z + 1.688).abs() < 0.002, "wheel {wheel}, eye {:?}", editor.camera().eye());
        input.now_ms += 100;
        input.walk[1] = -forward;
        input.wheel = -wheel;
        editor.input_on_terrain(&input, &ground)?;
        assert!(editor.camera().eye().z > 2.);
    }
    Ok(())
}

#[test]
fn walk_requires_terrain_and_preserves_flight_speed() -> Result<(), String> {
    let (mut editor, before) = start();
    editor.drive(r#"{"do":"camera","speed_mps":128}"#)?;
    let toggle = EditorInput { keys: vec![EditorKey::Char('g')], now_ms: 1000, ..EditorInput::default() };
    editor.input(&toggle)?;
    assert!(editor.drive(r#"{"do":"camera","mode":"walk","speed_mps":2,"pitch":1}"#).is_err());
    assert_eq!(mode(&editor), "free");
    assert_eq!(editor.camera(), before);
    let ground = |_: Vec3| Some(5.);
    editor.input_on_terrain(&toggle, &ground)?;
    editor.drive(r#"{"do":"camera","speed_mps":20}"#)?;
    let mut step = EditorInput { now_ms: 1100, walk: [1., 0., 0.], ..EditorInput::default() };
    let start = editor.camera().eye();
    editor.input_on_terrain(&step, &ground)?;
    assert!(((editor.camera().eye() - start).length() - 2.).abs() < 0.001);
    editor.drive_on_terrain(r#"{"do":"camera","mode":"free"}"#, &ground)?;
    step.now_ms = 1200;
    step.walk = [0., 0., -1.];
    editor.input_on_terrain(&step, &ground)?;
    assert!((editor.camera().eye().y + 6.1).abs() < 0.001);
    Ok(())
}

#[test]
fn only_a_double_click_leaves_walk_for_orbit() -> Result<(), String> {
    let (mut editor, _) = start();
    let ground = |_: Vec3| Some(0.);
    editor.look_from(Vec3::new(-3., 8., 1.), std::f32::consts::FRAC_PI_2, -0.23);
    editor.drive_on_terrain(r#"{"do":"camera","mode":"walk"}"#, &ground)?;
    let handle = editor.scene().solid_handle(0).expect("demo solid");
    let [x, y] = editor.project(Vec3::new(2., 0.5, 1.)).expect("solid visible");
    for (now_ms, expected) in [(1100, "walk"), (1200, "orbit")] {
        let mut input = EditorInput { now_ms, x, y, ..EditorInput::default() };
        for down in [true, false] {
            input.buttons[0] = down;
            editor.input_on_terrain(&input, &ground)?;
        }
        assert_eq!(editor.selection(), vec![handle]);
        assert_eq!(mode(&editor), expected);
    }
    editor.input_on_terrain(&EditorInput {
        keys: vec![EditorKey::Char('g')], now_ms: 1250, ..EditorInput::default()
    }, &ground)?;
    assert_eq!(mode(&editor), "walk");
    assert!(!editor.gliding());
    assert!((editor.camera().eye().y - 1.7).abs() < 0.001);
    Ok(())
}

#[test]
fn forward_follows_pitch_and_yaw() {
    let (mut editor, before) = start();
    walk(&mut editor, [0.0, 1.0, 0.0], &[1050, 1100]);
    let after = editor.camera();
    assert_only_position_moved(before, after);
    let moved = after.target - before.target;
    let ahead = before.forward();
    assert!(moved.length() > 0.1, "moved {moved:?}");
    assert!(moved.normalize().dot(ahead) > 0.999, "moved {moved:?} ahead {ahead:?}");
}

#[test]
fn right_walks_square_to_the_view_and_down_walks_back() {
    let (mut editor, before) = start();
    walk(&mut editor, [1.0, 0.0, 0.0], &[1050]);
    let right = editor.camera().target - before.target;
    let ahead = look_direction(before.yaw, 0.0);
    assert!(right.length() > 0.0);
    assert!(right.dot(ahead).abs() < 1e-4, "right {right:?} is square to ahead {ahead:?}");
    // Screen right: ahead x up (a camera looking along -Z walks toward +X).
    let screen_right = ahead.cross(Vec3::new(0.0, 1.0, 0.0)).normalize();
    assert!(right.normalize().dot(screen_right) > 0.999, "right {right:?} screen right {screen_right:?}");
    let mid = editor.camera().target;
    walk(&mut editor, [0.0, -1.0, 0.0], &[1100]);
    let back = editor.camera().target - mid;
    assert!(back.normalize().dot(before.forward()) < -0.999, "back {back:?}");
}

#[test]
fn a_stalled_frame_does_not_jump_the_camera() {
    let (mut editor, before) = start();
    walk(&mut editor, [0.0, 1.0, 0.0], &[1100]);
    let step = (editor.camera().target - before.target).length();
    let (mut stalled, before) = start();
    walk(&mut stalled, [0.0, 1.0, 0.0], &[61_000]);
    let jump = (stalled.camera().target - before.target).length();
    assert!((jump - step).abs() < 1e-4, "a minute's stall moved {jump}, a 100 ms frame {step}");
}

#[test]
fn lift_is_vertical_even_when_looking_down() {
    let (mut editor, before) = start();
    walk(&mut editor, [0.0, 0.0, 1.0], &[1050]);
    let after = editor.camera();
    assert_eq!((after.yaw, after.pitch, after.distance), (before.yaw, before.pitch, before.distance));
    let lift = after.target - before.target;
    assert!(lift.y > 0.0 && lift.x.abs() < 1e-6 && lift.z.abs() < 1e-6, "lift {lift:?}");
    walk(&mut editor, [0.0, 0.0, -1.0], &[1100]);
    let back = editor.camera().target - after.target;
    assert!(back.y < 0.0 && back.x.abs() < 1e-6 && back.z.abs() < 1e-6, "back {back:?}");
}

#[test]
fn wheel_travels_along_the_view_without_hitting_an_orbit_limit() -> Result<(), String> {
    let (mut editor, before) = start();
    editor.input(&EditorInput { keys: vec![EditorKey::Clear], ..EditorInput::default() })?;
    let mut scroll = EditorInput { x: 120., y: 36., wheel: 1., now_ms: 1000, ..EditorInput::default() };
    editor.input(&scroll)?;
    assert_eq!(editor.camera(), before, "scroll on the toolbar moved the view");
    scroll.y = 360.;
    for _ in 0..30 {
        editor.input(&scroll)?;
    }
    let after = editor.camera();
    assert_only_position_moved(before, after);
    let distance = (after.eye() - before.eye()).dot(before.forward());
    assert!(distance > before.distance, "stopped after {distance} m");
    scroll.wheel = -30.;
    editor.input(&scroll)?;
    assert!((editor.camera().eye() - before.eye()).length() < 0.001);
    Ok(())
}

#[test]
fn speed_changes_cover_the_map_and_keep_small_steps_at_40_km() -> Result<(), String> {
    let (mut editor, _) = start();
    editor.look_from(Vec3::new(40_000., 7., 0.), 0., 0.);
    let mut input = EditorInput { now_ms: 1000, ..EditorInput::default() };
    for faster in [true, false] {
        input.shift = faster;
        input.ctrl = !faster;
        for _ in 0..100 {
            input.now_ms += 100;
            editor.input(&input)?;
        }
        input.shift = false;
        input.ctrl = false;
        input.walk = [1., 0., 0.];
        let before = editor.camera().eye().x;
        for _ in 0..200 {
            input.now_ms += 5;
            editor.input(&input)?;
        }
        let travelled = editor.camera().eye().x - before;
        if faster {
            assert!(travelled >= 8000., "fastest speed moved {travelled} m");
        } else {
            assert!((travelled - 0.25).abs() < 0.004, "slowest speed moved {travelled} m");
        }
        input.walk = [0.; 3];
    }
    input.keys = vec![EditorKey::Char('0')];
    input.walk = [0., 0., 1.];
    input.now_ms += 100;
    editor.input(&input)?;
    assert!((editor.camera().eye().y - 7.8).abs() < 0.001);
    assert!(editor.take_scene_edits().is_empty());
    Ok(())
}

#[test]
fn typing_in_find_preserves_the_camera_and_its_speed() -> Result<(), String> {
    let (mut editor, before) = start();
    editor.drive(r#"{"do":"camera","speed_mps":20}"#)?;
    editor.input(&EditorInput { keys: vec![EditorKey::Find], ..EditorInput::default() })?;
    editor.input(&EditorInput {
        keys: "walk+0".chars().map(EditorKey::Char).collect(),
        walk: [0., 1., 0.],
        now_ms: 50,
        ..EditorInput::default()
    })?;
    assert_eq!(editor.camera(), before);
    editor.input(&EditorInput { keys: vec![EditorKey::Clear], now_ms: 60, ..EditorInput::default() })?;
    walk(&mut editor, [0., 0., 1.], &[160]);
    assert!((editor.camera().eye().y - before.eye().y - 2.).abs() < 0.001);
    Ok(())
}

#[test]
fn held_speed_changes_are_proportional_and_stick_on_release() -> Result<(), String> {
    for (base, frame_ms) in [(8., 20), (512., 50)] {
        let (mut editor, _) = start();
        editor.drive(&format!(r#"{{"do":"camera","speed_mps":{base}}}"#))?;
        let mut input = EditorInput { now_ms: 1000, walk: [0., 0., 1.], ..EditorInput::default() };
        for (faster, expected) in [(true, base * 2.), (true, base * 4.), (false, base * 2.), (false, base)] {
            input.shift = faster;
            input.ctrl = !faster;
            for _ in 0..500 / frame_ms {
                input.now_ms += frame_ms;
                editor.input(&input)?;
            }
            input.shift = false;
            input.ctrl = false;
            let y = editor.camera().eye().y;
            input.now_ms += 100;
            editor.input(&input)?;
            let speed = (editor.camera().eye().y - y) * 10.;
            assert!((speed - expected).abs() < expected * 0.001, "released at {speed} m/s, expected {expected}");
        }
    }
    Ok(())
}
