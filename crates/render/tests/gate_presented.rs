#![cfg_attr(
    test,
    expect(clippy::expect_used, reason = "a test aborts when a fixture fails")
)]

//! Picture gates must read the presented frame, and must go red when their
//! production guard is knocked out (`scripts/ci-gate-knockout.sh`).
//!
//! The first two are the compose halves of `the_bounce_adds_light_to_the_direct_view`
//! in `lighting_frame.rs`.

#[path = "common/card.rs"]
mod card;
mod common;

use common::PresentedFrame;
use genos_render::{
    DebugView, FinishTexel, Renderer, ViewMode, World, BOUNCE_IN_COMPOSE, DIRECT_IN_COMPOSE,
    RUNTIME_FINISH,
};
use genos_scene::{Camera, Scene};
use genos_window::Window;

fn open() -> (
    std::sync::MutexGuard<'static, ()>,
    genos_window::Lifecycle<Renderer>,
) {
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = GPU
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut window = Window::open_proof(320, 180).expect("proof window");
    let frame = window.pump();
    let (renderer, permit) =
        Renderer::open(window.display, window.surface, frame.width, frame.height)
            .expect("renderer");
    (
        guard,
        genos_window::Lifecycle::new(window, renderer, permit),
    )
}

fn shipped_hall() -> World {
    let scene: Scene = genos_scene::load_path(std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/camera/scene.rhai"
    )))
    .expect("shipped scene");
    World::from_scene(scene)
}

/// Frames drawn after a cache reset before a capture is graded.
///
/// Level 0 traces one of four direction sets per frame (`lighting_frame() % 4`)
/// and upper cells refresh on `(key + frame) % 4`. After three frames one set
/// was still empty, and which one depended on the frame the reset landed on:
/// two bounce-only captures differed by up to 0.71% on lavapipe, against the
/// 1% the knocked-out direct gate must stay under. Sixteen frames, four turns
/// of both schedules, kept four captures at any start phase within 0.10%.
const SETTLE_FRAMES: usize = 16;

fn wait_cone_ready(
    window: &mut Window,
    renderer: &mut Renderer,
    world: &World,
    camera: &Camera,
) {
    if !world.scene.lighting.cone.enabled {
        return;
    }
    let mut ready = false;
    for _ in 0..3000 {
        let _ = PresentedFrame::from_draw(window, renderer, world, camera);
        let stats = renderer.cone_stats().expect("cone stats");
        if stats.first().is_some_and(|s| s.probes > 0) && renderer.cone_field_fine() {
            ready = true;
            break;
        }
    }
    assert!(ready, "the cone field never became resident");
}

fn settled(
    window: &mut Window,
    renderer: &mut Renderer,
    world: &World,
    camera: &Camera,
    view: DebugView,
) -> PresentedFrame {
    renderer.set_debug_view(view);
    if world.scene.lighting.cone.enabled {
        wait_cone_ready(window, renderer, world, camera);
    } else {
        renderer.reset_lighting_cache();
    }
    let mut frame = None;
    for _ in 0..SETTLE_FRAMES {
        frame = Some(PresentedFrame::from_draw(window, renderer, world, camera));
    }
    frame.expect("settled frame")
}

fn adds_at_least_one_percent(full: u64, part: u64) -> bool {
    full > part && (full - part) * 100 > part
}

/// Direct lamp and sun light is in the presented frame. This fails when
/// `direct_in_compose` is knocked out (compose is bounce only).
#[test]
fn the_direct_light_is_in_the_presented_frame() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let world = shipped_hall();
    let camera = Camera::opening();
    let bounce = settled(
        window,
        renderer,
        &world,
        &camera,
        DebugView {
            mode: ViewMode::Bounce,
            ..DebugView::default()
        },
    );
    let full = settled(window, renderer, &world, &camera, DebugView::default());
    eprintln!(
        "direct gate: full={} bounce={}",
        full.sum_bytes(),
        bounce.sum_bytes()
    );
    assert!(
        adds_at_least_one_percent(full.sum_bytes(), bounce.sum_bytes()),
        "direct light did not add to the presented frame (guard {DIRECT_IN_COMPOSE}): full {} bounce {}",
        full.sum_bytes(),
        bounce.sum_bytes()
    );
}

/// The existing bounce-in-the-picture gate (`the_bounce_adds_light_to_the_direct_view`).
///
/// The presented full frame must be brighter than the direct view. This fails
/// when `bounce_in_compose` is knocked out.
#[test]
fn the_bounce_adds_light_to_the_presented_frame() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let world = shipped_hall();
    let camera = Camera::opening();
    let direct = settled(
        window,
        renderer,
        &world,
        &camera,
        DebugView {
            mode: ViewMode::Direct,
            ..DebugView::default()
        },
    );
    let full = settled(window, renderer, &world, &camera, DebugView::default());
    eprintln!(
        "bounce gate: full={} direct={}",
        full.sum_bytes(),
        direct.sum_bytes()
    );
    assert!(
        adds_at_least_one_percent(full.sum_bytes(), direct.sum_bytes()),
        "the bounce did not add light to the presented frame (guard {BOUNCE_IN_COMPOSE}): full {} direct {}",
        full.sum_bytes(),
        direct.sum_bytes()
    );
}

/// Only the two finish controls change between draws of this uniform card.
/// Measure albedo at its centre so the sky and lighting cannot hide a stale draw.
#[test]
fn the_runtime_finish_changes_the_presented_surface() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let camera = Camera::new(0.0, 4.0, 0.0);
    let mut world = card::empty_world();
    world.scene.lighting.cone.enabled = false;
    let texel = FinishTexel {
        baked: [90, 90, 90, 0],
        clean: [160, 160, 160, 0],
        worn: [250, 250, 250, 0],
        dirt: [0, 0, 0, 255],
        normal: [128, 128, 255, 128],
        params: [127, 128, 128, 255],
    };
    let surface = world
        .add_finish_surface(16, 16, &[texel; 16 * 16])
        .expect("finish surface");
    world
        .objects
        .push(card::card(surface, 0.0, camera.position.y, 2.0, 1.6, 1.0));
    let view = DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    };
    let width = usize::try_from(renderer.width()).expect("width");
    let height = usize::try_from(renderer.height()).expect("height");
    let centre = |frame: &PresentedFrame| frame.luma()[(height / 2) * width + width / 2];
    let baked = centre(&settled(window, renderer, &world, &camera, view));
    let mut draw = |finish| {
        assert!(world.surfaces[surface].set_finish(finish));
        let frame = PresentedFrame::from_draw(window, renderer, &world, &camera);
        centre(&frame)
    };
    let clean = draw(Some([0.0, 0.0]));
    let worn = draw(Some([1.0, 0.0]));
    let dirty = draw(Some([0.0, 1.0]));
    let restored = draw(None);
    let levels = format!(
        "baked {baked:.1} clean {clean:.1} worn {worn:.1} dirty {dirty:.1} restored {restored:.1}"
    );
    eprintln!("runtime finish gate: {levels}");
    assert!(
        clean > baked + 25.0 && worn > clean + 25.0 && dirty + 25.0 < clean
            && (restored - baked).abs() < 2.0,
        "expected lighter wear, darker dirt and a return to the bake (guard {RUNTIME_FINISH}): {levels}"
    );
}
