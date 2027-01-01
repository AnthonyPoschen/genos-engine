//! Lamp and sun icons, the sun's tuning, the double-click focus, and the
//! left drag in empty space.

#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]

use genos_editor_dock::{Editor, EditorInput, EditorKey};
use genos_scene::{sun_angles, Floor, Light, Scene, Shape, Solid, Vec3};

const VIEW: [f32; 2] = [1280.0, 720.0];

fn editor() -> Editor {
    let floor = Floor { position: Vec3::ZERO, half_x: 6.0, half_z: 6.0, color: [0.6; 3] };
    let solid = Solid {
        shape: Shape::Square,
        position: Vec3::new(3.0, 0.0, 2.0),
        size: 1.0,
        height: 1.0,
        color: [0.2, 0.6, 0.3],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    };
    let lamp = Light { position: Vec3::new(-1.0, 2.0, 0.0), color: [1.0, 0.9, 0.7], direction: Vec3::ZERO };
    let sun = Light { position: Vec3::new(0.0, 7.0, 0.0), color: [1.0; 3], direction: Vec3::new(0.0, -1.0, 1.0) };
    let mut editor = Editor::new();
    editor.open_scene(Scene::from_lists(floor, Vec::new(), vec![solid], vec![lamp, sun]));
    editor.set_viewport(VIEW);
    editor
}

fn frame(editor: &mut Editor, at: [f32; 2], left: bool, now_ms: u64) {
    editor
        .input(&EditorInput { x: at[0], y: at[1], buttons: [left, false, false], now_ms, ..EditorInput::default() })
        .expect("input");
}

fn click(editor: &mut Editor, at: [f32; 2], now_ms: u64) {
    frame(editor, at, true, now_ms);
    frame(editor, at, false, now_ms + 20);
}

fn camera_target(editor: &Editor) -> Vec3 {
    editor.camera().target
}

#[test]
fn a_click_on_a_lamp_icon_selects_the_lamp_where_no_ray_hits_it() {
    let mut editor = editor();
    let at = editor.project(Vec3::new(-1.0, 2.0, 0.0)).expect("lamp on screen");
    // A pixel off the lamp's own pick sphere, still on its icon.
    let near = [at[0] + 11.0, at[1] - 6.0];
    click(&mut editor, near, 0);
    let selected = editor.selection();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0], editor.scene().light_handle(0).expect("lamp"));
    let paint = editor.paint();
    assert!(
        paint.strokes.iter().any(|s| (s.color[2] - 1.0).abs() < 1.0e-6 && (s.color[0] - 0.35).abs() < 1.0e-6),
        "a selected lamp is drawn in the selection colour"
    );
}

#[test]
fn inspect_shows_the_sun_controls_alongside_its_clock() -> Result<(), String> {
    let mut editor = editor();
    editor.select_sun()?;
    editor.run("inspect")?;
    let sun = editor.scene().light(1).clone();
    let lamp = editor.scene().light(0).clone();
    let [x,y] = editor.bill_pixel("Warmth").ok_or("missing sun controls")?;
    click(&mut editor, [x + 190., y], 50);
    assert!(!editor.previewing());
    assert_eq!(editor.scene().light(1).color, [1.5, 1.0, 0.5]);
    assert_eq!(editor.scene().light(1).direction, sun.direction);
    assert_eq!(editor.scene().light(0), &lamp);
    editor.run("undo")?;
    assert_eq!(editor.scene().light(1), &sun);
    assert!(editor.bill_pixel("Azimuth").is_some());
    editor.select(editor.scene().light_handle(0).ok_or("missing lamp")?)?;
    editor.run("inspect")?;
    assert!(editor.bill_pixel("Color").is_some());
    assert!(editor.bill_pixel("Azimuth").is_none(), "a lamp inherited the sun clock");
    editor.select_sun()?;
    editor.run("inspect")?;
    assert!(editor.bill_pixel("Azimuth").is_some());
    Ok(())
}

#[test]
fn the_sun_is_picked_from_its_icon_and_from_the_sun_button() {
    let mut editor = editor();
    let icons = editor.paint().strokes.len();
    assert!(icons > 0, "a lamp and a sun are drawn");
    editor.select_sun().expect("sun");
    assert_eq!(editor.selection()[0], editor.scene().light_handle(1).expect("sun"));
    editor.drive(r#"{"do":"select_name","name":"Solid 1"}"#).expect("solid");
    let sun = editor.scene().light_handle(1).expect("sun");
    let at = editor.icon_pixel(sun).expect("the sun has an icon");
    click(&mut editor, at, 0);
    assert_eq!(editor.selection(), vec![sun]);
}

#[test]
fn the_sun_tuning_writes_angles_and_the_time_of_day_and_locks_in_as_one_step() {
    let mut editor = editor();
    editor.select_sun().expect("sun");
    let inspect = genos_json::parse(&editor.inspect()).expect("json");
    let sun = inspect.get("sun").expect("sun");
    let name = sun.get("name").and_then(genos_json::Value::as_str).expect("name").to_string();
    let session = format!("sun {name}");
    let (azimuth, elevation) = sun_angles(editor.scene().light_at(1).expect("sun").direction);
    assert!(azimuth.abs() < 1.0e-3 && (elevation - 45.0).abs() < 1.0e-3, "{azimuth} {elevation}");
    let undo = |editor: &Editor| {
        let value = genos_json::parse(&editor.inspect()).expect("json");
        value.get("undo_len").and_then(genos_json::Value::as_i64).expect("undo")
    };
    let before = undo(&editor);
    let set = |editor: &mut Editor, field: &str, value: &str| {
        editor
            .drive(&format!(r#"{{"do":"tune_set","name":"{session}","object":"{name}","field":"{field}","value":"{value}"}}"#))
            .expect(field);
    };
    set(&mut editor, "atmosphere_per_km", "0.3");
    set(&mut editor, "cloud_cover", "0.42");
    set(&mut editor, "cloud_base_m", "850");
    assert!((editor.scene().lighting.atmosphere_per_km - 0.3).abs() < 1e-6);
    assert!((editor.scene().lighting.clouds[3] - 0.42).abs() < 1e-6);
    assert!((editor.scene().lighting.clouds[2] - 850.).abs() < 1e-6);
    // Angles set by hand detach the sun from the clock.
    set(&mut editor, "azimuth", "90");
    set(&mut editor, "elevation", "30");
    let (azimuth, elevation) = sun_angles(editor.scene().light_at(1).expect("sun").direction);
    assert!((azimuth - 90.0).abs() < 1.0e-2 && (elevation - 30.0).abs() < 1.0e-2, "{azimuth} {elevation}");
    assert!(!editor.scene().sun_clock.follow);
    // The time of day attaches it and the model places the sun.
    set(&mut editor, "time_of_day", "18.5");
    assert!((editor.scene().lighting.time_of_day - 18.5).abs() < 1.0e-6);
    assert!(editor.scene().sun_clock.follow);
    let clock = editor.scene().sun_clock;
    let (want_az, want_el) = genos_scene::solar_angles(clock.latitude, clock.day_of_year, 18.5);
    let (azimuth, elevation) = sun_angles(editor.scene().light_at(1).expect("sun").direction);
    assert!((azimuth - want_az).abs() < 1.0e-2 && (elevation - want_el).abs() < 1.0e-2, "{azimuth} {elevation} vs {want_az} {want_el}");
    // While it follows, the latitude moves it too.
    set(&mut editor, "latitude", "50");
    let (azimuth, _) = sun_angles(editor.scene().light_at(1).expect("sun").direction);
    let (want_az, _) = genos_scene::solar_angles(50.0, clock.day_of_year, 18.5);
    assert!((azimuth - want_az).abs() < 1.0e-2, "{azimuth} vs {want_az}");
    editor.drive(&format!(r#"{{"do":"tune_lock","name":"{session}"}}"#)).expect("lock");
    assert_eq!(undo(&editor), before + 1, "lock-in folds the session into one step");
    editor.run("undo_agent").expect("undo");
    let (azimuth, elevation) = sun_angles(editor.scene().light_at(1).expect("sun").direction);
    assert!(azimuth.abs() < 1.0e-2 && (elevation - 45.0).abs() < 1.0e-2, "{azimuth} {elevation}");
    assert!((editor.scene().lighting.time_of_day - 12.0).abs() < 1.0e-6);
    assert!(!editor.scene().sun_clock.follow);
    assert!(editor.scene().lighting.atmosphere_per_km.abs() < 1e-6);
    assert!(editor.scene().lighting.clouds[3].abs() < 1e-6);
    assert!((editor.scene().sun_clock.latitude - -33.9).abs() < 1.0e-4);
}

#[test]
fn a_discard_puts_the_sun_and_its_clock_back_exactly() {
    let mut editor = editor();
    editor.select_sun().expect("sun");
    let before = editor.scene().light_at(1).expect("sun").direction;
    let inspect = genos_json::parse(&editor.inspect()).expect("json");
    let name = inspect.get("sun").and_then(|s| s.get("name")).and_then(genos_json::Value::as_str).expect("name").to_string();
    let session = format!("sun {name}");
    editor
        .drive(&format!(r#"{{"do":"tune_set","name":"{session}","object":"{name}","field":"time_of_day","value":"7"}}"#))
        .expect("time");
    assert_ne!(editor.scene().light_at(1).expect("sun").direction, before);
    editor.drive(&format!(r#"{{"do":"tune_discard","name":"{session}"}}"#)).expect("discard");
    let after = editor.scene().light_at(1).expect("sun").direction;
    assert!((after - before).length() < 1.0e-5, "{after:?} vs {before:?}");
    assert!(!editor.scene().sun_clock.follow);
    assert!((editor.scene().lighting.time_of_day - 12.0).abs() < 1.0e-6);
}

#[test]
fn a_point_lamp_has_no_sun_fields() {
    let editor = editor();
    let lamp = editor.scene().light_handle(0).expect("lamp");
    assert!(editor.scene().get_field(lamp, "azimuth").is_err());
}

#[test]
fn a_double_click_centres_the_camera_on_the_thing_and_orbits_round_it() {
    let mut editor = editor();
    let solid = Vec3::new(3.0, 0.5, 2.0);
    let eye = Vec3::new(3.0, 0.5, 6.0);
    editor.look_from(eye, 0.0, 0.0);
    let at = editor.project(Vec3::new(3.0, 0.5, 2.0)).expect("solid on screen");
    click(&mut editor, at, 0);
    click(&mut editor, at, 150);
    assert!(editor.gliding(), "a double click starts a glide");
    for _ in 0..30 {
        frame(&mut editor, [10.0, 700.0], false, 1000);
    }
    assert!(!editor.gliding());
    let target = camera_target(&editor);
    assert!((editor.camera().eye() - eye).length() < 0.001, "focus backed away from a centered solid");
    assert!((target - solid).length() < 0.001, "target {target:?} is on the solid");
    // Orbiting keeps the target.
    let yaw = editor.camera().yaw;
    editor
        .input(&EditorInput { x: at[0], y: at[1], buttons: [false, true, false], now_ms: 2000, ..EditorInput::default() })
        .expect("press");
    editor
        .input(&EditorInput { x: at[0] + 40.0, y: at[1], buttons: [false, true, false], now_ms: 2016, ..EditorInput::default() })
        .expect("drag");
    assert!(editor.camera().yaw > yaw);
    assert!((camera_target(&editor) - target).length() < 1.0e-5);
}

#[test]
fn a_single_click_does_not_move_the_camera() {
    let mut editor = editor();
    let at = editor.project(Vec3::new(3.0, 0.5, 2.0)).expect("solid on screen");
    let before = camera_target(&editor);
    click(&mut editor, at, 0);
    click(&mut editor, at, 900);
    assert!(!editor.gliding());
    assert_eq!(camera_target(&editor), before);
}

#[test]
fn a_left_drag_in_empty_space_turns_in_place_and_keeps_the_selection() {
    let mut editor = editor();
    editor.drive(r#"{"do":"select_name","name":"Solid 1"}"#).expect("select");
    let vp = editor.paint().viewport;
    let start = [vp.x + 20.0, vp.y + vp.h * 0.65];
    let eye = editor.camera().eye();
    let yaw = editor.camera().yaw;
    frame(&mut editor, start, true, 0);
    assert_eq!(editor.selection().len(), 1, "a press alone does not clear");
    frame(&mut editor, [start[0] + 30.0, start[1]], true, 16);
    frame(&mut editor, [start[0] + 60.0, start[1]], true, 32);
    frame(&mut editor, [start[0] + 60.0, start[1]], false, 48);
    assert!(editor.camera().yaw > yaw, "the drag turned the view");
    assert!((editor.camera().eye() - eye).length() < 1e-5);
    assert_eq!(editor.selection().len(), 1, "a drag keeps the selection");
    click(&mut editor, start, 500);
    assert!(editor.selection().is_empty(), "a click on nothing clears it");
}

#[test]
fn shift_and_a_left_drag_in_empty_space_pans() {
    let mut editor = editor();
    let before = camera_target(&editor);
    let vp = editor.paint().viewport;
    let start = [vp.x + 20.0, vp.y + vp.h * 0.65];
    let step = |editor: &mut Editor, at: [f32; 2], left: bool| {
        editor
            .input(&EditorInput { x: at[0], y: at[1], buttons: [left, false, false], shift: true, ..EditorInput::default() })
            .expect("input");
    };
    step(&mut editor, start, true);
    step(&mut editor, [start[0] + 40.0, start[1]], true);
    step(&mut editor, [start[0] + 80.0, start[1]], true);
    step(&mut editor, [start[0] + 80.0, start[1]], false);
    assert!((camera_target(&editor) - before).length() > 0.1);
}

#[test]
fn a_locked_pointer_drags_by_relative_motion_and_does_not_jump_at_the_edge() {
    let mut editor = editor();
    let yaw = editor.camera().yaw;
    let vp = editor.paint().viewport;
    let edge = [vp.x + 1.0, vp.y + vp.h * 0.65];
    let mut press = EditorInput { x: edge[0], y: edge[1], buttons: [false, true, false], motion: Some([0.0, 0.0]), ..EditorInput::default() };
    editor.input(&press).expect("press");
    assert!(editor.wants_pointer_lock(), "a camera drag asks for the lock");
    // The pointer sits at the edge; the motion goes on.
    for _ in 0..10 {
        press.motion = Some([-25.0, 0.0]);
        editor.input(&press).expect("drag");
    }
    let turned = editor.camera().yaw - yaw;
    assert!((turned + 250.0 * 0.008).abs() < 1.0e-4, "turned {turned}");
    // The release brings the pointer back with no motion: no jump.
    let release = EditorInput { x: 600.0, y: 300.0, ..EditorInput::default() };
    editor.input(&release).expect("release");
    assert!((editor.camera().yaw - yaw - turned).abs() < 1.0e-6);
    assert!(!editor.wants_pointer_lock());
}

#[test]
fn escape_releases_orbit_in_place() -> Result<(), String> {
    let mut editor = editor();
    let at = editor.project(Vec3::new(3., 0.5, 2.)).expect("solid on screen");
    click(&mut editor, at, 0);
    click(&mut editor, at, 150);
    for _ in 0..20 {
        frame(&mut editor, [10., 700.], false, 1000);
    }
    let before = editor.camera();
    let mut input = EditorInput { x: 100., y: 460., wheel: 1., now_ms: 1200, ..EditorInput::default() };
    editor.input(&input)?;
    let orbit = editor.camera();
    assert!(orbit.distance < before.distance);
    assert_eq!(orbit.target, before.target);
    editor.drive(r#"{"do":"camera","speed_mps":20}"#)?;
    input.wheel = 0.;
    input.walk = [1., 0., 0.];
    input.now_ms += 50;
    editor.input(&input)?;
    assert_eq!(editor.camera().target, orbit.target);
    assert!(editor.camera().yaw < orbit.yaw);
    let orbit = editor.camera();
    input.walk = [0.; 3];
    input.keys.push(EditorKey::Clear);
    editor.input(&input)?;
    assert_eq!(editor.camera(), orbit);
    input.keys.clear();
    input.buttons[1] = true;
    editor.input(&input)?;
    input.x += 90.;
    editor.input(&input)?;
    assert!(editor.camera().yaw > orbit.yaw);
    assert!((editor.camera().eye() - orbit.eye()).length() < 1e-5);
    Ok(())
}

#[test]
fn frame_key_and_a_single_click_leave_free_look_enabled() -> Result<(), String> {
    let mut editor = editor();
    let at = editor.project(Vec3::new(3., 0.5, 2.)).expect("solid on screen");
    click(&mut editor, at, 0);
    editor.input(&EditorInput { keys: vec![EditorKey::Frame], ..EditorInput::default() })?;
    assert!(editor.gliding());
    for _ in 0..20 {
        frame(&mut editor, [10., 700.], false, 1000);
    }
    let before = editor.camera();
    let mut drag = EditorInput { x: 92., y: 460., buttons: [false, true, false], ..EditorInput::default() };
    editor.input(&drag)?;
    drag.x += 50.;
    editor.input(&drag)?;
    assert!(editor.camera().yaw > before.yaw);
    assert!((editor.camera().eye() - before.eye()).length() < 1e-5);
    Ok(())
}

#[test]
fn settings_hide_lamp_picks_and_sun_icons_without_changing_lighting() -> Result<(), String> {
    let mut editor = editor();
    let lamp = editor.scene().light_handle(0).ok_or("lamp")?;
    let sun = editor.scene().light_handle(1).ok_or("sun")?;
    let before = editor.scene().light(0).clone();
    let at = editor.icon_pixel(lamp).ok_or("visible lamp")?;
    editor.drive(r#"{"do":"workspace","panel":"settings"}"#)?;
    let toggle = editor.debug_widgets().into_iter()
        .find(|widget| widget.text == "Light gizmos").ok_or("light gizmo setting")?;
    click(&mut editor, toggle.centre(), 0);
    assert!(!editor.light_gizmos());
    editor.drive(r#"{"do":"command","id":"viewport"}"#)?;
    assert!(editor.icon_pixel(sun).is_none());
    assert!(editor.icon_pixel(lamp).is_none());
    click(&mut editor, at, 500);
    assert!(!editor.selection().contains(&lamp));
    assert_eq!(editor.scene().light(0), &before);
    editor.drive(r#"{"do":"light_gizmos","enabled":true}"#)?;
    click(&mut editor, at, 1000);
    assert_eq!(editor.selection(), vec![lamp]);
    Ok(())
}
