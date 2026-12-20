#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]

use genos_scene::{
    transform_point, update, view_proj, viewport_uv, Actions, Camera, Floor, LightingSettings,
    Scene, Vec3, CAMERA_HEIGHT, PITCH_LIMIT,
};
use std::f32::consts::FRAC_PI_2;

fn tick(camera: &mut Camera, actions: &Actions, dt: f32) {
    let mut scene = {
        let mut __scene = Scene::from_lists(
            Floor {
                position: Vec3::ZERO,
                half_x: 1.0,
                half_z: 1.0,
                color: [1.0, 1.0, 1.0],
            },
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        __scene.ceiling = None;
        __scene.sky = None;
        __scene.lighting = LightingSettings::default();
        __scene.debug = genos_scene::DebugSettings::default();
        __scene.fps_counter = genos_scene::FpsCounterSettings::default();
        __scene.event_loop = genos_scene::EventLoopSettings::default();
        __scene.reflections = genos_scene::ReflectionSettings::default();
        __scene.hdr = genos_scene::HdrSettings::legacy_bytes();
        __scene.fog = genos_scene::FogSettings::default();
        __scene.menu = genos_scene::MenuSettings::default();
        __scene.particles = genos_scene::ParticleSettings::default();
        __scene
        };
    update(camera, &mut scene, actions, dt);
}

fn cold() -> Camera {
    Camera::new(0.0, 8.0, 0.0)
}

fn on_open_floor(x: f32, z: f32, yaw: f32) -> Camera {
    let scene = genos_scene::load_path(std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/camera/scene.rhai"
    )))
    .unwrap();
    let mut camera = Camera::new(x, z, yaw);
    camera.attach_scene(&scene);
    camera
}

fn eye_near_rest(camera: &Camera) {
    let error = (camera.position.y - CAMERA_HEIGHT).abs();
    assert!(error < 0.05, "eye y {} error {error}", camera.position.y);
}

#[test]
fn forward_back_and_strafe_follow_yaw_near_eye_height() {
    let mut camera = on_open_floor(-6.0, 6.0, 0.0);
    tick(
        &mut camera,
        &Actions {
            forward: 1.0,
            ..Actions::default()
        },
        0.5,
    );
    eye_near_rest(&camera);
    assert!(camera.position.z < 6.0, "yaw 0 faces -Z");
    let z_after_forward = camera.position.z;

    tick(
        &mut camera,
        &Actions {
            forward: -1.0,
            ..Actions::default()
        },
        0.5,
    );
    assert!(camera.position.z > z_after_forward);
    eye_near_rest(&camera);

    let mut strafe = on_open_floor(-6.0, 6.0, 0.0);
    tick(
        &mut strafe,
        &Actions {
            strafe: 1.0,
            ..Actions::default()
        },
        0.5,
    );
    assert!(strafe.position.x > -6.0, "D moves toward +X");
    eye_near_rest(&strafe);

    let mut left = on_open_floor(-6.0, 6.0, 0.0);
    tick(
        &mut left,
        &Actions {
            strafe: -1.0,
            ..Actions::default()
        },
        0.25,
    );
    assert!(left.position.x < -6.0);
}

#[test]
fn mouse_and_right_stick_change_yaw_and_pitch_and_pitch_clamps() {
    let mut camera = cold();
    tick(
        &mut camera,
        &Actions {
            capture_click: true,
            mouse_dx: 40.0,
            mouse_dy: -20.0,
            ..Actions::default()
        },
        0.016,
    );
    assert!(camera.captured);
    assert!(camera.yaw > 0.0);
    assert!(camera.pitch > 0.0);

    let yaw_before_stick = camera.yaw;
    let pitch_before_stick = camera.pitch;
    tick(
        &mut camera,
        &Actions {
            look_x: 1.0,
            look_y: 1.0,
            ..Actions::default()
        },
        0.2,
    );
    assert!(camera.yaw > yaw_before_stick);
    assert!(camera.pitch > pitch_before_stick);

    tick(
        &mut camera,
        &Actions {
            capture_click: true,
            mouse_dy: -100_000.0,
            ..Actions::default()
        },
        0.016,
    );
    assert!((camera.pitch - PITCH_LIMIT).abs() < 1.0e-4);
    assert!(camera.pitch < FRAC_PI_2);

    tick(
        &mut camera,
        &Actions {
            capture_click: true,
            mouse_dy: 100_000.0,
            ..Actions::default()
        },
        0.016,
    );
    assert!((camera.pitch + PITCH_LIMIT).abs() < 1.0e-4);
    assert!(camera.pitch > -FRAC_PI_2);
}

#[test]
fn first_click_captures_and_escape_releases() {
    let mut camera = cold();
    assert!(!camera.captured);
    tick(
        &mut camera,
        &Actions {
            capture_click: true,
            ..Actions::default()
        },
        0.016,
    );
    assert!(camera.captured);
    let yaw = camera.yaw;
    tick(
        &mut camera,
        &Actions {
            escape: true,
            mouse_dx: 80.0,
            ..Actions::default()
        },
        0.016,
    );
    assert!(!camera.captured);
    assert_eq!(camera.yaw, yaw);
}

#[test]
fn a_point_in_front_of_the_camera_lands_in_vulkan_clip() {
    let camera = cold();
    let vp = view_proj(&camera, 16.0 / 9.0);
    let clip = transform_point(&vp, [0.0, CAMERA_HEIGHT, 6.0]);
    assert!(clip[3] > 0.0);
    let ndc_z = clip[2] / clip[3];
    assert!(ndc_z > 0.0 && ndc_z < 1.0, "ndc z {ndc_z}");
}

#[test]
fn the_opening_view_puts_the_floor_low_and_the_corner_on_the_right() {
    let aspect = 16.0 / 9.0;
    let camera = Camera::opening();
    let floor = [0.0, 0.6, 0.0];
    let floor_clip = transform_point(&view_proj(&camera, aspect), floor);
    assert!(floor_clip[3] > 0.0, "floor is behind the camera");
    let floor_ndc_y = floor_clip[1] / floor_clip[3];
    assert!(
        floor_ndc_y > 0.0,
        "floor below the eye must sit in the lower half, ndc y {floor_ndc_y}"
    );
    let floor_uv = viewport_uv(&camera, aspect, floor).unwrap();
    assert!(floor_uv[1] > 0.5, "viewport v {floor_uv:?}");

    let corner = [6.0, 1.0, 5.0];
    let corner_clip = transform_point(&view_proj(&camera, aspect), corner);
    assert!(corner_clip[3] > 0.0, "corner is behind the camera");
    let corner_ndc_x = corner_clip[0] / corner_clip[3];
    assert!(
        corner_ndc_x > 0.0,
        "the corner must be screen-right, ndc x {corner_ndc_x}"
    );
    let corner_uv = viewport_uv(&camera, aspect, corner).unwrap();
    assert!(corner_uv[0] > 0.5, "viewport u {corner_uv:?}");

    let yaw0 = Camera::new(0.0, 8.0, 0.0);
    let strafe_right = [1.5, CAMERA_HEIGHT, 6.0];
    let strafe_clip = transform_point(&view_proj(&yaw0, aspect), strafe_right);
    assert!(strafe_clip[3] > 0.0);
    let strafe_ndc_x = strafe_clip[0] / strafe_clip[3];
    assert!(
        strafe_ndc_x > 0.0,
        "strafe toward +X must be screen-right, ndc x {strafe_ndc_x}"
    );
    eprintln!("ndc floor_y={floor_ndc_y:.3} corner_x={corner_ndc_x:.3} strafe_x={strafe_ndc_x:.3}");
}

#[test]
fn rolled_camera_keeps_aim_and_turns_the_visible_horizon() {
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::ZERO, 0.7, -0.3);
    let (right, _, forward) = camera.basis();
    let point = forward * 4.0 + right;
    for roll in [-0.5_f32, 0.5, 0.0] {
        camera.roll = roll;
        let uv = viewport_uv(&camera, 1.0, [point.x, point.y, point.z]).unwrap();
        assert!((uv[1] - 0.5 - (uv[0] - 0.5) * roll.tan()).abs() < 1e-5);
        let center = viewport_uv(&camera, 1.0, [forward.x, forward.y, forward.z]).unwrap();
        assert!(center.iter().all(|v| (v - 0.5).abs() < 1e-5));
    }
}
