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

//! The camera frame applies a lighting-panel picture press before the draw.

use genos_render::{
    identity_pose, Antialias, Bounds, DrawKind, Object, Renderer, ScreenRect, World,
};
use genos_scene::{viewport_uv, Camera, Floor, Light, Scene, Vec3};
use genos_ui::{apply_frame_action, id, lighting_frame, PictureMode, Pointer, State};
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

fn silhouette_world() -> World {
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
    world
}

fn draw(window: &mut Window, renderer: &mut Renderer, world: &World, camera: &Camera) -> Vec<u8> {
    let _ = window.pump();
    renderer
        .draw(world, camera, true)
        .expect("draw")
        .expect("readback")
}

fn press_mode(mode_id: u32) -> PictureMode {
    let camera = Camera::opening();
    let lamp = Some([0.0, 4.0, 0.0]);
    let mut state = State::default();
    let idle = lighting_frame(
        &mut state,
        [1280.0, 720.0],
        &camera,
        lamp,
        Pointer::at(0.0, 0.0, false),
    );
    let button = idle
        .shown
        .iter()
        .find(|item| item.id == mode_id)
        .expect("picture control");
    let mut state = State::default();
    let press = lighting_frame(
        &mut state,
        [1280.0, 720.0],
        &camera,
        lamp,
        Pointer::at(
            button.rect.x + button.rect.w * 0.5,
            button.rect.y + button.rect.h * 0.5,
            true,
        ),
    );
    assert!(!press.look_capture, "a picture press captured look");
    let action = press.actions.first().copied().expect("picture action");
    let mut scene = {
        let mut __scene = Scene::from_lists(
            Floor {
                position: Vec3::new(0.0, 0.0, 0.0),
                half_x: 1.0,
                half_z: 1.0,
                color: [0.0, 0.0, 0.0],
            },
            Vec::new(),
            Vec::new(),
            vec![Light {
                position: Vec3::new(0.0, 4.0, 0.0),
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
        };
    apply_frame_action(&mut scene, action).expect("picture mode")
}

fn wait_ready(window: &mut Window, renderer: &mut Renderer, world: &World, camera: &Camera) {
    if !world.scene.lighting.cone.enabled {
        let _warmup = draw(window, renderer, world, camera);
        return;
    }
    let mut ready = false;
    for _ in 0..3000 {
        let _ = draw(window, renderer, world, camera);
        let stats = renderer.cone_stats().expect("cone stats");
        if stats.first().is_some_and(|s| s.probes > 0) && renderer.cone_field_fine() {
            ready = true;
            break;
        }
    }
    assert!(ready, "the cone field never became resident");
}

#[test]
fn the_panel_press_selects_the_next_picture() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let world = silhouette_world();
    let camera = Camera::new(0.0, 4.0, 0.0);
    assert_eq!(renderer.antialias(), Antialias::Off);
    wait_ready(window, renderer, &world, &camera);
    let off = draw(window, renderer, &world, &camera);

    let selected = press_mode(id::AA_FXAA);
    assert_eq!(selected, PictureMode::Fxaa);
    renderer.set_antialias(Antialias::from_picture(selected.code()));
    let from_press = draw(window, renderer, &world, &camera);
    renderer.set_antialias(Antialias::Fxaa);
    let explicit = draw(window, renderer, &world, &camera);
    assert_eq!(from_press, explicit, "the panel press did not select FXAA");
    assert_ne!(from_press, off, "FXAA left the unfiltered picture");

    let selected = press_mode(id::AA_OFF);
    assert_eq!(selected, PictureMode::Off);
    renderer.set_antialias(Antialias::from_picture(selected.code()));
    let restored = draw(window, renderer, &world, &camera);
    assert_eq!(restored, off, "off did not restore the unfiltered picture");

    let width = renderer.width();
    let height = renderer.height();
    let aspect = width as f32 / height as f32;
    let uv = viewport_uv(&camera, aspect, [-0.6, 1.35, 0.0]).expect("edge on screen");
    let x = (uv[0] * width as f32).round() as i32;
    let y = (uv[1] * height as f32).round() as i32;
    let mut changed = false;
    for dy in -12..12 {
        for dx in -12..12 {
            let px = x + dx;
            let py = y + dy;
            if px < 0 || py < 0 || px >= width as i32 || py >= height as i32 {
                continue;
            }
            let index = ((py as u32 * width + px as u32) * 4) as usize;
            if from_press[index..index + 4] != off[index..index + 4] {
                changed = true;
            }
        }
    }
    assert!(changed, "FXAA did not change the silhouette");

    let (overlay, panel) = panel_overlay(width as f32, height as f32);
    renderer.set_antialias(Antialias::Off);
    let off_ui = draw_overlay(window, renderer, &world, &camera, &overlay);
    renderer.set_antialias(Antialias::from_picture(PictureMode::Fxaa.code()));
    let fxaa_ui = draw_overlay(window, renderer, &world, &camera, &overlay);
    let off_panel = rect_bytes(&off_ui, width, panel);
    assert_eq!(
        rect_bytes(&fxaa_ui, width, panel),
        off_panel,
        "FXAA changed the panel"
    );
    assert!(
        off_panel.iter().any(|byte| *byte != 0),
        "the panel is missing"
    );
    println!("aa camera path press matched FXAA and off restored the picture");
}

fn panel_overlay(width: f32, height: f32) -> (Vec<ScreenRect>, genos_ui::Rect) {
    let mut state = State::default();
    let frame = lighting_frame(
        &mut state,
        [width, height],
        &Camera::opening(),
        Some([0.0, 4.0, 0.0]),
        Pointer::at(0.0, 0.0, false),
    );
    let panel = frame
        .shown
        .iter()
        .find(|item| item.id == id::PANEL)
        .expect("panel")
        .rect;
    let overlay = frame
        .paints
        .iter()
        .map(|paint| ScreenRect {
            x: paint.x,
            y: paint.y,
            w: paint.w,
            h: paint.h,
            color: paint.color,
        })
        .collect();
    (overlay, panel)
}

fn draw_overlay(
    window: &mut Window,
    renderer: &mut Renderer,
    world: &World,
    camera: &Camera,
    overlay: &[ScreenRect],
) -> Vec<u8> {
    let _ = window.pump();
    renderer
        .draw_with_overlay(world, camera, overlay, true, false)
        .expect("draw")
        .expect("readback")
}

fn rect_bytes(pixels: &[u8], width: u32, rect: genos_ui::Rect) -> Vec<u8> {
    let x0 = rect.x.round().max(0.0) as u32;
    let y0 = rect.y.round().max(0.0) as u32;
    let x1 = (rect.x + rect.w).round().max(0.0) as u32;
    let y1 = (rect.y + rect.h).round().max(0.0) as u32;
    let mut out = Vec::new();
    for y in y0..y1 {
        let start = ((y * width + x0) * 4) as usize;
        let end = ((y * width + x1) * 4) as usize;
        out.extend_from_slice(&pixels[start..end]);
    }
    out
}
