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

//! Presented-picture antialiasing. The checks read the Vulkan draw, not a CPU bake.

use genos_render::{identity_pose, Antialias, Bounds, DrawKind, Object, Renderer, World};
use genos_scene::{viewport_uv, Camera, Floor, Light, Scene, Vec3};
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

fn silhouette_world(pixel: f32) -> World {
    let mut world = World::from_scene({
        let mut __scene = Scene::from_lists(
            Floor {
                position: Vec3::new(0.0, 0.0, 0.0),
                half_x: 8.0,
                half_z: 8.0,
                color: [0.0, 0.0, 0.0],
            },
            Vec::new(),
            Vec::new(),
            vec![Light {
                position: Vec3::new(0.0, 1.5, 1.5),
                color: [1.0, 1.0, 1.0],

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
        });
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [0.0, 1.2, 0.0],
            half: [3.0, 3.0, 3.0],
        },
        kind: DrawKind::Mesh {
            vertices: vec![[-1.2, 0.3, 0.0], [1.2, 0.3, 0.0], [0.0, 2.4, 0.0]].into(),
            normals: Default::default(),
            texcoords: Default::default(),
            color: [1.0, 1.0, 1.0],
            colors: Default::default(),
            pose: identity_pose(),
            emission: [0.0; 3],
            surface: None,
        },
    });
    let mut ribs = Vec::new();
    for i in -6..6 {
        let x = 1.4 + 4.0 * pixel * i as f32;
        let right = x + 2.0 * pixel;
        let a = [x, 1.0, 0.0];
        let b = [right, 1.0, 0.0];
        let c = [right, 1.5, 0.0];
        let d = [x, 1.5, 0.0];
        ribs.extend([a, b, c, a, c, d]);
    }
    let mut strips = world.objects.last().expect("silhouette").clone();
    if let DrawKind::Mesh { vertices, color, .. } = &mut strips.kind {
        *vertices = ribs.into();
        *color = [0.25; 3];
    }
    world.objects.push(strips);
    world
}

fn draw(window: &mut Window, renderer: &mut Renderer, world: &World, camera: &Camera) -> Vec<u8> {
    let _ = window.pump();
    renderer
        .draw(world, camera, true)
        .expect("draw")
        .expect("readback")
}

fn project(camera: &Camera, width: u32, height: u32, world: [f32; 3]) -> (i32, i32) {
    let aspect = width as f32 / height as f32;
    let uv = viewport_uv(camera, aspect, world).expect("point is on screen");
    let x = (uv[0] * width as f32).round() as i32;
    let y = (uv[1] * height as f32).round() as i32;
    (x, y)
}

fn channels(pixels: &[u8], width: u32, x: i32, y: i32) -> [u8; 3] {
    let index = ((y as u32 * width + x as u32) * 4) as usize;
    [pixels[index], pixels[index + 1], pixels[index + 2]]
}

fn step_between(a: [u8; 3], b: [u8; 3]) -> u32 {
    a[0].abs_diff(b[0])
        .max(a[1].abs_diff(b[1]))
        .max(a[2].abs_diff(b[2])) as u32
}

fn max_adjacent_step(pixels: &[u8], width: u32, x0: i32, y0: i32, x1: i32, y1: i32) -> u32 {
    let mut max = 0u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let here = channels(pixels, width, x, y);
            if x + 1 < x1 {
                max = max.max(step_between(here, channels(pixels, width, x + 1, y)));
            }
            if y + 1 < y1 {
                max = max.max(step_between(here, channels(pixels, width, x, y + 1)));
            }
        }
    }
    max
}

fn window_around(x: i32, y: i32, width: u32, height: u32, radius: i32) -> (i32, i32, i32, i32) {
    let x0 = (x - radius).clamp(1, width as i32 - 2);
    let y0 = (y - radius).clamp(1, height as i32 - 2);
    let x1 = (x + radius).clamp(x0 + 2, width as i32 - 1);
    let y1 = (y + radius).clamp(y0 + 2, height as i32 - 1);
    (x0, y0, x1, y1)
}

fn neighborhood_step(pixels: &[u8], width: u32, x: i32, y: i32) -> u32 {
    max_adjacent_step(pixels, width, x - 1, y - 1, x + 2, y + 2)
}

fn max_delta(a: &[u8], b: &[u8], width: u32, x0: i32, y0: i32, x1: i32, y1: i32) -> u32 {
    let mut max = 0u32;
    for y in y0..y1 {
        for x in x0..x1 {
            max = max.max(step_between(
                channels(a, width, x, y),
                channels(b, width, x, y),
            ));
        }
    }
    max
}

#[test]
fn the_picture_switches_filters_and_off_matches_again() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let width = renderer.width();
    let height = renderer.height();
    // Offset by half a pixel so the tip lands on a sample.
    let depth = 4.0;
    let half_pixel = depth * Camera::new(0.0, depth, 0.0).view_tan / height as f32;
    let world = silhouette_world(2.0 * half_pixel);
    let camera = Camera::new(half_pixel, depth, 0.0);
    assert_eq!(renderer.antialias(), Antialias::Off);

    let _warmup = draw(window, renderer, &world, &camera);
    let off = draw(window, renderer, &world, &camera);

    let edge = [-0.6, 1.35, 0.0];
    let (edge_x, edge_y) = project(&camera, width, height, edge);
    let (x0, y0, x1, y1) = window_around(edge_x, edge_y, width, height, 18);
    let off_step = max_adjacent_step(&off, width, x0, y0, x1, y1);

    let face = [0.0, 1.0, 0.0];
    let (face_x, face_y) = project(&camera, width, height, face);
    let face_step = neighborhood_step(&off, width, face_x, face_y);
    let face_pixel = channels(&off, width, face_x, face_y);
    let apart = (face_x - edge_x).abs().max((face_y - edge_y).abs());
    println!(
        "aa picture off_step={off_step} face_step={face_step} face={face_pixel:?} edge=({edge_x},{edge_y}) face=({face_x},{face_y}) apart={apart} size={width}x{height}"
    );
    assert!(
        off_step >= 16,
        "the silhouette is not a hard step: {off_step} at ({edge_x},{edge_y})"
    );
    assert!(
        face_step <= 2,
        "the face interior is not flat: step {face_step} pixel {face_pixel:?}"
    );
    let face_sum = face_pixel
        .iter()
        .map(|channel| *channel as u32)
        .sum::<u32>();
    assert!(face_sum >= 40, "the face is dark: {face_pixel:?}");
    assert!(apart >= 24, "the face sample sits on the silhouette");
    assert!(face_x > 8 && face_y > 8 && face_x < width as i32 - 8 && face_y < height as i32 - 8);

    renderer.set_antialias(Antialias::Fxaa);
    let fxaa = draw(window, renderer, &world, &camera);
    // The tip narrows to a single bright sample between dark neighbours.
    let (tx, ty) = project(&camera, width, height, [0.0, 2.4, 0.0]);
    let (left, top, right, bottom) = window_around(tx, ty, width, height, 8);
    let mut thin = 0;
    let mut reduction = 0;
    for y in top..bottom {
        for x in left + 1..right - 1 {
            let center = channels(&off, width, x, y)[0];
            let side = channels(&off, width, x - 1, y)[0].max(channels(&off, width, x + 1, y)[0]);
            if center.saturating_sub(side) > 100 {
                thin += 1;
                reduction += i32::from(center) - i32::from(channels(&fxaa, width, x, y)[0]);
            }
        }
    }
    assert!(thin > 0, "the tip must produce a one-pixel highlight");
    assert!(reduction > 50 * thin, "thin highlights still have full contrast");
    let (rx, ry) = project(&camera, width, height, [1.4, 1.25, 0.0]);
    let stripe_step = |image: &[u8]| max_adjacent_step(image, width, rx - 16, ry - 4, rx + 16, ry + 4);
    let raw = stripe_step(&off);
    let filtered = stripe_step(&fxaa);
    assert!(raw > 20 && filtered > 0 && filtered * 2 < raw, "rib contrast {raw} -> {filtered}");
    let moved = draw(window, renderer, &world, &Camera::new(0.0, 4.0, 0.15));
    assert!(moved != fxaa);
    assert!(draw(window, renderer, &world, &camera) == fxaa, "previous view left a trail");
    renderer.set_antialias(Antialias::Off);
    let again = draw(window, renderer, &world, &camera);

    let fxaa_step = max_adjacent_step(&fxaa, width, x0, y0, x1, y1);
    let fxaa_face = max_delta(
        &off,
        &fxaa,
        width,
        face_x - 2,
        face_y - 2,
        face_x + 3,
        face_y + 3,
    );
    println!("aa picture fxaa_step={fxaa_step} fxaa_face={fxaa_face}");
    assert!(
        fxaa_step < off_step,
        "FXAA did not soften the silhouette: {fxaa_step} vs {off_step}"
    );
    assert!(fxaa_face <= 8, "FXAA changed the flat face by {fxaa_face}");
    assert_eq!(
        again, off,
        "off after a filter did not match the first off picture"
    );
}
