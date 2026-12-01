#![cfg_attr(
    test,
    expect(
        clippy::as_conversions,
        reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md"
    )
)]
#![cfg_attr(
    test,
    expect(
        clippy::cast_lossless,
        reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
    )
)]
#![cfg_attr(
    test,
    expect(
        clippy::cast_possible_truncation,
        reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
    )
)]
#![cfg_attr(
    test,
    expect(
        clippy::cast_possible_wrap,
        reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
    )
)]
#![cfg_attr(
    test,
    expect(
        clippy::cast_precision_loss,
        reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
    )
)]
#![cfg_attr(
    test,
    expect(
        clippy::cast_sign_loss,
        reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
    )
)]
#![cfg_attr(
    test,
    expect(clippy::expect_used, reason = "a test aborts when a fixture fails")
)]
#![cfg_attr(
    test,
    expect(
        clippy::redundant_closure_for_method_calls,
        reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
    )
)]
#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]

//! Every surface type is opaque through the same visibility path: a lamp on the far
//! side of a floor, roof, wall, box or cylinder lights nothing on the near side,
//! neither directly nor through a bounce. And a moving solid shades with where it is
//! now: a turning box's faces never test as inside where the box stood before.

use genos_render::{Renderer, World};
use genos_scene::{viewport_uv, Camera, Ceiling, Floor, Light, Scene, Shape, Solid, Vec3, Wall};
use genos_window::Window;

fn open() -> (
    std::sync::MutexGuard<'static, ()>,
    genos_window::Lifecycle<Renderer>,
) {
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = GPU.lock().unwrap_or_else(|err| err.into_inner());
    let mut window = Window::open_proof(1280, 720).expect("proof window");
    let frame = window.pump();
    let (renderer, permit) =
        Renderer::open(window.display, window.surface, frame.width, frame.height)
            .expect("renderer");
    (
        guard,
        genos_window::Lifecycle::new(window, renderer, permit),
    )
}

fn draw(window: &mut Window, renderer: &mut Renderer, world: &World, camera: &Camera) -> Vec<u8> {
    let _ = window.pump();
    renderer
        .draw(world, camera, true)
        .expect("draw")
        .expect("readback")
}

fn sample(pixels: &[u8], width: u32, height: u32, camera: &Camera, world: [f32; 3]) -> f32 {
    let aspect = width as f32 / height as f32;
    let uv = viewport_uv(camera, aspect, world).expect("point is on screen");
    assert!(
        (0.01..0.99).contains(&uv[0]) && (0.01..0.99).contains(&uv[1]),
        "{world:?} is off screen at {uv:?}"
    );
    let x = (uv[0] * width as f32).round() as i32;
    let y = (uv[1] * height as f32).round() as i32;
    let mut sum = 0.0;
    let mut count = 0.0;
    for dy in -2..=2 {
        for dx in -2..=2 {
            let (px, py) = (x + dx, y + dy);
            if px < 0 || py < 0 || px >= width as i32 || py >= height as i32 {
                continue;
            }
            let i = ((py as u32 * width + px as u32) * 4) as usize;
            sum += pixels[i] as f32 + pixels[i + 1] as f32 + pixels[i + 2] as f32;
            count += 1.0;
        }
    }
    sum / count
}

fn lamp(x: f32, y: f32, z: f32) -> Light {
    Light {
        position: Vec3::new(x, y, z),
        color: [8.0, 8.0, 8.0],
        direction: Vec3::ZERO,
    }
}

fn wall(x: f32, z: f32, width: f32, depth: f32, height: f32) -> Wall {
    Wall {
        base: 0.0,
        position: Vec3::new(x, 0.0, z),
        half_x: width * 0.5,
        half_z: depth * 0.5,
        height,
        color: [1.0, 1.0, 1.0],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    }
}

fn solid(shape: Shape, size: f32, height: f32) -> Solid {
    Solid {
        shape,
        position: Vec3::new(0.0, 0.0, 0.0),
        size,
        height,
        color: [1.0, 1.0, 1.0],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    }
}

fn floor(half: f32) -> Floor {
    Floor {
        position: Vec3::new(0.0, 0.0, 0.0),
        half_x: half,
        half_z: half,
        color: [1.0, 1.0, 1.0],
    }
}

/// Draw the scene with the hidden lamp and with a control lamp the camera side sees.
/// Every sample must be black with the hidden lamp and the control must light the first.
#[allow(
    clippy::disallowed_methods,
    reason = "a binary or harness reads the environment and passes the value down. docs/LINT_RULES.md"
)]
fn check(
    label: &str,
    scene: Scene,
    hidden: Light,
    control: Light,
    camera: &Camera,
    points: &[[f32; 3]],
) {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let width = renderer.width();
    let height = renderer.height();
    let mut dark = scene.clone();
    dark.set_lights(vec![hidden]);
    let dark_px = draw(window, renderer, &World::from_scene(dark), camera);
    if let Ok(dir) = std::env::var("OCC_DUMP") {
        let mut rgb = Vec::new();
        for px in dark_px.chunks(4) {
            rgb.extend_from_slice(&[px[2], px[1], px[0]]);
        }
        let mut file = format!("P6\n{width} {height}\n255\n").into_bytes();
        file.extend(rgb);
        std::fs::write(format!("{dir}/{label}.ppm"), file).unwrap();
    }
    for point in points {
        let value = sample(&dark_px, width, height, camera, *point);
        assert!(
            value < 3.0,
            "{label}: a hidden lamp lit {point:?} ({value})"
        );
    }
    let mut lit = scene;
    lit.set_lights(vec![control]);
    let lit_px = draw(window, renderer, &World::from_scene(lit), camera);
    let value = sample(&lit_px, width, height, camera, points[0]);
    assert!(
        value > 60.0,
        "{label}: the control lamp left {:?} dark ({value})",
        points[0]
    );
}

#[test]
fn a_lamp_under_the_floor_lights_nothing_above_it() {
    let scene = genos_scene::load_path(std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/camera/scene.rhai"
    )))
    .expect("shipped scene");
    let mut camera = Camera::new(0.0, -4.0, std::f32::consts::PI);
    camera.pitch = -0.3;
    check(
        "floor",
        scene,
        lamp(0.0, -0.5, 0.0),
        lamp(0.0, 3.0, 0.0),
        &camera,
        &[
            [1.5, 0.0, -1.5],
            [-1.2, 0.0, -1.8],
            [0.0, 0.6, -0.76],
            [1.79, 0.6, -1.4],
            [-3.0, 0.6, 1.29],
            [0.0, 1.6, 4.79],
        ],
    );
}

#[test]
fn a_lamp_sealed_in_walls_under_a_roof_lights_nothing_outside() {
    let walls = vec![
        wall(0.0, -1.1, 2.4, 0.2, 2.6),
        wall(0.0, 1.1, 2.4, 0.2, 2.6),
        wall(-1.1, 0.0, 0.2, 2.4, 2.6),
        wall(1.1, 0.0, 0.2, 2.4, 2.6),
    ];
    let scene = {
        let mut __scene = Scene::from_lists(floor(6.0), walls, Vec::new(), Vec::new());
        __scene.ceiling = Some(Ceiling {
            height: 2.6,
            color: [1.0, 1.0, 1.0],
        });
        __scene.sky = None;
        __scene.lighting = genos_scene::LightingSettings::default();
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
    let mut camera = Camera::new(0.4, -4.5, std::f32::consts::PI);
    camera.pitch = 0.1;
    check(
        "wall and roof",
        scene,
        lamp(0.0, 1.3, 0.0),
        lamp(0.0, 1.3, -3.0),
        &camera,
        &[
            [0.3, 1.3, -1.21],
            [-1.7, 0.0, 0.5],
            [1.7, 0.0, 0.5],
            [0.0, 2.6, -2.5],
        ],
    );
}

#[test]
fn a_lamp_above_the_roof_lights_nothing_under_it() {
    let scene = {
        let mut __scene = Scene::from_lists(
            floor(6.0),
            vec![wall(0.0, 3.0, 6.0, 0.4, 2.6)],
            Vec::new(),
            Vec::new(),
        );
        __scene.ceiling = Some(Ceiling {
            height: 2.6,
            color: [1.0, 1.0, 1.0],
        });
        __scene.sky = None;
        __scene.lighting = genos_scene::LightingSettings::default();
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
    let mut camera = Camera::new(0.0, -3.0, std::f32::consts::PI);
    camera.pitch = 0.05;
    check(
        "roof",
        scene,
        lamp(0.0, 4.0, 0.0),
        lamp(0.0, 2.0, 0.0),
        &camera,
        &[[0.0, 1.3, 2.79], [-0.8, 0.0, 1.5], [0.0, 2.6, 0.5]],
    );
}

#[test]
fn a_lamp_inside_a_box_lights_nothing_outside() {
    let scene = {
        let mut __scene = Scene::from_lists(
            floor(6.0),
            vec![wall(0.0, 3.0, 6.0, 0.4, 3.0)],
            vec![solid(Shape::Square, 1.5, 1.2)],
            Vec::new(),
        );
        __scene.ceiling = None;
        __scene.sky = None;
        __scene.lighting = genos_scene::LightingSettings::default();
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
    let mut camera = Camera::new(0.0, -4.0, std::f32::consts::PI);
    camera.pitch = -0.2;
    check(
        "box",
        scene,
        lamp(0.0, 0.6, 0.0),
        lamp(0.0, 3.0, -1.5),
        &camera,
        &[[1.5, 0.0, -1.5], [-1.4, 0.0, -1.0], [0.0, 1.0, 2.79]],
    );
}

#[test]
fn a_lamp_inside_a_cylinder_lights_nothing_outside_even_over_its_cap() {
    let scene = {
        let mut __scene = Scene::from_lists(
            floor(6.0),
            vec![wall(2.0, 0.0, 0.4, 6.0, 3.0)],
            vec![solid(Shape::Circle, 1.4, 1.2)],
            Vec::new(),
        );
        __scene.ceiling = None;
        __scene.sky = None;
        __scene.lighting = genos_scene::LightingSettings::default();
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
    let mut camera = Camera::new(-0.5, -4.0, 2.7);
    camera.pitch = 0.0;
    check(
        "cylinder",
        scene,
        lamp(0.0, 1.1, 0.0),
        lamp(0.0, 2.2, 0.0),
        &camera,
        &[[1.79, 2.0, 0.0], [1.79, 1.6, -0.6], [1.0, 0.0, -1.2]],
    );
}

/// A box turns 5 degrees a frame in front of a lamp, the picture read back live (no
/// waiting for the light builds). Every face the camera and the lamp see stays lit:
/// the picture must shade the box where it rasterizes it, not where it stood when the
/// last light build began (inside that box a face gets no light at all).
#[test]
fn a_turning_box_keeps_its_faces_lit_every_frame() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let width = renderer.width();
    let height = renderer.height();
    let scene = {
        let mut __scene = Scene::from_lists(
            floor(6.0),
            Vec::new(),
            vec![solid(Shape::Square, 1.0, 1.0)],
            vec![Light {
                position: Vec3::new(0.0, 2.0, -3.0),
                color: [0.6, 0.6, 0.6],
                direction: Vec3::ZERO,
            }],
        );
        __scene.ceiling = None;
        __scene.sky = None;
        __scene.lighting = genos_scene::LightingSettings::default();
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
    let mut world = World::from_scene(scene);
    let mut camera = Camera::new(0.0, -4.0, std::f32::consts::PI);
    camera.pitch = -0.15;
    let eye = [0.0f32, -4.0];
    for step in 0..=36 {
        let yaw = (step as f32 * 5.0).to_radians();
        let handle = world.scene.solid_handle(0).expect("solid");
        world
            .scene
            .set_rotation(handle, genos_scene::Quat::from_axis_angle(genos_scene::Vec3::Y, yaw))
            .expect("turn");
        let pixels = draw(window, renderer, &world, &camera);
        let (s, c) = yaw.sin_cos();
        // The four side faces: outward normals local -Z, +X, +Z, -X turned by yaw
        // (+X goes to (cos, 0, -sin)).
        for normal in [[-s, -c], [c, -s], [s, c], [-c, s]] {
            let center = [normal[0] * 0.5, normal[1] * 0.5];
            let facing = normal[0] * (eye[0] - center[0]) + normal[1] * (eye[1] - center[1]);
            if facing < 1.0 {
                continue;
            }
            // Across the face (inset from its edges) at three heights.
            let along = [-normal[1], normal[0]];
            for across in [-0.3f32, 0.0, 0.3] {
                for y in [0.25f32, 0.5, 0.75] {
                    let point = [
                        center[0] + along[0] * across,
                        y,
                        center[1] + along[1] * across,
                    ];
                    let value = sample(&pixels, width, height, &camera, point);
                    assert!(
                        value > 60.0,
                        "yaw {:.0}: the face toward {normal:?} is dark at {point:?} ({value})",
                        yaw.to_degrees()
                    );
                }
            }
        }
    }
}
