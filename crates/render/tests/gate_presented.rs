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
#[path = "gate_presented/billows.rs"]
mod billows;
#[path = "gate_presented/filtering.rs"]
mod filtering;
#[path = "gate_presented/hangar.rs"]
mod hangar;
#[path = "gate_presented/landscape_sun.rs"]
mod landscape_sun;
#[path = "gate_presented/plant_hiz.rs"]
mod plant_hiz;
#[path = "gate_presented/plant_skyline.rs"]
mod plant_skyline;
#[path = "gate_presented/terrain_visibility.rs"]
mod terrain_visibility;
#[path = "gate_presented/vegetation.rs"]
mod vegetation;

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
    open_size(320, 180)
}

fn open_size(width: u32, height: u32) -> (
    std::sync::MutexGuard<'static, ()>,
    genos_window::Lifecycle<Renderer>,
) {
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = GPU
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut window = Window::open_proof(width, height).expect("proof window");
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

#[test]
fn projectors_follow_the_light_and_clear_when_removed() {
    use genos_render::Projector;
    use genos_scene::{Vec3, Wall};

    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let camera = Camera::new(0.0, 3.0, 0.0);
    let mut scene = card::empty_world().scene;
    scene.push_wall(Wall {
        position: Vec3::ZERO,
        half_x: 4.0,
        half_z: 0.05,
        height: 4.0,
        base: 0.0,
        color: [0.12; 3],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    });
    let mut world = World::from_scene(scene);
    let width = usize::try_from(renderer.width()).expect("width");
    let height = usize::try_from(renderer.height()).expect("height");
    let center = (height / 2 * width + width / 2) * 4;
    let red = |frame: &PresentedFrame| frame.pixels[center + 2];
    let green = |frame: &PresentedFrame| frame.pixels[center + 1];
    let dark = settled(window, renderer, &world, &camera, DebugView::default());
    let lamp = Projector {
        origin: camera.position,
        direction: -Vec3::Z,
        color: [4.0; 3],
        range: 20.0,
        radius: 0.04,
        spread: 0.24,
    };
    world.projectors.push(lamp);
    let lit = PresentedFrame::from_draw(window, renderer, &world, &camera);
    world.projectors.push(Projector {
        color: [6.0, 0.0, 0.0],
        spread: 0.003,
        ..lamp
    });
    let both = PresentedFrame::from_draw(window, renderer, &world, &camera);
    world.projectors[0].direction = Vec3::X;
    let spot = PresentedFrame::from_draw(window, renderer, &world, &camera);
    world.projectors.clear();
    let off = PresentedFrame::from_draw(window, renderer, &world, &camera);
    let levels = [&dark, &lit, &both, &spot, &off].map(|f| (red(f), green(f)));
    eprintln!("projectors (red, green) {levels:?}");
    assert!(green(&lit) > green(&dark).saturating_add(30), "no beam (guard {}) {levels:?}", genos_render::PROJECTORS);
    assert!(red(&both) > red(&lit) && green(&both).abs_diff(green(&lit)) < 6);
    assert!(red(&spot) > 100 && green(&spot) < 8);
    assert!(spot.pixels[center + width / 4 + 2] < 8);
    assert!(red(&off).abs_diff(red(&dark)) < 6);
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

/// From the left, the raised half of a vertical edge projects to the right.
/// The recessed half projects to the left. Both share identical colour UVs.
#[test]
fn detail_height_shifts_raised_and_recessed_edges() {
    let (_gpu, mut owner) = open();
    let mut world = card::empty_world();
    world.scene.lighting.cone.enabled = false;
    let camera = Camera::new(-0.2, 0.2, std::f32::consts::FRAC_PI_4);
    let mut rgba = vec![0; 128 * 128 * 4];
    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        pixel[..3].fill(if i % 128 < 64 { 0 } else { 255 });
        pixel[3] = if i / 128 < 64 { 255 } else { 0 };
    }
    let surface = world.add_color_surface(128, 128, rgba).expect("height map");
    world.objects.push(card::card(surface, 0.0, camera.position.y, 0.0, 0.4, 1.0));
    let width = usize::try_from(owner.device.width()).expect("width");
    let mid = usize::try_from(owner.device.height() / 2).expect("middle row");
    let edges = |frame: PresentedFrame| {
        [mid - 20, mid + 20].map(|row| {
            (width / 2 - 24..width / 2 + 24)
                .find(|&x| frame.pixels[(row * width + x) * 4] > 127)
                .expect("white half of the card")
        })
    };
    let view = DebugView { mode: ViewMode::Albedo, ..DebugView::default() };
    let flat = edges(settled(&mut owner.window, &mut owner.device, &world, &camera, view));
    world.surfaces[surface].material_flags |= genos_render::MAT_DETAIL_HEIGHT;
    let relief = edges(PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera));
    world.surfaces[surface].material_flags &= !genos_render::MAT_DETAIL_HEIGHT;
    let restored = edges(PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera));
    eprintln!("detail height edge columns: flat {flat:?}, relief {relief:?}, restored {restored:?}");
    assert!(flat.iter().all(|x| x.abs_diff(width / 2) <= 1), "off-centre reference: {flat:?}");
    assert!(
        relief[0] >= flat[0] + 2 && relief[1] < flat[1],
        "expected opposite shifts (guard {}): flat {flat:?}, relief {relief:?}",
        genos_render::DETAIL_HEIGHT
    );
    assert_eq!(restored, flat, "disabling height left a displaced edge");

    // Hold the card's apparent size fixed with a long lens so that subpixel
    // relief in a walking view remains measurable out to the end of the fade.
    world.surfaces[surface].material_flags |= genos_render::MAT_DETAIL_HEIGHT;
    let [yard, full, halfway, end] = [8.0, 64.0, 128.0, 192.0].map(|distance| {
        let offset = distance * std::f32::consts::FRAC_1_SQRT_2;
        let mut lens = Camera::new(-offset, offset, camera.yaw);
        lens.view_tan = camera.view_tan * 0.2 / offset;
        edges(PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &lens))
    });
    eprintln!("relief at 8, 64, 128, 192 m: {yard:?}, {full:?}, {halfway:?}, {end:?}");
    for pair in [yard, full] {
        assert!(pair[0] >= flat[0] + 2 && pair[1] < flat[1], "gravel flattened early: {pair:?}");
    }
    assert!(flat[0] < halfway[0] && halfway[0] < full[0], "missing gradual fade: {halfway:?}");
    assert_eq!(end, flat, "relief still visible beyond the fade");
}

#[test]
fn height_changes_the_silhouette_of_a_uniform_card() {
    let (_gpu, mut owner) = open();
    let mut world = card::empty_world();
    world.scene.lighting.cone.enabled = false;
    let camera = Camera::new(0.0, 0.5, 0.0);
    let mut rgba = vec![255; 64 * 64 * 4];
    for (i, texel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        texel[3] = if (24..40).contains(&(i / 64)) { 255 } else { 85 };
    }
    let surface = world.add_color_surface(64, 64, rgba).expect("white ridged card");
    world.objects.push(card::card(surface, 0.0, camera.position.y, 0.0, 0.32, 1.0));
    let view = DebugView { mode: ViewMode::Albedo, ..DebugView::default() };
    let width = usize::try_from(owner.device.width()).expect("width");
    let mid = usize::try_from(owner.device.height() / 2).expect("middle row");
    let edge = |frame: PresentedFrame| {
        (width / 2..width).find(|&x| frame.pixels[(mid * width + x) * 4] < 127)
            .expect("background beyond the card")
    };
    let flat = edge(settled(&mut owner.window, &mut owner.device, &world, &camera, view));
    let mut draw = |mm| {
        world.surfaces[surface].set_height_span_mm(mm);
        edge(PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera))
    };
    let shallow = draw(48);
    let deep = draw(120);
    eprintln!("silhouette columns: flat {flat}, 48 mm {shallow}, 120 mm {deep}");
    assert!(flat < shallow && shallow < deep, "ridge did not extend the silhouette (guard {})", genos_render::DETAIL_HEIGHT);
}

/// At a shallow angle, each pixel covers more than one fine grain. The
/// coarser bands must still respond to the relief of the shared tile.
#[test]
fn terrain_height_survives_the_change_to_coarser_grain() {
    use genos_render::{Bounds, DrawKind, Object, TerrainPatch, TerrainSample, TerrainVertex};
    let (_gpu, mut owner) = open();
    let mut world = card::empty_world();
    world.scene.lighting.cone.enabled = false;
    let mut camera = Camera::new(0.0, 0.0, 0.0);
    camera.pitch = -0.15;
    // Aim at 12 m with a narrow lens. The pixel footprint along the
    // ground spans about seven fine texels and one second-band texel.
    camera.view_tan = 0.13;
    let ground = TerrainSample {
        height: camera.position.y - 1.8,
        normal: [0.0, 1.0, 0.0],
        color: [0.5; 3],
    };
    let corners = [[-5.0, -20.0], [-5.0, -6.0], [5.0, -20.0], [5.0, -6.0]];
    let vertices = [0, 1, 2, 2, 1, 3].map(|i| TerrainVertex::new(corners[i], ground, ground));
    let mut tile = vec![0; 256 * 256 * 4];
    for (i, pixel) in tile.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let raised = (i / 256) % 8 < 4;
        pixel[..3].fill(if raised { 200 } else { 128 });
        pixel[3] = if raised { 255 } else { 0 };
    }
    let surface = world.add_color_surface(256, 256, tile).expect("striped gravel");
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds { center: [0.0, ground.height, -13.0], half: [5.0, 0.1, 7.0] },
        kind: DrawKind::Terrain { patch: TerrainPatch::new(vertices.to_vec()), surface, blend: 0.0 },
    });
    let view = DebugView { mode: ViewMode::Albedo, ..DebugView::default() };
    let flat = settled(&mut owner.window, &mut owner.device, &world, &camera, view);
    world.surfaces[surface].material_flags |= genos_render::MAT_DETAIL_HEIGHT;
    let raised = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
    let width = usize::try_from(owner.device.width()).expect("width");
    let middle = usize::try_from(owner.device.height() / 2).expect("height") * width * 4;
    let region = middle - width * 32..middle + width * 32;
    let moved = region.step_by(4).filter(|&i| flat.pixels[i].abs_diff(raised.pixels[i]) > 3).count();
    eprintln!("coarse terrain height changed {moved} pixels");
    assert!(moved > width, "coarse relief vanished (guard {}): {moved}", genos_render::DETAIL_HEIGHT);
}

/// Tilt the normal along V. Mirroring U leaves that direction unchanged.
/// The centre card has ordinary UVs. The left one mirrors U, and the
/// right one has no UV extent, so its geometric normal is the reference.
fn normal_cards(span_uv: f32) -> World {
    let mut world = card::empty_world();
    world.scene.lighting.cone.enabled = false;
    let surface = world
        .add_pbr_surface(
            (8, 8, vec![255; 8 * 8 * 4]),
            Some((8, 8, [128, 224, 255, 255].repeat(8 * 8))),
            1.0,
            0.0,
            0,
        )
        .expect("normal map");
    let y = Camera::new(0.0, 2.0, 0.0).position.y;
    let mut left = card::card(surface, -1.0, y, 0.0, 1.0, span_uv);
    if let genos_render::DrawKind::Mesh { texcoords, .. } = &mut left.kind {
        for uv in std::sync::Arc::make_mut(texcoords) {
            uv[0] = span_uv - uv[0];
        }
    }
    world.objects.extend([
        left,
        card::card(surface, 0.0, y, 0.0, 1.0, span_uv),
        card::card(surface, 1.0, y, 0.0, 1.0, 0.0),
    ]);
    world
}

/// Read Y from the presented normal view at the centre of each card.
fn card_normals(window: &mut Window, renderer: &mut Renderer, world: &World, z: f32) -> [u8; 3] {
    let camera = Camera::new(0.0, z, 0.0);
    let frame = settled(
        window,
        renderer,
        world,
        &camera,
        DebugView {
            mode: ViewMode::Normal,
            ..DebugView::default()
        },
    );
    let width = usize::try_from(renderer.width()).expect("width");
    let height = usize::try_from(renderer.height()).expect("height");
    let centre = (height / 2) * width + width / 2;
    // On the 16:9 proof surface, one metre spans about a quarter of
    // the width at 2 m and an eighth at 4 m.
    let step = if z > 3.0 { width / 8 } else { width / 4 };
    let samples = [centre - step, centre, centre + step].map(|i| frame.pixels[i * 4 + 1]);
    assert!(samples[2].abs_diff(128) <= 2, "collapsed UVs lost the geometric normal: {samples:?}");
    samples
}

#[test]
fn approaching_a_surface_keeps_its_normal_map() {
    let (_gpu, mut owner) = open();
    // On this 180 px view the tangent length crosses the old 1e-6
    // threshold between four and two metres.
    let world = normal_cards(0.002);
    let far = card_normals(&mut owner.window, &mut owner.device, &world, 4.0);
    let near = card_normals(&mut owner.window, &mut owner.device, &world, 2.0);
    assert!(
        far[1].abs_diff(far[2]) > 30 && near[1].abs_diff(far[1]) <= 2,
        "normal detail changed with distance (guard {}): far {far:?} near {near:?}",
        genos_render::NORMAL_DISTANCE
    );
}

#[test]
fn mirroring_u_preserves_the_normal_along_v() {
    let (_gpu, mut owner) = open();
    let world = normal_cards(1.0);
    let [mirror, plain, flat] = card_normals(&mut owner.window, &mut owner.device, &world, 2.0);
    assert!(
        plain.abs_diff(flat) > 30 && mirror.abs_diff(plain) <= 2,
        "mirrored seam (guard {}): mirror {mirror} plain {plain} flat {flat}",
        genos_render::NORMAL_ORIENTATION
    );
}

#[test]
fn terrain_depth_separates_nearby_surfaces_far_from_the_origin() {
    let (_gpu, mut owner) = open();
    let mut world = card::empty_world();
    world.scene.lighting.cone.enabled = false;
    world.terrain_horizon_m = 64_000.0;
    let mut camera = Camera::new(-20_689.45, -20_965.316, 2.081_702);
    camera.far = 65_000.0;
    camera.pitch = -0.038;
    let eye = camera.position;
    let (sin, cos) = camera.yaw.sin_cos();
    for (shade, height, span) in [(0.0, 0.0, 16.0), (1.0, 0.022, 2.0)] {
        let mut panel = card::card(0, 0.0, 0.0, height, 2.0, 1.0);
        panel.bounds = genos_render::Bounds {
            center: [eye.x, height, eye.z],
            half: [32.0, 2.0, 32.0],
        };
        if let genos_render::DrawKind::Mesh { vertices, color, surface, .. } = &mut panel.kind {
            *surface = None;
            *color = [shade; 3];
            for p in std::sync::Arc::make_mut(vertices) {
                let side = p[0] * span;
                let distance = (p[1] + 1.0) * 8.0;
                *p = [eye.x + side * cos + distance * sin, height, eye.z + side * sin - distance * cos];
            }
        }
        world.objects.push(panel);
    }
    let view = DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    };
    let frame = settled(&mut owner.window, &mut owner.device, &world, &camera, view);
    let width = usize::try_from(owner.device.width()).expect("width");
    let height = usize::try_from(owner.device.height()).expect("height");
    let half = height / 16;
    let gaps = (height * 2 / 3..height * 9 / 10)
        .flat_map(|y| (width / 2 - half..width / 2 + half).map(move |x| y * width + x))
        .filter(|i| frame.pixels[i * 4 + 1] < 200)
        .count();
    let verge = frame.pixels[(height * 2 / 3 * width + width / 8) * 4 + 1];
    eprintln!("terrain depth gate: {gaps} paint gaps, unpainted road {verge}");
    assert!(verge < 50, "the dark road must be visible next to the stripe");

    // Some drivers still draw the stripe cleanly with absolute projection.
    // Cross a white panel through a black one, 1 mm apart at the edges.
    // At 32.768 km the world-space f32 step is 3.9 mm. Both edges round to
    // the same depth unless the eye is subtracted before adding local Z.
    let mut camera = Camera::new(0., -32_768., 0.);
    camera.far = 65_000.;
    world.objects.clear();
    for shade in [0., 1.] {
        let mut panel = card::card(0, 0., camera.position.y, -4., 2., 1.);
        panel.bounds.center[2] += camera.position.z;
        if let genos_render::DrawKind::Mesh { pose, vertices, color, surface, .. } = &mut panel.kind {
            pose[14] = camera.position.z;
            *surface = None;
            *color = [shade; 3];
            for p in std::sync::Arc::make_mut(vertices) {
                p[2] += shade * p[0] * 0.001;
            }
        }
        world.objects.push(panel);
    }
    let crossed = settled(&mut owner.window, &mut owner.device, &world, &camera, view);
    let sample = |x| crossed.pixels[(height / 2 * width + x) * 4 + 1];
    let left = sample(width / 2 - height / 8);
    let right = sample(width / 2 + height / 8);
    eprintln!("terrain depth gate: panel samples left={left}, right={right}");
    assert!(
        left < 50 && right > 200,
        "crossing panels left={left}, right={right} (guard {})",
        genos_render::TERRAIN_DEPTH
    );
    assert_eq!(gaps, 0, "road visible through paint (guard {})", genos_render::TERRAIN_DEPTH);
}

#[derive(Clone, Copy)]
enum BounceScene {
    Open,
    Panel,
    Canopy,
    Roof,
    Hangar { closed: bool },
    LongHangar(&'static [f32]),
    FloorJoint,
}

fn bounce_quad(positions: Vec<[f32; 3]>, normal: [f32; 3], material: usize) -> genos_load::Primitive {
    genos_load::Primitive {
        positions,
        normals: vec![normal; 4],
        texcoords: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        indices: vec![0, 1, 2, 0, 2, 3],
        material: Some(material),
        ..genos_load::Primitive::default()
    }
}

fn enclose_hangar(primitives: &mut Vec<genos_load::Primitive>, closed: bool) {
    primitives[1].positions = vec![[-8., 0., 11.], [8., 0., 11.], [8., 0., 0.], [-8., 0., 0.]];
    primitives.extend([
        bounce_quad(vec![[-3., 0., 4.], [-3., 0., 0.], [-3., 4., 0.], [-3., 4., 4.]], [1., 0., 0.], 0),
        bounce_quad(vec![[3., 0., 0.], [3., 0., 4.], [3., 4., 4.], [3., 4., 0.]], [-1., 0., 0.], 0),
        bounce_quad(vec![[-3., 4., 0.], [3., 4., 0.], [3., 4., 4.], [-3., 4., 4.]], [0., -1., 0.], 0),
    ]);
    if closed {
        primitives.push(bounce_quad(
            vec![[3., 0., 4.], [-3., 0., 4.], [-3., 4., 4.], [3., 4., 4.]],
            [0., 0., -1.],
            0,
        ));
    }
    // Thin canvas has an interior and an exterior.
    for mut face in primitives.clone() {
        let normal = face.normals[0];
        for p in &mut face.positions {
            *p = std::array::from_fn(|i| p[i] - normal[i] * 0.075);
        }
        face.normals.fill(normal.map(|v| -v));
        face.indices.reverse();
        primitives.push(face);
    }
}

fn add_floor_panels(primitives: &mut Vec<genos_load::Primitive>) {
    // A 2 cm gap exposes the lower slab at a sample center. The two
    // panel tops are 2 cm above it, below the height of the edge rays.
    for (left, right) in [(-5., 0.115), (0.135, 5.)] {
        primitives.push(bounce_quad(
            vec![[left, 0.02, 2.8], [right, 0.02, 2.8], [right, 0.02, 0.], [left, 0.02, 0.]],
            [0., 1., 0.],
            0,
        ));
    }
    for (x, normal) in [(0.115, 1.), (0.135, -1.)] {
        let mut face = vec![[x, 0., 2.8], [x, 0., 0.], [x, 0.02, 0.], [x, 0.02, 2.8]];
        if normal < 0. {
            face.reverse();
        }
        primitives.push(bounce_quad(face, [normal, 0., 0.], 0));
    }
}

fn hangar_transform(world: &mut World, primitives: &mut Vec<genos_load::Primitive>, scene: BounceScene) -> [f32; 16] {
    use genos_scene::{Mat4, Vec3};
    if let BounceScene::Hangar { closed } = scene {
        // The Long Rise sun strikes the outside of the hangar and the
        // textured apron beyond the door, behind the camera.
        world.scene.light_mut(0).direction = Vec3::new(0.78, -1., 0.57);
        enclose_hangar(primitives, closed);
        // Place the camera one metre inside a room diagonal to the world grid.
        let rotation = Mat4::from_axis_angle(Vec3::Y, -std::f32::consts::FRAC_PI_4);
        return (rotation * Mat4::from_translation(Vec3::new(0., 0., -3.))).cols;
    }
    if matches!(scene, BounceScene::LongHangar(_)) {
        enclose_hangar(primitives, true);
        // The apron alone covers more cells than fit in the visibility table.
        primitives.push(bounce_quad(
            vec![[-80., -0.1, 40.], [80., -0.1, 40.], [80., -0.1, -40.], [-80., -0.1, -40.]],
            [0., 1., 0.],
            0,
        ));
        return Mat4::from_scale(Vec3::new(2., 2., 5.)).cols;
    }
    genos_render::identity_pose()
}

fn ground_bounce_scene(u_offset: f32, sun: f32, scene: BounceScene) -> World {
    use genos_load::{
        GltfMesh, GltfScene, Image, MeshInstance, PbrMaterial, TextureSlot,
    };
    use genos_scene::{HdrSettings, Light, LightingPreset, LightingSettings, Sky, Vec3};

    let mut world = card::empty_world();
    world.scene.lighting = LightingSettings::preset(LightingPreset::High);
    world.scene.hdr = HdrSettings::legacy_bytes();
    world.scene.sky = Some(Sky { color: [0.5; 3] });
    world.terrain_horizon_m = 64_000.0;
    world.scene.push_light(Light {
        position: Vec3::ZERO,
        direction: Vec3::new(0.0, -1.0, -0.12),
        color: [sun; 3],
    });
    let mut primitives = vec![
        bounce_quad(
            vec![[-3., 0., 0.], [3., 0., 0.], [3., 4., 0.], [-3., 4., 0.]],
            [0., 0., 1.],
            0,
        ),
        bounce_quad(
            vec![[-5., 0., 2.8], [5., 0., 2.8], [5., 0., 0.], [-5., 0., 0.]],
            [0., 1., 0.],
            1,
        ),
    ];
    if matches!(scene, BounceScene::FloorJoint) {
        add_floor_panels(&mut primitives);
    }
    if matches!(scene, BounceScene::Panel) {
        // The camera faces -Z at Z=3. Only the neutral wall is in the measured
        // pixels. Both sides of the 10 cm panel are behind the camera.
        world.scene.light_mut(0).direction = Vec3::new(0., -1., 0.65);
        primitives[1] = bounce_quad(
            vec![[-4., 0., 3.25], [-4., 4., 3.25], [4., 4., 3.25], [4., 0., 3.25]],
            [0., 0., -1.],
            1,
        );
        primitives.push(bounce_quad(
            vec![[-4., 0., 3.35], [4., 0., 3.35], [4., 4., 3.35], [-4., 4., 3.35]],
            [0., 0., 1.],
            0,
        ));
    }
    // Identical atlas and material factors. Only the reflector UVs change.
    for uv in &mut primitives[1].texcoords {
        uv[0] = u_offset + 0.05 + uv[0] * 0.4;
    }
    if matches!(scene, BounceScene::Roof | BounceScene::Canopy) {
        // Both cast the same shadow. Only the top of a solid roof also
        // competes with the floor for a sample in each ground column.
        let mut face = vec![[-6., 5., 0.], [6., 5., 0.], [6., 5., 5.], [-6., 5., 5.]];
        primitives.push(bounce_quad(face.clone(), [0., -1., 0.], 0));
        if matches!(scene, BounceScene::Roof) {
            // Keep the same reflective underside in both setups. A top
            // face alone would absorb every ray arriving from below.
            face.reverse();
            for vertex in &mut face {
                vertex[1] += 0.075;
            }
            primitives.push(bounce_quad(face, [0., 1., 0.], 0));
        }
    }
    let transform = hangar_transform(&mut world, &mut primitives, scene);
    let offsets: &[f32] = match scene {
        BounceScene::LongHangar(xs) => xs,
        BounceScene::Open | BounceScene::Panel | BounceScene::Canopy | BounceScene::Roof
        | BounceScene::Hangar { .. } | BounceScene::FloorJoint => &[0.],
    };
    world.add_landscape(&GltfScene {
        meshes: vec![GltfMesh {
            primitives,
            ..GltfMesh::default()
        }],
        instances: offsets.iter().map(|&x| {
            let mut pose = transform;
            pose[12] += x;
            MeshInstance { mesh: 0, transform: pose, node_name: None, skin: None }
        }).collect(),
        images: vec![Image {
            width: 16,
            height: 16,
            pixels: [[230, 42, 42, 85].repeat(8), [42, 42, 230, 85].repeat(8)].concat().repeat(16),
        }],
        materials: vec![
            PbrMaterial {
                metallic: 0.0,
                base_color: [0.7, 0.7, 0.7, 1.0],
                ..PbrMaterial::default()
            },
            PbrMaterial {
                metallic: 0.0,
                height_in_base_alpha: true,
                base_color_texture: Some(TextureSlot {
                    image: 0,
                    texcoord: 0,
                    scale: 1.,
                    sampler: genos_load::Sampler::default(),
                }),
                ..PbrMaterial::default()
            },
        ],
        ..GltfScene::default()
    });
    world
}

fn wall_bounce(owner: &mut genos_window::Lifecycle<Renderer>) -> impl FnMut(&World) -> [u32; 3] + '_ {
    use genos_scene::Vec3;
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(0.0, 1.0, 3.0), 0.0, -0.27);
    wall_bounce_from(owner, camera)
}

fn wall_bounce_from(
    owner: &mut genos_window::Lifecycle<Renderer>,
    camera: Camera,
) -> impl FnMut(&World) -> [u32; 3] + '_ {
    move |world: &World| {
        let frame = settled(
            &mut owner.window,
            &mut owner.device,
            world,
            &camera,
            DebugView {
                mode: ViewMode::Bounce,
                ..DebugView::default()
            },
        );
        wall_rgb(&frame)
    }
}

fn wall_rgb(frame: &PresentedFrame) -> [u32; 3] {
    let mut sum = [0_u32; 3];
    for y in 45..84 {
        for x in 80..240 {
            let i = (320 * y + x) * 4;
            for (channel, total) in sum.iter_mut().enumerate() {
                *total += u32::from(frame.pixels[i + 2 - channel]);
            }
        }
    }
    sum.map(|s| s / (39 * 160))
}

#[test]
fn landscape_floor_joint_keeps_the_panel_tops_bright() {
    let (_gpu, mut owner) = open();
    let world = ground_bounce_scene(0., 0., BounceScene::FloorJoint);
    let mut camera = Camera::opening();
    camera.set_pose(genos_scene::Vec3::new(0.125, 1., 1.5), 0., -1.45);
    let frame = settled(
        &mut owner.window,
        &mut owner.device,
        &world,
        &camera,
        DebugView {
            mode: ViewMode::Bounce,
            ..DebugView::default()
        },
    );
    // The joint runs down the center. Sample the same level panels a few
    // centimeters from the gap and again beyond the nearest lighting cell.
    let strip = |x: usize, width: usize| {
        let mut sum = 0_u32;
        for y in 60..120 {
            for column in x..x + width {
                sum += u32::from(frame.pixels[(320 * y + column) * 4 + 1]);
            }
        }
        sum / (60 * u32::try_from(width).expect("strip width"))
    };
    let joint = strip(159, 2);
    let near = [strip(148, 6), strip(166, 6)];
    let far = [strip(100, 6), strip(214, 6)];
    eprintln!("floor joint {joint}, panel edges {near:?}, panel interiors {far:?}");
    for (edge, interior) in near.into_iter().zip(far) {
        assert!(
            interior > 20 && joint * 2 < interior && edge.abs_diff(interior) * 10 < interior,
            "the dark joint must stay between lit panels (guard landscape_plane)"
        );
    }
}

#[test]
fn landscape_bounce_stays_steady_when_the_field_moves() {
    let (_gpu, mut owner) = open();
    let world = ground_bounce_scene(0., 5., BounceScene::Hangar { closed: false });
    let mut camera = Camera::opening();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let yaw = std::f32::consts::FRAC_PI_4;
    camera.set_pose(genos_scene::Vec3::new(-4., 1., 0.), yaw, -0.27);
    settled(window, renderer, &world, &camera, DebugView {
        mode: ViewMode::Bounce,
        ..DebugView::default()
    });
    camera.set_pose(genos_scene::Vec3::new(0., 1., 0.), yaw, -0.27);
    // Compare the first picture from the replacement field with the same
    // wall after a full visibility sweep. Hold the camera and lights still.
    let mut changed = false;
    let first = (0..3000).find_map(|_| {
        let frame = PresentedFrame::from_draw(window, renderer, &world, &camera);
        let ready = renderer.cone_field_fine();
        changed |= !ready;
        (changed && ready).then_some(frame)
    }).expect("the walk must replace the field");
    let mut last = PresentedFrame::from_draw(window, renderer, &world, &camera);
    for _ in 1..SETTLE_FRAMES {
        last = PresentedFrame::from_draw(window, renderer, &world, &camera);
    }
    let mut delta = 0_u32;
    for y in 45..84 {
        for x in 80..240 {
            for c in 0..3 {
                let i = (320 * y + x) * 4 + c;
                delta += u32::from(first.pixels[i].abs_diff(last.pixels[i]));
            }
        }
    }
    eprintln!("hangar wall absolute change: {delta} over 18720 channels");
    assert!(delta < 39 * 160 * 3, "the replacement field flashed (guard landscape_ready)");
}

#[test]
fn landscape_hangar_keeps_its_shade_from_first_approach_to_exit() {
    let (_gpu, mut owner) = open();
    let mut world = ground_bounce_scene(0., 5., BounceScene::LongHangar(&[0.]));
    hangar::doors(&mut world, true);
    let mut rear = |world: &World, distance| hangar::rear(&mut owner, world, 0., distance);
    let walk = [100., 40., 20., 14., 6., 14., 20., 40., 100.].map(|d| rear(&world, d));
    let daylight = world.scene.sky.take();
    world.scene.light_mut(0).color = [0.; 3];
    let night = rear(&world, 100.);
    world.scene.sky = daylight;
    world.scene.light_mut(0).color = [5.; 3];
    let lit = rear(&world, 18.);
    hangar::doors(&mut world, false);
    let shut = rear(&world, 18.);
    eprintln!("hangar rear wall RGB {walk:?}, night {night:?}, shut {shut:?}");
    for rgb in walk {
        for (level, reference) in rgb.into_iter().zip(walk[4]) {
            assert!(level.abs_diff(reference) <= 8, "rear wall changed on approach (guard landscape_distant)");
        }
    }
    assert!(lit[0] > 10 && walk[4][0] > 10 && shut.iter().all(|&c| c <= 2), "the doorway must admit and block light (guard landscape_distant)");
    assert!(night.iter().all(|&c| c <= 2), "the distant wall retained daylight");
}

#[test]
fn landscape_hangars_relight_on_return() {
    const SITES: [f32; 3] = [0., 400., 800.];
    let (_gpu, mut owner) = open();
    let mut world = ground_bounce_scene(0., 5., BounceScene::LongHangar(&SITES));
    hangar::doors(&mut world, true);
    let daylight = SITES.map(|x| hangar::approach(&mut owner, &world, x));
    let report = owner.device.cone_field_report();
    assert!(report.contains("3 cached regions"), "{report} (guard landscape_distant)");

    world.scene.light_mut(0).color = [1.; 3];
    world.scene.light_mut(0).direction = genos_scene::Vec3::new(0.7, -0.5, -0.12);
    world.scene.sky = Some(genos_scene::Sky { color: [0.1; 3] });
    for (x, day) in SITES.into_iter().zip(daylight) {
        let dusk = hangar::approach(&mut owner, &world, x);
        assert!(dusk > 0 && dusk + 4 < day,
            "rear wall at x={x} measured {day} by day and {dusk} at dusk (guard landscape_distant)");
    }
    let report = owner.device.cone_field_report();
    assert!(report.contains("3 reused regions"), "{report} (guard landscape_distant)");
    hangar::pressure(&mut owner, &mut world);
}

#[test]
fn landscape_walls_stop_sun_and_sky_bounce_when_closed() {
    let (_gpu, mut owner) = open();
    let mut camera = Camera::opening();
    camera.set_pose(genos_scene::Vec3::new(0., 1., 0.), std::f32::consts::FRAC_PI_4, -0.27);
    let mut wall = wall_bounce_from(&mut owner, camera);
    let mut sample = |closed, sun, sky| {
        let mut world = ground_bounce_scene(0., sun, BounceScene::Hangar { closed });
        world.scene.sky = Some(genos_scene::Sky { color: sky });
        wall(&world)
    };
    let sun = [false, true].map(|closed| sample(closed, 5., [0.; 3]));
    let sky = [false, true].map(|closed| sample(closed, 0., [0.37, 0.48, 0.62]));
    eprintln!("hangar indirect RGB [open, shut]: sun {sun:?}, sky {sky:?}");
    for [open_door, closed_door] in [sun, sky] {
        assert!(
            open_door.iter().any(|&level| level > 10) && closed_door.iter().all(|&level| level <= 2),
            "a closed hangar must block exterior light and an open one must admit it (guard {})",
            genos_render::LANDSCAPE_VISIBILITY
        );
    }
}

#[test]
fn landscape_side_reflects_its_texture_onto_the_wall() {
    let (_gpu, mut owner) = open();
    let mut wall = wall_bounce(&mut owner);
    let red = wall(&ground_bounce_scene(0., 5., BounceScene::Panel));
    let blue = wall(&ground_bounce_scene(0.5, 5., BounceScene::Panel));
    let unlit = wall(&ground_bounce_scene(0., 0., BounceScene::Panel));
    eprintln!("side indirect RGB: red {red:?}, blue {blue:?}, no sun {unlit:?}");
    assert!(
        red[0] > blue[0] + 10 && blue[2] > red[2] + 10 && red[0] > unlit[0] + 10,
        "missing side reflection (guard {})",
        genos_render::LANDSCAPE_FACES
    );
}

#[test]
fn terrain_under_a_roof_reflects_its_colour_in_shade() {
    let (_gpu, mut owner) = open();
    let mut wall = wall_bounce(&mut owner);
    let mut covered = ground_bounce_scene(0.0, 3.0, BounceScene::Roof);
    let red = wall(&covered);
    let blue = wall(&ground_bounce_scene(0.5, 3.0, BounceScene::Roof));
    let no_sun = wall(&ground_bounce_scene(0.0, 0.0, BounceScene::Roof));
    // At this angle the rays enter below the front edge of the same roof.
    covered.scene.light_mut(0).direction = genos_scene::Vec3::new(0., -1., -1.2);
    let low_sun = wall(&covered);
    eprintln!("roof indirect RGB: red {red:?}, blue {blue:?}, no sun {no_sun:?}, low sun {low_sun:?}");
    assert!(
        red[0] > blue[0] + 10 && blue[2] > red[2] + 10,
        "the roof erased the floor colour (guard {})",
        genos_render::TERRAIN_OVERHANG
    );
    assert!(red[0].abs_diff(no_sun[0]) < 6, "sunlight leaked through the roof");
    assert!(low_sun[0] > red[0] + 20, "the sun cannot reach the floor through the opening");

    // The same lamp is visible to the floor only while the roof is off.
    // Relight twice to exercise the resident field before each replacement.
    let mut lamp = |shape| {
        let mut world = ground_bounce_scene(0., 0., shape);
        world.scene.sky = None;
        world.scene.push_light(genos_scene::Light {
            position: genos_scene::Vec3::new(0., 7., 1.5),
            direction: genos_scene::Vec3::ZERO,
            color: [3.; 3],
        });
        wall(&world);
        world.scene.light_mut(0).color = [1.; 3];
        wall(&world);
        world.scene.light_mut(0).color = [0.; 3];
        wall(&world)[0]
    };
    let open = lamp(BounceScene::Open);
    let shaded = lamp(BounceScene::Roof);
    let reopened = lamp(BounceScene::Open);
    eprintln!("lamp above removable roof {open} -> {shaded} -> {reopened}");
    assert!(open > shaded + 20 && open.abs_diff(reopened) <= 2);
}

fn cloud_field(centre: usize) -> Result<genos_scene::weather::WeatherGrid, &'static str> {
    use genos_scene::weather::{Column, WeatherGrid};
    let dry = Column::new(0., 12., 4., [0.; 2]);
    let mut wet = dry;
    wet.layers[4].liquid_g_kg = 0.2;
    let mut columns = vec![dry; 5];
    columns[centre] = wet;
    WeatherGrid::new([-1280., -256.], [5, 1], 512., columns)
}

fn moving_cloud(
    owner: &mut genos_window::Lifecycle<Renderer>,
    camera: &Camera,
    world: &mut World,
    centre: usize,
    warm: Option<ViewMode>,
) -> Result<[u32; SETTLE_FRAMES], String> {
    // Warm once per lighting setup. Each sample starts on the first presented
    // frame after the cloud moves, with no cache reset or readiness wait.
    world.set_weather(Some(&cloud_field(centre)?))?;
    if let Some(mode) = warm {
        settled(
            &mut owner.window,
            &mut owner.device,
            world,
            camera,
            DebugView {
                mode,
                ..DebugView::default()
            },
        );
    }
    Ok(std::array::from_fn::<_, SETTLE_FRAMES, _>(|_| {
        wall_rgb(&PresentedFrame::from_draw(
            &mut owner.window,
            &mut owner.device,
            world,
            camera,
        ))[0]
    }))
}

#[test]
fn cloud_shadows_only_the_lunar_part_of_sky_light() -> Result<(), String> {
    use genos_scene::Vec3;
    let (_gpu, mut owner) = open();
    let mut world = ground_bounce_scene(0., 0., BounceScene::Open);
    world.scene.light_mut(0).direction = Vec3::Y;
    world.scene.lighting.atmosphere_per_km = 0.04;
    world.scene.sky = Some(genos_scene::Sky { color: [3.; 3] });
    world.scene.night_sky = Some(genos_scene::NightSky::at(0., 80., 0., 0.5));
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(0., 1., 3.), 0., -0.27);
    let mut sample = |world: &mut World, centre, warm| {
        moving_cloud(&mut owner, &camera, world, centre, warm)
    };
    let last = SETTLE_FRAMES - 1;
    let full = sample(&mut world, 0, Some(ViewMode::Bounce))?[last];
    let shade = sample(&mut world, 2, None)?[last];
    let restored = sample(&mut world, 4, None)?[last];
    world.scene.night_sky = Some(genos_scene::NightSky::at(0., 80., 0., 0.));
    let new = sample(&mut world, 0, Some(ViewMode::Bounce))?[last];
    let floor = sample(&mut world, 2, None)?[last];
    eprintln!("full {full} -> {shade} -> {restored}, new {new} -> {floor}");
    assert!(full > shade + 5, "(guard {})", genos_render::WEATHER_SHADOWS);
    assert!(restored.abs_diff(full) <= 3);
    assert!(new > 0 && new.abs_diff(floor) <= 2 && shade + 2 >= floor);
    Ok(())
}

#[test]
fn landscape_cloud_changes_during_initial_visibility_tracing() -> Result<(), String> {
    use genos_scene::Vec3;
    let (_gpu, mut owner) = open();
    let mut world = ground_bounce_scene(0., 3., BounceScene::Open);
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(0., 1., 3.), 0., -0.27);
    world.set_weather(Some(&cloud_field(0)?))?;
    owner.device.set_debug_view(DebugView { mode: ViewMode::Bounce, ..DebugView::default() });
    // Start as soon as the field is resident. Waiting for all 16 visibility
    // batches would miss a stale direct term during the first approach.
    wait_cone_ready(&mut owner.window, &mut owner.device, &world, &camera);
    let mut read = |world: &World| {
        wall_rgb(&PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera))[0]
    };
    let lit = read(&world);
    world.set_weather(Some(&cloud_field(2)?))?;
    let shade = [read(&world), read(&world)];
    world.set_weather(Some(&cloud_field(4)?))?;
    let clear = [read(&world), read(&world)];
    eprintln!("initial wall bounce {lit} -> {shade:?} -> {clear:?}");
    for dark in shade {
        assert!(dark + 5 < lit && clear.iter().all(|&v| dark + 5 < v),
            "initial terrain bounce did not track the cloud (guard weather_shadows)");
    }
    Ok(())
}

#[test]
fn cloud_over_the_floor_dims_reflected_sun_and_releases_it() -> Result<(), String> {
    use genos_scene::{Light, Vec3};
    let (_gpu, mut owner) = open();
    let mut world = ground_bounce_scene(0., 3., BounceScene::Open);
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(0., 1., 3.), 0., -0.27);
    let mut sample = |world: &mut World, centre, warm| {
        moving_cloud(&mut owner, &camera, world, centre, warm)
    };
    let before = sample(&mut world, 0, Some(ViewMode::Bounce))?;
    let shade = sample(&mut world, 2, None)?;
    let after = sample(&mut world, 4, None)?;
    world.scene.light_mut(0).color = [0.; 3];
    let sky_only = sample(&mut world, 0, Some(ViewMode::Bounce))?;
    let diffuse = sample(&mut world, 2, None)?;
    eprintln!("wall trace {before:?} -> {shade:?} -> {after:?}, sky {sky_only:?} -> {diffuse:?}");
    world.scene.push_light(Light {
        position: Vec3::new(0., 2., 2.),
        direction: Vec3::ZERO,
        color: [3.; 3],
    });
    // With a point lamp on, two changes of sunlight must leave the same
    // reflected lamp contribution. Move the lamp behind the wall and
    // restore it without waiting for a new field.
    world.scene.light_mut(1).color = [0.18; 3];
    let lamp_only = sample(&mut world, 0, Some(ViewMode::Bounce))?;
    world.scene.light_mut(0).color = [3.; 3];
    let both = sample(&mut world, 0, None)?;
    world.scene.light_mut(0).color = [0.; 3];
    let returned = sample(&mut world, 0, None)?;
    world.scene.light_mut(1).position.z = -12.;
    let moved = sample(&mut world, 0, None)?;
    world.scene.light_mut(1).position.z = 2.;
    let restored = sample(&mut world, 0, None)?;
    let reference = lamp_only[SETTLE_FRAMES - 1];
    eprintln!("indirect lamp {reference}, sun {both:?}, return {returned:?}, moved {moved:?}, restored {restored:?}");
    for i in 0..SETTLE_FRAMES {
        assert!(both[i] > reference + 5 && moved[i] + 10 < reference);
        assert!(returned[i].abs_diff(reference) <= 2 && restored[i].abs_diff(reference) <= 2);
    }
    world.scene.light_mut(1).color = [3.; 3];
    let lit = sample(&mut world, 0, Some(ViewMode::Direct))?;
    let covered = sample(&mut world, 2, None)?;
    let released = sample(&mut world, 4, None)?;
    eprintln!("lamp trace {lit:?} -> {covered:?} -> {released:?}");
    world.scene.light_mut(1).color = [0.; 3];
    let dark = sample(&mut world, 4, Some(ViewMode::Direct))?;
    let last = SETTLE_FRAMES - 1;
    assert!(
        before[last] > shade[last] + 20,
        "(guard {})",
        genos_render::WEATHER_SHADOWS
    );
    assert!(sky_only[last] > 10 && lit[last] > dark[last] + 20 && lit[last] < 250);
    for i in 0..SETTLE_FRAMES {
        assert!(shade[i].abs_diff(sky_only[last]) <= 5, "shade frame {i}");
        assert!(after[i].abs_diff(before[last]) <= 5, "recovery frame {i}");
        assert!(diffuse[i].abs_diff(sky_only[last]) <= 5, "sky frame {i}");
        assert!(
            covered[i].abs_diff(lit[last]) <= 5 && released[i].abs_diff(lit[last]) <= 5,
            "local lamp frame {i}"
        );
    }

    // A small solar step must never expose the point lamp sum or an
    // unfinished exchange. Interrupt the second step with a cloud.
    world.scene.light_mut(0).color = [3.; 3];
    world.set_weather(Some(&cloud_field(0)?))?;
    settled(
        &mut owner.window,
        &mut owner.device,
        &world,
        &camera,
        DebugView {
            mode: ViewMode::Bounce,
            ..DebugView::default()
        },
    );
    for i in 0..2 * SETTLE_FRAMES {
        if i == 0 || i == SETTLE_FRAMES {
            world.scene.light_mut(0).direction.x += 0.0004;
        }
        let interrupted = i >= SETTLE_FRAMES + 4;
        if i == SETTLE_FRAMES + 4 {
            world.set_weather(Some(&cloud_field(2)?))?;
        }
        let frame = PresentedFrame::from_draw(
            &mut owner.window,
            &mut owner.device,
            &world,
            &camera,
        );
        let expected = if interrupted { shade[last] } else { before[last] };
        let red = wall_rgb(&frame)[0];
        assert!(
            red.abs_diff(expected) <= 5,
            "solar step frame {i} red {red}, expected {expected}"
        );
    }
    world.scene.light_mut(0).direction.x = 0.;

    // Translate one thinner cloud 32 m per draw. The camera, floor and
    // lamp stay fixed. Observe every frame without waiting between positions.
    world.scene.light_mut(0).color = [3.; 3];
    use genos_scene::weather::{Column, WeatherGrid};
    let dry = Column::new(0., 12., 4., [0.; 2]);
    let mut cloud = dry;
    cloud.layers[4].liquid_g_kg = 0.004;
    let mut sweep = Vec::new();
    for step in -24..=24 {
        let origin = [f64::from(step) * 32. - 1280., -256.];
        let grid = WeatherGrid::new(origin, [5, 1], 512., vec![dry, dry, cloud, dry, dry])?;
        world.set_weather(Some(&grid))?;
        if step == -24 {
            settled(
                &mut owner.window,
                &mut owner.device,
                &world,
                &camera,
                DebugView {
                    mode: ViewMode::Bounce,
                    ..DebugView::default()
                },
            );
        }
        let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        sweep.push(wall_rgb(&frame)[0]);
    }
    eprintln!("cloud sweep {sweep:?}");
    let centre = sweep.len() / 2;
    assert!(sweep[0] > sweep[centre] + 20);
    for i in 0..centre {
        assert!(
            sweep[i].abs_diff(sweep[2 * centre - i]) <= 5,
            "asymmetric pass at {i}"
        );
    }
    for (i, pair) in sweep.windows(2).enumerate() {
        let (brighter, darker) = if i < centre {
            (pair[0], pair[1])
        } else {
            (pair[1], pair[0])
        };
        assert!(
            darker <= brighter + 2 && brighter <= darker + 8,
            "bounce jump at {i}"
        );
    }
    // Move the bank onto the floor over a single tick with the sun held still.
    let bank = |cells| WeatherGrid::new([-1280., -256.], [5, 1], 512., cells);
    world.set_weather(Some(&bank(vec![cloud, dry, dry, dry, dry])?))?;
    world.set_cloud_phase(0, 0.);
    PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
    world.set_weather(Some(&bank(vec![dry, dry, cloud, dry, dry])?))?;
    let phases = (0..=16).map(|i| {
        world.set_cloud_phase(1, i as f32 / 16.);
        wall_rgb(&PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera))[0]
    }).collect::<Vec<_>>();
    eprintln!("cloud bounce during interpolation {phases:?}");
    assert!(phases[0] > phases[16] + 20);
    assert!(phases.windows(2).all(|w| w[1] <= w[0] + 2 && w[0] <= w[1] + 8));
    // Replay the same path one bounce interval at a time. While the
    // exchanges run, the wall must never show an unfinished filter.
    for step in 0_usize..=32 {
        world.set_cloud_phase(1, step as f32 / 32.);
        let previous = phases[step.saturating_sub(1) / 2];
        let target = phases[(step + 1) / 2];
        for frame in 1..=4 {
            let view = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            let red = wall_rgb(&view)[0];
            assert!(red <= previous + 3 && red + 3 >= target, "phase {step} frame {frame}: {red}");
            if frame == 4 && step % 2 == 0 {
                assert!(red.abs_diff(target) <= 2, "phase {step}: {red} vs {target}");
            }
        }
    }
    Ok(())
}

#[test]
fn terrain_bounces_sunlight_in_the_colour_of_the_sampled_texels() {
    use genos_render::{Bounds, DrawKind, Object, Surface, TerrainPatch, TerrainSample, TerrainVertex};
    let (_gpu, mut owner) = open();
    let mut wall = wall_bounce(&mut owner);
    let lit = wall(&ground_bounce_scene(0.0, 3.0, BounceScene::Open));
    let blue = wall(&ground_bounce_scene(0.5, 3.0, BounceScene::Open));
    let night = wall(&ground_bounce_scene(0.0, 0.0, BounceScene::Open));
    let shade = wall(&ground_bounce_scene(0.0, 3.0, BounceScene::Canopy));
    // The underside also intercepts skylight. Isolate the sun with the same canopy in place.
    let shade_night = wall(&ground_bounce_scene(0.0, 0.0, BounceScene::Canopy));
    eprintln!("wall indirect RGB: red {lit:?}, blue {blue:?}, no sun {night:?}, covered {shade:?}, covered no sun {shade_night:?}");
    assert!(
        lit[0] > blue[0] + 20 && blue[2] > lit[2] + 20,
        "ground colour missing (guard {})",
        genos_render::TERRAIN_BOUNCE
    );
    assert!(
        lit[0] > night[0] + 20 && lit[0] > shade[0] + 20 && shade[0].abs_diff(shade_night[0]) < 6,
        "reflected sunlight must stop in shade"
    );

    // Switch to a streamed tile and blend toward its parent in the same world.
    let mut world = ground_bounce_scene(0.0, 3.0, BounceScene::Open);
    world.objects.last_mut().expect("gravel").hidden = true;
    let fine = TerrainSample { height: 0.0, normal: [0.,1.,0.], color: [0.8,0.02,0.02] };
    let coarse = TerrainSample { color: [0.02,0.02,0.8], ..fine };
    let corners = [[-5., 2.8], [5., 2.8], [5., 0.], [-5., 0.]];
    let tile = [0, 1, 2, 0, 2, 3].map(|i| TerrainVertex::new(corners[i], fine, coarse));
    let surface = world.surfaces.len();
    world.surfaces.push(Surface { material_flags: genos_render::MAT_TERRAIN, ..Surface::default() });
    world.objects.push(Object {
        hidden: false, affects_light: false,
        bounds: Bounds { center: [0., 0., 1.4], half: [5., 0.1, 1.4] },
        kind: DrawKind::Terrain { patch: TerrainPatch::new(tile.to_vec()), surface, blend: 0.0 },
    });
    let tile_red = wall(&world);
    if let DrawKind::Terrain { blend, .. } = &mut world.objects.last_mut().expect("tile").kind {
        *blend = 1.0;
    }
    let tile_blue = wall(&world);
    eprintln!("wall indirect RGB over tile: fine {tile_red:?}, coarse {tile_blue:?}");
    assert!(tile_red[0] > tile_blue[0] + 20 && tile_blue[2] > tile_red[2] + 20, "stale terrain bounce");
}

#[test]
fn terrain_sky_lights_a_lid_more_than_its_shaded_side() {
    use genos_load::{GltfMesh, GltfScene, MeshInstance, PbrMaterial, Primitive};
    use genos_scene::{HdrSettings, Light, LightingPreset, LightingSettings, Sky, Vec3};

    let (_gpu, mut owner) = open();
    let mut world = card::empty_world();
    world.scene.lighting = LightingSettings::preset(LightingPreset::High);
    world.scene.hdr = HdrSettings::legacy_bytes();
    world.scene.sky = Some(Sky { color: [0.5; 3] });
    world.scene.push_light(Light {
        position: Vec3::ZERO,
        direction: Vec3::new(0.0, -1.0, 1.0),
        color: [2.0; 3],
    });
    // Two faces of one case share the same finish. Only the lid faces the sun.
    world.add_landscape(&GltfScene {
        meshes: vec![GltfMesh {
            primitives: vec![Primitive {
                positions: vec![
                    [-2., 0., 0.], [2., 0., 0.], [2., 2., 0.], [-2., 2., 0.],
                    [-2., 2., 0.], [2., 2., 0.], [2., 2., -3.], [-2., 2., -3.],
                ],
                normals: [[0., 0., 1.]; 4].into_iter().chain([[0., 1., 0.]; 4]).collect(),
                indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7],
                material: Some(0),
                ..Primitive::default()
            }],
            ..GltfMesh::default()
        }],
        instances: vec![MeshInstance {
            mesh: 0,
            transform: genos_render::identity_pose(),
            node_name: None,
            skin: None,
        }],
        materials: vec![PbrMaterial { metallic: 0.0, ..PbrMaterial::default() }],
        ..GltfScene::default()
    });
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(0.0, 4.0, 4.0), 0.0, -0.5_f32.atan());
    let mut sample = |world: &World, mode| {
        let view = DebugView { mode, ..DebugView::default() };
        let frame = settled(&mut owner.window, &mut owner.device, world, &camera, view);
        let width = usize::try_from(owner.device.width()).expect("width");
        let height = usize::try_from(owner.device.height()).expect("height");
        let mid = (height / 2) * width + width / 2;
        let light = frame.luma();
        [light[mid - 16 * width], light[mid + 16 * width]]
    };
    let open = sample(&world, ViewMode::Bounce);
    world.terrain_horizon_m = 64_000.0;
    let [lid, side] = sample(&world, ViewMode::Bounce);
    let [sun, shade] = sample(&world, ViewMode::Direct);
    // A perfectly reflecting ground should restore the open-sky reading.
    world.scene.lighting.ambient.ground = [1.0; 3];
    let white = sample(&world, ViewMode::Bounce);
    eprintln!("case [lid, side] open {open:?}, terrain [{lid}, {side}], white {white:?}, direct [{sun}, {shade}]");
    assert!(sun > 80.0 && shade < 3.0, "sun reached the back of the case");
    assert!(
        (lid - open[0]).abs() < 5.0 && side < lid
            && side > 0.5 * open[1] && side < 0.9 * open[1]
            && (white[1] - open[1]).abs() < 5.0,
        "terrain must replace sky below the horizon (guard {})",
        genos_render::TERRAIN_SKY
    );
}

#[test]
fn a_near_lamp_survives_a_crowded_landscape_and_still_casts_shadows() {
    landscape_sun::a_near_lamp_survives_a_crowded_landscape_and_still_casts_shadows();
}

#[test]
fn temporal_aa_stabilises_a_pan_across_thin_ribs() {
    landscape_sun::temporal_aa_stabilises_a_pan_across_thin_ribs();
}

#[test]
fn landscape_props_block_the_sun_until_hidden() {
    landscape_sun::landscape_props_block_the_sun_until_hidden();
}

#[test]
fn a_landscape_occlusion_map_only_attenuates_bounce() {
    use genos_load::{
        GltfMesh, GltfScene, Image, MeshInstance, PbrMaterial, Primitive, Sampler, TextureSlot,
    };
    use genos_scene::{HdrSettings, Light, LightingPreset, LightingSettings, Sky, Vec3};

    let (_gpu, mut owner) = open();
    let mut world = card::empty_world();
    world.scene.lighting = LightingSettings::preset(LightingPreset::High);
    world.scene.hdr = HdrSettings::legacy_bytes();
    world.scene.sky = Some(Sky { color: [0.6; 3] });
    world.scene.push_light(Light {
        position: Vec3::ZERO,
        direction: Vec3::new(0.0, -1.0, -1.0),
        color: [2.0; 3],
    });
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(0.0, 2.0, 3.0), 0.0, 0.0);
    let uv = vec![[0.75, 0.5]; 4];
    let chart = vec![[0.0, 0.5], [1.0, 0.5], [1.0, 0.5], [0.0, 0.5]];
    world.add_landscape(&GltfScene {
        meshes: vec![GltfMesh {
            primitives: vec![Primitive {
                positions: vec![[-3., 0., 0.], [3., 0., 0.], [3., 4., 0.], [-3., 4., 0.]],
                normals: vec![[0.0, 0.0, 1.0]; 4],
                texcoord_sets: vec![uv.clone(), chart],
                texcoords: uv,
                indices: vec![0, 1, 2, 0, 2, 3],
                material: Some(0),
                ..Primitive::default()
            }],
            ..GltfMesh::default()
        }],
        instances: vec![MeshInstance {
            mesh: 0,
            transform: genos_render::identity_pose(),
            node_name: None,
            skin: None,
        }],
        images: vec![Image {
            width: 2,
            height: 1,
            pixels: vec![0, 255, 255, 255, 255, 255, 255, 255],
        }],
        materials: vec![PbrMaterial {
            metallic: 0.0,
            occlusion_texture: Some(TextureSlot {
                image: 0,
                texcoord: 1,
                scale: 1.0,
                sampler: Sampler::default(),
            }),
            ..PbrMaterial::default()
        }],
        ..GltfScene::default()
    });
    let mut sample = |mode| {
        let view = DebugView {
            mode,
            ..DebugView::default()
        };
        let frame = settled(&mut owner.window, &mut owner.device, &world, &camera, view);
        let width = usize::try_from(owner.device.width()).expect("width");
        let height = usize::try_from(owner.device.height()).expect("height");
        let mid = (height / 2) * width + width / 2;
        let light = frame.luma();
        [light[mid - width / 4], light[mid + width / 4]]
    };
    let [dark, open] = sample(ViewMode::Bounce);
    let [left, right] = sample(ViewMode::Direct);
    eprintln!("landscape AO gate bounce [{dark}, {open}], direct [{left}, {right}]");
    assert!(
        open > 20.0 && dark < open * 0.25,
        "missing occlusion (guard {})",
        genos_render::GLTF_OCCLUSION
    );
    assert!(
        right > 50.0 && (left - right).abs() < 4.0,
        "occlusion changed direct light"
    );
}

#[test]
fn terrain_morph_moves_the_surface_and_blends_its_material() {
    use genos_render::{Bounds, DrawKind, Object, Surface, TerrainPatch, TerrainSample, TerrainVertex};
    let (_gpu, mut owner) = open();
    let mut world = card::empty_world();
    world.scene.lighting.cone.enabled = false;
    let mut camera = Camera::new(0.0, 0.0, 0.0);
    camera.pitch = -0.32;
    let fine = TerrainSample {
        height: camera.position.y - 2.5,
        normal: [0.0, 1.0, 0.0],
        color: [0.0, 1.0, 0.0],
    };
    let coarse = TerrainSample {
        height: camera.position.y - 0.8,
        normal: [0.8, 0.6, 0.0],
        color: [1.0, 1.0, 1.0],
    };
    let corners = [[-2.0, -7.0], [-2.0, -3.0], [2.0, -7.0], [2.0, -3.0]];
    let vertices = [0, 1, 2, 2, 1, 3].map(|i| TerrainVertex::new(corners[i], fine, coarse));
    let surface = world.surfaces.len();
    world.surfaces.push(Surface { material_flags: genos_render::MAT_TERRAIN, ..Surface::default() });
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds { center: [0.0, f32::midpoint(fine.height, coarse.height), -5.0], half: [2.0, 1.0, 2.0] },
        kind: DrawKind::Terrain { patch: TerrainPatch::new(vertices.to_vec()), surface, blend: 0.0 },
    });
    let width = usize::try_from(owner.device.width()).expect("width");
    let height = usize::try_from(owner.device.height()).expect("height");
    let samples = [0.0, 0.5, 1.0].map(|weight| {
        if let DrawKind::Terrain { blend, .. } = &mut world.objects.last_mut().expect("ground").kind {
            *blend = weight;
        }
        let mut capture = |mode| {
            owner.device.set_debug_view(DebugView { mode, ..DebugView::default() });
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera)
        };
        let frame = capture(ViewMode::Albedo);
        let pixel = |y| (y * width + width / 2) * 4;
        let top = (0..height.saturating_sub(3))
            .find(|&y| frame.pixels[pixel(y) + 1] > 220)
            .expect("green terrain");
        let at = pixel(top + 3);
        let normal = capture(ViewMode::Normal);
        (top, frame.pixels[at], normal.pixels[at + 1])
    });
    eprintln!("terrain morph gate (row, blue, normal y): {samples:?}");
    let [a, b, c] = samples;
    assert!(
        a.0 > b.0 + 5 && b.0 > c.0 + 5
            && a.1 < 10 && (80..220).contains(&b.1) && c.1 > 240
            && a.2.saturating_sub(b.2) > 4 && b.2.saturating_sub(c.2) > 4,
        "terrain morph (guard {}): {samples:?}",
        genos_render::TERRAIN_MORPH
    );
}

#[test]
fn anisotropic_normals_preserve_crosswise_detail_under_minification() {
    filtering::normal_contrast();
}

#[test]
fn minified_stripes_stay_stable_with_a_sharp_atlas_neighbour() {
    filtering::stripe_stability();
}

#[test]
fn shape_growth_preserves_the_previous_draw() {
    let (_gpu, mut owner) = open();
    let mut world = card::empty_world();
    world.scene.lighting.cone.enabled = false;
    let camera = Camera::new(0.0, 0.0, 0.0);
    owner.device.set_debug_view(DebugView { mode: ViewMode::Albedo, ..DebugView::default() });
    let mut counts = Vec::new();
    // The first two cards share a page. The blue card needs another page.
    for (x, copies, rgb) in [
        (-1.0, 1, [0.0, 1.0, 0.0]),
        (1.0, 1024, [1.0, 0.0, 1.0]),
        (0.0, 320, [0.0, 0.0, 1.0]),
        (0.0, 16, [0.0, 0.0, 1.0]),
        (1.0, 1025, [1.0, 0.0, 1.0]),
    ] {
        let mut panel = card::card(0, x, camera.position.y, -4.0, 0.8, 1.0);
        if let genos_render::DrawKind::Mesh { vertices, texcoords, color, surface, .. } = &mut panel.kind {
            *surface = None;
            *color = rgb;
            *vertices = vertices.repeat(copies).into();
            std::sync::Arc::make_mut(texcoords).clear();
        }
        world.objects.push(panel);
        if copies == 320 {
            owner.device.fail_next_device_allocs(1);
        } else if copies == 1025 {
            // Replace a card on the first page while the second stays visible.
            owner.device.set_heap_budget_override(Some((2 << 30, 2 << 30)));
            world.objects[2].hidden = true;
        }
        let before = owner.device.vk_traffic();
        let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        if copies == 16 {
            // A small addition after the allocation retry needs only staging and readback.
            let traffic = owner.device.vk_traffic().since(&before);
            assert!(traffic.create_buffer <= 2, "replaced the pool again: {}", traffic.line());
        }
        let green = frame.pixels.as_chunks::<4>().0.iter().filter(|c| c[1] > 220 && c[0] < 30).count();
        let magenta = frame.pixels.as_chunks::<4>().0.iter().filter(|c| c[1] < 30 && c[0] > 220 && c[2] > 220).count();
        let blue = frame.pixels.as_chunks::<4>().0.iter().filter(|c| c[0].min(c[2]) < 30 && c[1] < 30 && c[0].max(c[2]) > 220).count();
        counts.push((green, magenta, blue));
    }
    eprintln!("shape growth (resident, added): {counts:?}");
    assert!(counts[0].0 > 100 && counts[0].1 == 0 && counts[1].1 > 100);
    assert_eq!(counts[0].0, counts[1].0, "lost resident shape (guard {})", genos_render::SHAPE_GROWTH);
    assert_eq!(counts[1].0, counts[2].0);
    assert_eq!(counts[1].1, counts[2].1);
    assert!(counts[2].2 > 100);
    assert_eq!(counts[2], counts[3], "cards changed after the retry");
    assert_eq!(counts[3], counts[4], "cards changed across pages");
}

fn river_bed_and_deck() -> World {
    use genos_scene::{Floor, Vec3};

    let mut scene = Scene::empty(Floor {
        position: Vec3::new(0.0, -2.0, 0.0),
        half_x: 50.0,
        half_z: 50.0,
        color: [0.6, 0.45, 0.22],
    });
    scene.lighting.cone.enabled = false;
    let mut world = World::from_scene(scene);
    let mut deck = card::card(0, 0.0, 0.0, 0.0, 2.0, 1.0);
    deck.bounds = genos_render::Bounds {
        center: [0.0, 1.2, 0.0],
        half: [5.0, 0.01, 0.8],
    };
    if let genos_render::DrawKind::Mesh {
        vertices, surface, ..
    } = &mut deck.kind
    {
        *surface = None;
        for point in std::sync::Arc::make_mut(vertices) {
            *point = [point[0] * 5.0, 1.2, -point[1] * 0.8];
        }
    }
    world.objects.push(deck);
    let river = |z: f64| genos_scene::water::RiverPoint {
        center: genos_scene::water::WidePos::new(0.0, 0.01 * z, z),
        width: 5.0,
        depth: 2.0,
        speed: 1.5,
    };
    world
        .scene
        .water
        .add_river(vec![river(20.0), river(-20.0)])
        .expect("river");
    world
}

fn ocean_swell() -> genos_scene::water::Water {
    use genos_scene::water::{GerstnerWave, Water};
    let mut water = Water::new();
    water
        .add_ocean(
            0.0,
            2.0,
            vec![GerstnerWave {
                direction: [0.2, 1.0],
                amplitude: 0.28,
                wavelength: 6.0,
                speed: 1.0,
                steepness: 0.5,
            }],
        )
        .expect("ocean");
    water
}

#[test]
fn water_flows_below_a_dry_deck() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let width = usize::try_from(renderer.width()).expect("width");
    let height = usize::try_from(renderer.height()).expect("height");
    let mut camera = Camera::new(0.0, 6.0, 0.0);
    camera.position.y = 4.0;
    camera.pitch = -0.6;
    let mut world = river_bed_and_deck();
    world.scene.reflections.water = false;
    renderer.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut draw =
        |world: &World, camera: &Camera| PresentedFrame::from_draw(window, renderer, world, camera);
    let dry = draw(&world, &camera);
    world.scene.reflections.water = true;
    let wet = draw(&world, &camera);
    world.scene.water_seconds = 0.25;
    let moved = draw(&world, &camera);
    let frozen = draw(&world, &camera);
    let sample = |frame: &PresentedFrame, x: usize, y: usize| {
        let at = (y * width + x) * 4;
        [frame.pixels[at], frame.pixels[at + 1], frame.pixels[at + 2]]
    };
    let deck = |frame: &PresentedFrame| sample(frame, width / 2, height * 7 / 20);
    let bank = |frame: &PresentedFrame| sample(frame, width / 8, height * 3 / 4);
    let channel = |frame: &PresentedFrame| sample(frame, width / 2, height * 3 / 4);
    let changes = |before: &PresentedFrame, after: &PresentedFrame| {
        (height * 2 / 3..height * 5 / 6)
            .flat_map(|y| (width * 2 / 5..width * 3 / 5).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                sample(before, x, y)
                    .into_iter()
                    .zip(sample(after, x, y))
                    .any(|(a, b)| a.abs_diff(b) > 3)
            })
            .count()
    };
    let river_change = changes(&wet, &moved);
    let still = changes(&moved, &frozen);
    eprintln!(
        "water gate deck {:?} -> {:?} bank {:?} -> {:?} channel {:?} -> {:?} changed {river_change} frozen {still}",
        deck(&dry), deck(&wet), bank(&dry), bank(&wet), channel(&dry), channel(&wet)
    );

    camera.position.y = -0.45;
    camera.pitch = 0.0;
    let below = draw(&world, &camera);
    world.scene.reflections.water = false;
    let clear = draw(&world, &camera);
    world.scene.reflections.water = true;
    world.scene.water = ocean_swell();
    camera.position.y = 1.0;
    camera.pitch = -0.18;
    let ocean = draw(&world, &camera);
    world.scene.water_seconds += 1.0;
    let swell = draw(&world, &camera);
    let ocean_change = changes(&ocean, &swell);
    eprintln!(
        "water gate ocean {ocean_change} submerged {:?} -> {:?}",
        channel(&clear),
        channel(&below)
    );
    assert!(
        deck(&dry)[0] > 200 && deck(&wet) == deck(&dry),
        "the water covered the deck"
    );
    assert_eq!(bank(&dry), bank(&wet), "water spilled onto the bank");
    assert!(
        channel(&dry)[2].saturating_sub(channel(&wet)[2]) > 20,
        "background visible without water absorption"
    );
    assert!(
        channel(&clear)[2].saturating_sub(channel(&below)[2]) > 20,
        "missing underwater absorption"
    );
    assert_eq!(still, 0, "current moved while the clock was paused");
    assert!(
        river_change > width,
        "no visible current (guard {})",
        genos_render::WATER_CLOCK
    );
    assert!(
        ocean_change > width,
        "no visible swell (guard {})",
        genos_render::WATER_CLOCK
    );
}

#[test]
fn river_motion_reaches_the_far_bank() {
    use genos_scene::water::{RiverPoint, Water, WidePos};
    let (_gpu, mut owner) = open();
    let width = usize::try_from(owner.device.width()).expect("width");
    let height = usize::try_from(owner.device.height()).expect("height");
    let mut world = river_bed_and_deck();
    world.objects.clear();
    world.scene.water = Water::new();
    world.scene.water.add_river([-200., 200.].map(|x| RiverPoint {
        center: WidePos::new(x, 0., 0.),
        width: 62.,
        depth: 3.,
        speed: 1.3,
    }).to_vec()).expect("channel");
    let mut camera = Camera::new(0., 30., 0.);
    camera.position.y = 7.;
    camera.pitch = -(7_f32 / 53.).atan();
    owner.device.set_debug_view(DebugView { mode: ViewMode::Albedo, ..DebugView::default() });
    // At this angle the centre rows land beyond the old 42 m ripple cutoff.
    let mut strip = |world: &mut World, seconds| {
        world.scene.water_seconds = seconds;
        let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera);
        let offset = (height / 2 - 1) * width * 4;
        frame.pixels[offset..offset + 2 * width * 4].to_vec()
    };
    let old = strip(&mut world, 0.);
    let changes = |a: &[u8], b: &[u8]| {
        a.iter().zip(b).filter(|(x, y)| x.abs_diff(**y) > 2).count()
    };
    let quiet = changes(&old, &strip(&mut world, 1.5));
    world.scene.water.enable_river_motion(0, &[]).expect("moving water");
    let first = strip(&mut world, 0.);
    let later = strip(&mut world, 1.5);
    let moved = changes(&first, &later);
    let frozen = changes(&later, &strip(&mut world, 1.5));
    eprintln!("53 m across the river, changed channels: quiet {quiet}, moving {moved}, frozen {frozen}");
    assert_eq!(frozen, 0, "the far bank moved while the clock was paused");
    assert!(
        moved > quiet + width / 4,
        "no visible river motion at the far bank (guard {})",
        genos_render::WATER_CLOCK
    );
}

#[test]
fn a_wake_requires_motion_through_water() {
    use genos_render::WaterMotion;
    use genos_scene::Vec3;

    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    renderer.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut camera = Camera::new(0.0, 6.0, 0.0);
    camera.position.y = 4.0;
    camera.pitch = -0.6;
    let mut world = river_bed_and_deck();
    let mut draw = |world: &World| PresentedFrame::from_draw(window, renderer, world, &camera);
    let base = draw(&world);
    let changes = |other: &PresentedFrame| {
        base.pixels.as_chunks::<4>().0.iter().zip(other.pixels.as_chunks::<4>().0)
            .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 3))
            .count()
    };
    world.water_motions.push(WaterMotion {
        center: Vec3::new(0.0, 0.0, 2.5),
        velocity: Vec3::new(0.0, -0.015, -1.5),
        half_width: 0.55,
        half_height: 0.3,
    });
    assert_eq!(changes(&draw(&world)), 0, "drifting with the river");
    world.water_motions[0].velocity = Vec3::Z * 2.0;
    world.water_motions[0].center.y = 2.0;
    assert_eq!(changes(&draw(&world)), 0, "airborne above the water");
    world.water_motions[0].center.y = 0.0;
    let count = changes(&draw(&world));
    eprintln!("wake changed {count} pixels against the current");
    assert!(count > 100, "missing wake (guard {})", genos_render::WATER_WAKE);
}

#[test]
fn the_gpu_ocean_matches_the_sampled_waterline() {
    use genos_scene::water::{GerstnerWave, Water};

    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    renderer.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut world = river_bed_and_deck();
    for (x, y, z, time, depth) in [
        (-0.375, 2.1, 5.25, 3.25, 2.0),
        (0.1, -0.85, 3.125, 0.75, 2.0),
        (0.25, 1.3, 4.0, 2.5, 0.2),
        (24_001.25, 1.6, -23_998.75, 8_192.5, 2.0),
    ] {
        let mut camera = Camera::new(x, z, 0.0);
        camera.position.y = y;
        camera.pitch = if y > 0.0 { -0.56 } else { 0.84 };
        let mut water = Water::new();
        water
            .add_ocean(
                0.0,
                depth,
                vec![
                    GerstnerWave {
                        direction: [1.0, 0.3],
                        amplitude: 0.32,
                        wavelength: 6.0,
                        speed: 2.0,
                        steepness: 0.95,
                    },
                    GerstnerWave {
                        direction: [-0.6, 1.0],
                        amplitude: 0.09,
                        wavelength: 3.0,
                        speed: 1.5,
                        steepness: 0.8,
                    },
                ],
            )
            .expect("ocean");
        world.scene.water = water;
        world.scene.water_seconds = time;
        world.scene.reflections.crest_foam = depth < 1.0 || time > 8000.0;
        let ocean = PresentedFrame::from_draw(window, renderer, &world, &camera);
        // A distant local override forces bank clipping and the CPU water sampler.
        world
            .scene
            .water
            .add_lake(
                vec![[1e5, 1e5], [1e5 + 1.0, 1e5], [1e5, 1e5 + 1.0]],
                1.0,
                2.0,
            )
            .expect("lake");
        let reference = PresentedFrame::from_draw(window, renderer, &world, &camera);
        let changed = ocean
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(reference.pixels.as_chunks::<4>().0)
            .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 2))
            .count();
        let pixels = ocean.pixels.len() / 4;
        eprintln!("ocean at ({x}, {y}, {z}) time {time} differs in {changed}/{pixels} pixels");
        assert!(
            changed * 1000 < pixels,
            "ocean diverged from CPU water (guard {})",
            genos_render::OCEAN_WAVES
        );
    }
}

#[test]
fn crest_foam_tracks_compressed_waves() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let width = usize::try_from(renderer.width()).expect("width");
    let height = usize::try_from(renderer.height()).expect("height");
    renderer.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut camera = Camera::new(0.0, 6.0, 0.0);
    camera.position.y = 4.0;
    camera.pitch = -0.6;
    let mut world = river_bed_and_deck();
    let mut draw = |world: &World| PresentedFrame::from_draw(window, renderer, world, &camera);
    for waves in [false, true] {
        if waves {
            world.scene.water = ocean_swell();
        } else {
            world.scene.water = genos_scene::water::Water::new();
            world.scene.water.add_ocean(0.0, 2.0, vec![]).expect("flat sea");
        }
        world.scene.reflections.crest_foam = false;
        let base = draw(&world);
        world.scene.reflections.crest_foam = true;
        let foamy = draw(&world);
        let deck = (height * 7 / 20) * width + width / 2;
        let a = base.pixels.as_chunks::<4>().0;
        let b = foamy.pixels.as_chunks::<4>().0;
        assert_eq!(a[deck], b[deck]);
        if waves {
            let brighter = a.iter().zip(b).filter(|(x, y)| y[1].saturating_sub(x[1]) > 8).count();
            eprintln!("foam brightened {brighter} pixels");
            assert!(brighter > 100 && brighter < a.len() / 2,
                "compressed crests must brighten locally (guard {})", genos_render::CREST_FOAM);
        } else {
            assert_eq!(a.iter().zip(b).filter(|(x,y)| x != y).count(), 0);
        }
    }
}

#[test]
fn water_colour_follows_daylight_and_submerged_depth() {
    use genos_scene::{Light, Vec3};
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let width = usize::try_from(renderer.width()).expect("width");
    let height = usize::try_from(renderer.height()).expect("height");
    // Albedo keeps the underlying scene independent of the directional light.
    renderer.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut world = river_bed_and_deck();
    let mut camera = Camera::new(0.0, 6.0, 0.0);
    camera.position.y = 4.0;
    camera.pitch = -0.6;
    let mut draw = |world: &World, camera: &Camera| {
        let frame = PresentedFrame::from_draw(window, renderer, world, camera);
        let sample = |y: usize| frame.pixels.as_chunks::<4>().0[y * width + width / 2];
        (sample(height * 7 / 20), sample(height * 3 / 4))
    };
    let sky = draw(&world, &camera);
    world.scene.set_lights(vec![Light {
        position: Vec3::ZERO,
        direction: Vec3::new(0.0, -1.0, 0.0),
        color: [2.4, 2.27, 2.08],
    }]);
    let sun = draw(&world, &camera);
    assert_eq!(sky.0, sun.0, "the dry deck changed");
    eprintln!("water BGRA sky {:?} sun {:?}", sky.1, sun.1);
    assert!(
        sun.1[1] > sky.1[1].saturating_add(8),
        "the sun did not light the water (guard {})",
        genos_render::WATER_LIGHT
    );

    // Same camera, floor, view distance and light. Only the water above them changes.
    camera.position.y = -0.5;
    camera.pitch = -0.9;
    let mut submerged = |level: f64, depth: f32| {
        world.scene.water = genos_scene::water::Water::new();
        world.scene.water.add_ocean(level, depth, vec![]).expect("water");
        draw(&world, &camera).1
    };
    let shallow = submerged(0.0, 2.0);
    let deep = submerged(4.0, 6.0);
    eprintln!("submerged BGRA shallow {shallow:?} deep {deep:?}");
    assert!(shallow[2] > deep[2].saturating_add(8), "no red attenuation with depth");
    assert!(u32::from(deep[0]) * u32::from(shallow[2])
        > u32::from(shallow[0]) * u32::from(deep[2]), "red must fall off faster than blue");
}

#[test]
fn water_appearance_follows_the_region_and_the_eye() {
    use genos_scene::water::{Water, WaterAppearance};

    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let width = usize::try_from(renderer.width()).expect("width");
    let height = usize::try_from(renderer.height()).expect("height");
    renderer.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut world = river_bed_and_deck();
    world.scene.water = Water::new();
    let ocean = world.scene.water.add_ocean(0.0, 2.0, vec![]).expect("ocean");
    let lake = world.scene.water.add_lake(
        vec![[-20.0, -20.0], [0.0, -20.0], [0.0, 20.0], [-20.0, 20.0]], 0.0, 2.0,
    ).expect("lake");
    let mut camera = Camera::new(0.0, 6.0, 0.0);
    camera.position.y = 4.0;
    camera.pitch = -0.6;
    let mut sample = |world: &World, camera: &Camera, x: usize| {
        let frame = PresentedFrame::from_draw(window, renderer, world, camera);
        frame.pixels.as_chunks::<4>().0[height * 3 / 4 * width + x]
    };
    let red = WaterAppearance { color: [0.9, 0.05, 0.02], clarity: 0.4 };
    let blue = WaterAppearance { color: [0.02, 0.05, 0.9], clarity: 0.4 };
    world.scene.water.set_appearance(lake, red).expect("lake color");
    world.scene.water.set_appearance(ocean, blue).expect("sea color");
    let left = sample(&world, &camera, width / 4);
    let right = sample(&world, &camera, 3 * width / 4);
    eprintln!("adjacent water BGRA {left:?} {right:?}");
    assert!(left[2] > right[2].saturating_add(30) && right[0] > left[0].saturating_add(30),
        "the two regions must have separate colors (guard {})", genos_render::WATER_APPEARANCE);
    world.scene.water.set_appearance(lake, WaterAppearance { clarity: 5.0, ..red }).expect("clarity");
    assert_eq!(sample(&world, &camera, 3 * width / 4), right);
    assert!(sample(&world, &camera, width / 4)[1] > left[1].saturating_add(15));
    camera.position.y = -0.4;
    camera.pitch = -0.9;
    camera.position.x = -2.0;
    world.scene.water.set_appearance(lake, red).expect("restore");
    let below = sample(&world, &camera, width / 2);
    camera.position.x = 2.0;
    let other = sample(&world, &camera, width / 2);
    eprintln!("submerged regions BGRA {below:?} {other:?}");
    // The underwater path loses red faster than blue. Require a channel
    // reversal and at least twice the intensity in each region's own band.
    assert!(below[2] > below[0] && other[0] > other[2]);
    assert!(below[2] > other[2].saturating_mul(2) && other[0] > below[0].saturating_mul(2));
    world.scene.water.set_appearance(ocean, WaterAppearance { clarity: 5.0, ..blue }).expect("clear sea");
    let clear = sample(&world, &camera, width / 2);
    assert!(clear[1] > other[1].saturating_add(15));
}

#[test]
fn a_visible_object_colours_its_water_reflection() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let width = usize::try_from(renderer.width()).expect("width");
    let height = usize::try_from(renderer.height()).expect("height");
    renderer.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut world = card::empty_world();
    world.scene.water.add_ocean(0.0, 5.0, vec![]).expect("ocean");
    let mut camera = Camera::new(0.0, 5.0, 0.0);
    camera.position.y = 1.4;
    camera.pitch = -0.13;
    let mut draw = |rgb, enabled| {
        let mut panel = card::card(0, 0.0, 1.5, -4.0, 2.0, 1.0);
        if let genos_render::DrawKind::Mesh { color, surface, .. } = &mut panel.kind {
            *surface = None;
            *color = rgb;
        }
        world.objects = vec![panel];
        world.scene.reflections.water_reflections = enabled;
        PresentedFrame::from_draw(window, renderer, &world, &camera)
    };
    let red = draw([1.0, 0.0, 0.0], true);
    let green = draw([0.0, 1.0, 0.0], true);
    let off_red = draw([1.0, 0.0, 0.0], false);
    let off_green = draw([0.0, 1.0, 0.0], false);
    let pixels = |frame: &PresentedFrame, x: usize, y: usize| {
        frame.pixels.as_chunks::<4>().0[y * width + x]
    };
    let object = (width / 2, height * 3 / 8);
    assert_eq!(pixels(&red, object.0, object.1), pixels(&off_red, object.0, object.1));
    let mut hits = 0;
    for y in height * 3 / 5..height {
        for x in width / 3..width * 2 / 3 {
            assert_eq!(pixels(&off_red, x, y), pixels(&off_green, x, y));
            let a = pixels(&red, x, y);
            let b = pixels(&green, x, y);
            if a[2] > b[2].saturating_add(6) && b[1] > a[1].saturating_add(6) {
                hits += 1;
            }
        }
    }
    eprintln!("water reflection followed the panel on {hits} pixels");
    assert!(hits > 200, "no reflected object (guard {})", genos_render::WATER_REFLECTIONS);
}

#[test]
fn caustics_light_submerged_surfaces_only_in_sunlight() {
    use genos_scene::{Caustics, Light, Vec3};
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let width = usize::try_from(renderer.width()).expect("width");
    let height = usize::try_from(renderer.height()).expect("height");
    renderer.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut world = river_bed_and_deck();
    world.scene.water = genos_scene::water::Water::new();
    world.scene.water.add_ocean(0.0, 2.0, vec![]).expect("ocean");
    let mut camera = Camera::new(0.0, 6.0, 0.0);
    camera.position.y = 4.0;
    camera.pitch = -0.6;
    let mut draw = |world: &mut World, camera: &Camera, mode, time| {
        world.scene.reflections.caustics = mode;
        world.scene.water_seconds = time;
        PresentedFrame::from_draw(window, renderer, world, camera)
    };
    let changes = |a: &PresentedFrame, b: &PresentedFrame| {
        a.pixels.as_chunks::<4>().0.iter().zip(b.pixels.as_chunks::<4>().0)
            .filter(|(left, right)| left[1].abs_diff(right[1]) > 5).count()
    };
    let unlit = draw(&mut world, &camera, Caustics::Off, 0.0);
    assert!(unlit.pixels == draw(&mut world, &camera, Caustics::Image, 0.0).pixels);
    world.scene.set_lights(vec![Light {
        position: Vec3::ZERO,
        direction: Vec3::new(0.3, -1.0, 0.1),
        color: [1.3; 3],
    }]);
    let base = draw(&mut world, &camera, Caustics::Off, 0.0);
    let lit = draw(&mut world, &camera, Caustics::Image, 0.0);
    let deck = (height * 7 / 20 * width + width / 2) * 4;
    assert_eq!(base.pixels[deck..deck + 4], lit.pixels[deck..deck + 4]);
    let above = changes(&base, &lit);
    camera.position.y = -0.45;
    camera.pitch = -0.8;
    let base = draw(&mut world, &camera, Caustics::Off, 0.0);
    let first = draw(&mut world, &camera, Caustics::Image, 0.0);
    let next = draw(&mut world, &camera, Caustics::Image, 0.5);
    let still = draw(&mut world, &camera, Caustics::Image, 0.5);
    let below = changes(&base, &first);
    let moving = changes(&first, &next);
    eprintln!("caustic pixels from above {above} below {below} moving {moving}");
    assert!(above > 100 && below > 100 && moving > 100,
        "sunlight should focus on the moving pattern (guard {})", genos_render::WATER_CAUSTICS);
    assert_eq!(changes(&still, &next), 0);
    world.scene.reflections.mirror_views = 1;
    world.scene.reflections.rays = 0;
    assert_eq!(changes(&base, &draw(&mut world, &camera, Caustics::Image, 0.0)), 0);
}

#[test]
fn surfacing_splits_the_view_at_the_waterline() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    renderer.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let width = usize::try_from(renderer.width()).expect("width");
    let height = usize::try_from(renderer.height()).expect("height");
    let mut world = river_bed_and_deck();
    world.scene.water = genos_scene::water::Water::new();
    world.scene.water.add_ocean(0.0, 2.0, vec![]).expect("ocean");
    let mut camera = Camera::new(0.0, 6.0, 0.0);
    camera.position.y = 0.0;
    let mut bands = |pitch| {
        camera.pitch = pitch;
        world.scene.reflections.water = false;
        let dry = PresentedFrame::from_draw(window, renderer, &world, &camera);
        world.scene.reflections.water = true;
        let wet = PresentedFrame::from_draw(window, renderer, &world, &camera);
        [1, 2, 3].map(|quarter| {
            let row = (height * quarter / 4) * width;
            (width / 4..3 * width / 4).filter(|&x| {
                let i = 4 * (row + x);
                (i..i + 3).any(|c| dry.pixels[c].abs_diff(wet.pixels[c]) > 10)
            }).count()
        })
    };
    let flat = bands(0.0);
    let up = bands(0.15);
    let down = bands(-0.15);
    eprintln!("waterline changes at three heights, level {flat:?}, up {up:?}, down {down:?}");
    assert!(
        flat[0] == 0 && flat[2] > width / 3 && up[1] == 0 && down[1] > width / 3,
        "the waterline must cross the image (guard {})", genos_render::WATERLINE
    );
}

#[test]
fn prepared_water_matches_a_serial_draw_with_a_changing_overlay() {
    use genos_render::{ScreenRect, WaterFrame};
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    renderer.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut world = river_bed_and_deck();
    let extent = [renderer.width(), renderer.height()];
    let mut camera = Camera::new(0.0, 6.0, 0.0);
    for (ocean, y, pitch) in [(false, 4.0, -0.6), (true, -0.45, 0.2), (true, 2.0, -0.6)] {
        if ocean {
            world.scene.water = ocean_swell();
        }
        world.scene.water_seconds = 0.75;
        camera.position.y = y;
        camera.pitch = pitch;
        let expected = PresentedFrame::from_draw(window, renderer, &world, &camera);
        let snapshot = WaterFrame::prepare(world.clone(), camera.clone(), extent);
        world.scene.water_seconds = 2.0;
        let overlay = [ScreenRect { x: 8.0, y: 8.0, w: 16.0, h: 12.0, color: [1.0, 0.0, 0.0] }];
        for ui in [&overlay[..], &[]] {
            let _ = window.pump();
            let pixels = renderer.draw_water_frame(&snapshot, ui, true, false)
                .expect("draw prepared water").expect("readback");
            let skip = usize::try_from(extent[0]).expect("width") * 4 * 24;
            let changed = expected.pixels[skip..].iter().zip(&pixels[skip..])
                .filter(|(a,b)| a.abs_diff(**b) > 1).count();
            assert_eq!(changed, 0, "prepared draw diverged at Y {y} (guard {})",
                genos_render::PREPARED_WATER);
        }
    }
}

#[test]
fn ordinary_draws_start_water_only_for_wet_worlds() {
    use genos_scene::water::Water;
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    renderer.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut world = river_bed_and_deck();
    let mut camera = Camera::new(0.0, 6.0, 0.0);
    camera.position.y = 4.0;
    camera.pitch = -0.6;
    let river = std::mem::take(&mut world.scene.water);
    let dry = PresentedFrame::from_draw(window, renderer, &world, &camera);
    assert!(!renderer.water_worker_stats().started);

    // These calls use the public game path, including the first frame after
    // a region edit. A result from the old view must never appear on screen.
    world.scene.water = river;
    for ocean in [false, true] {
        if ocean {
            world.scene.water = ocean_swell();
            world.scene.water_seconds = 1.25;
            camera.position.y = -0.25;
            camera.pitch = 0.2;
        }
        let extent = [renderer.width(), renderer.height()];
        let reference = genos_render::WaterFrame::prepare(world.clone(), camera.clone(), extent);
        let before = renderer.water_worker_stats().prepared_draws;
        for _ in 0..32 {
            let frame = PresentedFrame::from_draw(window, renderer, &world, &camera);
            let _ = window.pump();
            let expected = renderer
                .draw_water_frame(&reference, &[], true, false)
                .expect("draw reference")
                .expect("read reference");
            assert_eq!(
                frame
                    .pixels
                    .iter()
                    .zip(expected)
                    .filter(|(x, y)| x.abs_diff(*y) > 1)
                    .count(),
                0,
                "stale or missing water (guard {})",
                genos_render::WATER_WORKER
            );
            if renderer.water_worker_stats().prepared_draws > before {
                break;
            }
        }
        assert!(renderer.water_worker_stats().prepared_draws > before);
    }
    world.scene.water = Water::new();
    camera.position.y = 4.0;
    camera.pitch = -0.6;
    let after = PresentedFrame::from_draw(window, renderer, &world, &camera);
    assert_eq!(
        dry.pixels
            .iter()
            .zip(after.pixels)
            .filter(|(x, y)| x.abs_diff(*y) > 1)
            .count(),
        0
    );
}

#[test]
fn strand_guides_move_the_tips_but_leave_roots_planted() {
    use genos_foliage::{strand::{Batch, Root}, Wind};
    use genos_math::Vec3;
    use genos_render::foliage::StrandDraw;

    let (_gpu, mut owner) = open();
    let mut world = card::empty_world();
    world.scene.lighting.cone.enabled = false;
    let camera = Camera::new(0., 0., 0.);
    let base = Vec3::new(-0.5, camera.position.y - 0.7, -3.);
    let roots = (0..16_u16).map(|i| {
        let u = f32::from(i) / 15.;
        Root {
            position: base + Vec3::X * u, direction: Vec3::Y, length: 1.4,
            width: 0.16, uv: [u, 0.5],
        }
    }).collect();
    let mut batch = Batch::new(
        [base, base + Vec3::X, base + Vec3::Z, base + Vec3::X + Vec3::Z],
        Vec3::Y, 1.4, roots
    ).expect("patch");
    let mut draw = StrandDraw::new(&mut world, &batch, [0., 1., 0.]);
    owner.device.set_debug_view(DebugView { mode: ViewMode::Albedo, ..DebugView::default() });
    let width = usize::try_from(owner.device.width()).expect("width");
    let mut capture = |world: &World| {
        let image = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera);
        let rows: Vec<_> = image.pixels.chunks_exact(width * 4).enumerate().filter_map(|(y, row)| {
            let right = row.as_chunks::<4>().0.iter().rposition(|p| p[1] > 40 && p[0] < 15 && p[2] < 15)?;
            Some((y, right))
        }).collect();
        assert!(rows.len() > 20, "missing blades: {} green rows", rows.len());
        (rows[4], rows[rows.len()-1])
    };
    let (tip, root) = capture(&world);
    batch.step(0.5, 0., &Wind::new(Vec3::X * 12., 0., 0), &[]);
    draw.sync(&mut world, &batch);
    let (bent, planted) = capture(&world);
    eprintln!("strand rows and right edges: {tip:?}/{root:?} -> {bent:?}/{planted:?}");
    assert!(
        bent.1 > tip.1 + 12 && bent.0 > tip.0 + 3,
        "tips must bend downwind (guard {})",
        genos_render::STRAND_BEND
    );
    assert!(planted.0.abs_diff(root.0) <= 1 && planted.1.abs_diff(root.1) <= 2, "root slipped");
}

fn grass_paint() -> genos_foliage::grass::Stroke {
    genos_foliage::grass::Stroke {
        center: [0.; 2],
        radius: 12_000.,
        density: 240,
        length: [0.3, 0.6],
        width: 0.027,
        seed: 37,
    }
}

fn grass_terrain() -> World {
    use genos_render::{
        Bounds, DrawKind, Object, Surface, TerrainPatch, TerrainSample, TerrainVertex,
    };
    let mut world = card::empty_world();
    world.scene.lighting.cone.enabled = false;
    world.terrain_horizon_m = 12000.;
    let tile = TerrainSample {
        height: 0.,
        normal: [0., 1., 0.],
        color: [0.49, 0.09, 0.04],
    };
    let corners = [
        [-8000., -8000.],
        [-8000., 8000.],
        [8000., -8000.],
        [8000., 8000.],
    ];
    let vertices = [0, 1, 2, 2, 1, 3].map(|i| TerrainVertex::new(corners[i], tile, tile));
    let surface = world.surfaces.len();
    world.surfaces.push(Surface {
        material_flags: genos_render::MAT_TERRAIN,
        ..Surface::default()
    });
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [0.; 3],
            half: [8000., 0.1, 8000.],
        },
        kind: DrawKind::Terrain {
            patch: TerrainPatch::new(vertices.to_vec()),
            surface,
            blend: 0.,
        },
    });
    world
}

#[test]
fn grass_polygon_paints_the_arms_and_leaves_the_notch_bare() {
    use genos_foliage::grass::Grass;
    let (_gpu, mut owner) = open();
    let mut world = grass_terrain();
    let mut camera = Camera::new(0., 0., 0.);
    camera.position.y = 640.;
    camera.pitch = -genos_scene::PITCH_LIMIT;
    camera.position.z = camera.position.y / (-camera.pitch).tan();
    camera.far = 20000.;
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut field = Grass::terrain(camera.position);
    let paint = grass_paint();
    let zone = vec![
        [-300., -300.],
        [300., -300.],
        [300., 0.],
        [0., 0.],
        [0., 300.],
        [-300., 300.],
    ];
    field
        .apply_zone(paint, vec![], false, vec![], zone.clone(), |_, _| None)
        .expect("paint L");
    let mut probe = |field: &Grass, phase: &str| {
        world.set_painted_cover(field);
        let shot = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let width = usize::try_from(owner.device.width()).expect("frame width");
        let height = usize::try_from(owner.device.height()).expect("frame height");
        let mut green = [0_u32; 4];
        for (i, p) in shot.pixels.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % width, i / width);
            if p[1] > p[0] && p[1] > p[2] {
                green[usize::from(x >= width / 2) + 2 * usize::from(y >= height / 2)] += 1;
            }
        }
        eprintln!("paint quadrants {phase} {width}x{height}: {green:?}");
        green
    };
    let painted = probe(&field, "paint");
    assert!(painted[..3].iter().all(|n| *n > 500) && painted[3] < 100);
    // Reversing an edge must not project its material fade into the interior.
    let mut reverse = Grass::terrain(camera.position);
    reverse
        .apply_zone(
            paint,
            vec![],
            false,
            vec![],
            zone.iter().copied().rev().collect(),
            |_, _| None,
        )
        .expect("reverse L");
    let reversed = probe(&reverse, "reverse");
    for (a, b) in painted.into_iter().zip(reversed) {
        assert!(a.abs_diff(b) <= 2);
    }
    // A triangle with the same bounding circle cuts most of the upper bar
    // and a smaller sliver from the lower arm. The notch must stay bare.
    let eraser = vec![zone[1], zone[4], zone[0]];
    field
        .apply_zone(
            genos_foliage::grass::Stroke {
                density: 0,
                ..paint
            },
            vec![],
            false,
            vec![],
            eraser,
            |_, _| None,
        )
        .expect("erase triangle");
    let erased = probe(&field, "erase");
    for i in [0, 1] {
        assert!(erased[i] > painted[i] / 8 && erased[i] < painted[i] / 2);
    }
    assert!(erased[2] > painted[2] / 2 && erased[2] < painted[2]);
    assert!(erased[3] < 100);
}

#[test]
fn grass_cover_survives_above_the_last_blades_and_respects_erasure() {
    let (_gpu, mut owner) = open();
    let mut world = grass_terrain();
    let mut camera = Camera::new(0., 0., 0.);
    camera.position.y = 2300.;
    camera.pitch = -genos_scene::PITCH_LIMIT;
    camera.far = 20000.;
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let paint = grass_paint();
    let erased = genos_foliage::grass::Stroke {
        radius: 420.,
        density: 0,
        ..paint
    };
    let mut count = |strokes: &[_]| {
        world.set_grass_cover(strokes);
        let shot = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        shot.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[1] > p[0] && p[1] > p[2])
            .count()
    };
    let bare = count(&[]);
    let covered = count(&[paint]);
    let cut = count(&[paint, erased]);
    let restored = count(&[paint, erased, paint]);
    eprintln!("grass cover pixels at 2.3 km: {bare} -> {covered} -> {cut} -> {restored}");
    assert!(
        covered > bare + 50000 && covered > cut + 200 && cut > bare + 42000,
        "paint and erasure must change distant grass coverage (guard {})",
        genos_render::GRASS_COVER
    );
    assert_eq!(covered, restored);

    // A transition must not expose a band of red soil between the live
    // blades and static clumps. Exercise the same moving field throughout.
    let mut field = genos_foliage::grass::Grass::landscape(camera.position);
    field.apply(paint, |_, _| Some(0.)).expect("paint flight");
    let mut draw = genos_render::foliage::GrassDraw::new(&mut world, &field);
    for altitude in [1536., 1200., 384., 96., 48., 24., 18., 6., 4.] {
        camera.position.y = altitude;
        if field
            .follow(camera.position, |_, _| Some(0.))
            .expect("follow flight")
        {
            draw.replant(&mut world, &field);
        }
        let shot = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let green = shot
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[1] > p[0] && p[1] > p[2])
            .count();
        eprintln!("grass cover at {altitude} m: {green}/{covered}");
        assert!(
            green * 100 >= covered * 99,
            "ground exposed at {altitude} m"
        );
    }
}

#[test]
fn grass_lod_fades_a_tuft_before_evicting_its_patch() {
    use genos_foliage::grass::Grass;
    use genos_render::foliage::StrandDraw;
    use genos_scene::Vec3;
    let (_gpu, mut owner) = open();
    let mut world = card::empty_world();
    world.scene.lighting.cone.enabled = false;
    let mut grass = Grass::landscape(Vec3::ZERO);
    grass
        .apply(grass_paint(), |_, _| Some(0.))
        .expect("paint field");
    let patch = grass
        .batches()
        .find(|b| b.spacing() == 4 && b.corners()[0] == Vec3::ZERO)
        .expect("coarse patch");
    StrandDraw::new(&mut world, patch, [0., 1., 0.]);
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let samples = [10., 16., 21., 24., 27.].map(|distance| {
        let mut camera = Camera::new(2., 2. + distance, 0.);
        camera.position.y = 1.;
        // Keep angular coverage almost constant to isolate the LOD transition.
        camera.view_tan = 1.7 / distance;
        camera.pitch = -(0.8 / distance).atan();
        let shot = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        shot.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[1] > 55 && p[0] < 20 && p[2] < 20)
            .count()
    });
    eprintln!("grass LOD tuft coverage: {samples:?}");
    let [full, mid, last, edge, gone] = samples;
    assert!(
        full > 500 && full > mid && mid > last && last > edge && gone == 0,
        "grass must fade before patch eviction (guard {})",
        genos_render::GRASS_LOD
    );
}

// Look for sudden changes shared by at least three quarters of the width.
// Individual bunches, paths and colour patches can have strong local edges.
fn grass_bands(frame: &PresentedFrame) -> (f64, f64, f64) {
    let pixels = frame.luma();
    assert_eq!(pixels.len(), 1104 * 680, "expected the flight resolution");
    // The level eye puts the horizon on row 340. Leave four rows of
    // clearance, then compare consecutive bands twelve pixels high.
    let rows: Vec<[[f64; 2]; 12]> = pixels
        .as_chunks::<1104>()
        .0
        .iter()
        .skip(344)
        .map(|row| {
            std::array::from_fn(|i| {
                let strip = &row[i * 92..(i + 1) * 92];
                [
                    strip.iter().sum::<f64>() / 92.,
                    strip.windows(2).map(|w| (w[0] - w[1]).abs()).sum::<f64>() / 91.,
                ]
            })
        })
        .collect();
    let mut peak = [0.0_f64; 2];
    for pair in rows.windows(24) {
        for (channel, max) in peak.iter_mut().enumerate() {
            let mut changes: [f64; 12] = std::array::from_fn(|i| {
                (0..12)
                    .map(|r| pair[r + 12][i][channel] - pair[r][i][channel])
                    .sum::<f64>()
                    / 12.
            });
            changes.sort_by(f64::total_cmp);
            *max = max.max(changes[3]).max(-changes[8]);
        }
    }
    let detail = rows
        .iter()
        .rev()
        .take(100)
        .flatten()
        .map(|s| s[1])
        .sum::<f64>()
        / 1200.;
    (peak[0], peak[1], detail)
}

#[test]
fn waist_high_grass_keeps_texture_without_a_horizontal_seam() {
    use genos_foliage::grass::{Grass, Stroke};
    use genos_render::foliage::GrassDraw;
    use genos_scene::Vec3;
    let (_gpu, mut owner) = open_size(1104, 680);
    let mut world = grass_terrain();
    let mut camera = Camera::new(5400., -5400., std::f32::consts::FRAC_PI_4);
    camera.position.y = 1.7;
    camera.far = 20000.;
    let mut field = Grass::landscape(camera.position);
    field
        .apply(
            Stroke {
                length: [0.75, 1.25],
                density: 225,
                width: 0.025,
                seed: 733,
                ..grass_paint()
            },
            |_, _| Some(0.),
        )
        .expect("paint tall grass");
    let wind = genos_foliage::Wind::new(Vec3::X * 3., 0.6, 47);
    field.step(0.5, 1.65, &wind, &[]);
    world.set_grass_cover(field.strokes());
    GrassDraw::new(&mut world, &field);
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
    let (light, texture, near) = grass_bands(&frame);
    eprintln!("grass bands brightness {light:.2} detail {texture:.2} foreground {near:.2}");
    // Retain foreground leaves. Nearby slopes can change brightness
    // across a band, but the fine leaf texture must continue through it.
    assert!(near > 8., "lost the foreground blades");
    assert!(
        light < 0.28 * near,
        "visible grass brightness transition (guard {})",
        genos_render::GRASS_CANOPY
    );
    assert!(
        texture < 0.19 * near,
        "visible grass texture transition (guard {})",
        genos_render::GRASS_CANOPY
    );
}

#[test]
fn grass_clumps_cover_a_distant_hill_and_settle_towards_the_ridge() {
    use genos_foliage::{
        grass::{Grass, Stroke},
        Wind,
    };
    use genos_render::foliage::GrassDraw;
    use genos_scene::Vec3;
    let (_gpu, mut owner) = open_size(1104, 680);
    // Leave the terrain red. Only geometry on the slope can supply green
    // pixels. No roots are closer than 100 m or beyond the 500 m ridge.
    let mut world = grass_terrain();
    let mut camera = Camera::new(0., 0., 0.);
    camera.position.y = 4.;
    camera.far = 2000.;
    let mut field = Grass::landscape(camera.position);
    field
        .apply(
            Stroke {
                length: [0.75, 1.25],
                density: 225,
                seed: 733,
                ..grass_paint()
            },
            |_, z| (-500. ..=-100.).contains(&z).then_some((-z - 100.) * 0.12),
        )
        .expect("paint the hill");
    assert_eq!(field.guide_count(), 0);
    let mut grass = GrassDraw::new(&mut world, &field);
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let still = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
    field.step(0.1, 1., &Wind::new(Vec3::X * 6., 0.5, 47), &[]);
    grass.sync(&mut world, &field);
    let windy = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
    // At this pitch and focal length the slope projects onto row
    // 340 + 589 * (16 / depth - 0.12). Sample well inside both regions.
    let measure = |start, end| {
        let range = start * 1104..end * 1104;
        let total = range.len();
        let still = &still.pixels.as_chunks::<4>().0[range.clone()];
        let windy = &windy.pixels.as_chunks::<4>().0[range];
        let green = still.iter().filter(|p| p[1] > p[0] && p[1] > p[2]).count();
        let changed = still.iter().zip(windy).filter(|(a, b)| a != b).count();
        eprintln!("grass rows {start} to {end}: {green}/{total} green, {changed} moved");
        (green, changed, total)
    };
    let (near, moving, close_pixels) = measure(322_usize, 351_usize);
    let (far, settled, ridge_pixels) = measure(290, 293);
    assert!(
        near * 2 > close_pixels && far * 2 > ridge_pixels,
        "distant slope lost its tufts (guard {})",
        genos_render::GRASS_CLUMPS
    );
    assert!(moving * 10 > close_pixels, "no wind at 100 m");
    assert_eq!(settled, 0, "the far ridge should be still");
}

#[test]
fn grass_clumps_thin_across_the_valley_from_35_m() {
    use genos_foliage::grass::{Grass, Stroke};
    use genos_render::foliage::GrassDraw;
    let (_gpu, mut owner) = open_size(1104, 680);
    let mut world = grass_terrain();
    let mut camera = Camera::new(0., 0., 0.);
    camera.position.y = 35.;
    camera.far = 5000.;
    let mut field = Grass::landscape(camera.position);
    field
        .apply(
            Stroke {
                length: [0.75, 1.25],
                density: 225,
                width: 0.025,
                seed: 733,
                ..grass_paint()
            },
            |_, z| (z >= -2500.).then_some((-z - 600.).max(0.) * 0.09),
        )
        .expect("paint the opposite slope");
    assert_eq!(field.guide_count(), 0);
    GrassDraw::new(&mut world, &field);
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
    // Only stems can turn the red background green. The slope projects
    // onto row 340 + 589 * (89 / depth - 0.09).
    let rows = frame.pixels.as_chunks::<4>().0.as_chunks::<1104>().0;
    let green = |start: usize| {
        rows[start..start + 6]
            .iter()
            .flat_map(|row| &row[252..852])
            .filter(|p| p[1] > p[0] && p[1] > p[2])
            .count()
    };
    let lower = green(345);
    let upper = green(313);
    eprintln!("grass pixels out of 3600 at 35 m: lower {lower}, upper {upper}");
    assert!(
        upper > 360,
        "grass disappeared before the far ridge (guard {})",
        genos_render::GRASS_CLUMPS
    );
    assert!(upper < lower, "the grass should thin across the valley");

    // The flat approach projects onto row 340 + 589 * 35 / depth.
    // From 180 to 395 m the same band should contain both thick stands
    // and open ground. A uniform increase in density cannot pass this.
    let mut mixed = 0;
    for strip in rows[392..456].as_chunks::<8>().0 {
        let mut counts: [usize; 24] = std::array::from_fn(|i| {
            strip
                .iter()
                .flat_map(|row| &row[i * 46..(i + 1) * 46])
                .filter(|p| p[1] > p[0] && p[1] > p[2])
                .count()
        });
        counts.sort_unstable();
        let pixels = 8 * 46;
        if counts[2] * 2 < pixels && counts[21] * 3 > pixels * 2 {
            mixed += 1;
        }
    }
    eprintln!("mixed grass bands at 35 m: {mixed}/8");
    assert!(mixed >= 6, "dense clumps stop together in the middle distance");
}

#[test]
fn native_glass_water_follows_the_magnified_horizon() {
    vegetation::scoped_water();
}

#[test]
fn native_glass_resolves_the_chart_and_preserves_the_periphery() {
    vegetation::native_glass_resolves_the_chart_and_preserves_the_periphery();
}

#[test]
fn shared_branches_match_whole_plants() -> Result<(), String> {
    vegetation::shared_branches_match_whole_plants()
}

#[test]
fn gpu_culling_keeps_crowns_above_the_ridge() -> Result<(), String> {
    plant_skyline::gpu_culling_keeps_crowns_above_the_ridge()
}

#[test]
fn hiz_keeps_plants_visible_through_a_gap() -> Result<(), String> {
    plant_hiz::hiz_keeps_plants_visible_through_a_gap()
}

#[test]
fn transient_defocus_softens_the_presented_world_and_releases_it() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let world = shipped_hall();
    let camera = Camera::opening();
    let contrast = |frame: &PresentedFrame| {
        frame.luma().windows(2).map(|p| (p[1] - p[0]).powi(2)).sum::<f64>()
    };
    let before = contrast(&settled(window, renderer, &world, &camera, DebugView::default()));
    renderer.set_defocus(1.0);
    let blurred = contrast(&PresentedFrame::from_draw(window, renderer, &world, &camera));
    renderer.set_defocus(4.0);
    let wide = contrast(&PresentedFrame::from_draw(window, renderer, &world, &camera));
    assert!(wide < blurred * 0.6, "wide blur edge energy {wide}, normal blur {blurred} (guard defocus)");
    renderer.set_defocus(0.0);
    let after = contrast(&PresentedFrame::from_draw(window, renderer, &world, &camera));
    eprintln!("horizontal edge energy before {before}, blurred {blurred}, restored {after}");
    assert!(blurred < before * 0.5 && after > before * 0.75, "edge energy {before} -> {blurred} -> {after} (guard defocus)");
}

include!("gate_presented/optics.rs");

fn leaf_patch(backlit: bool) -> Vec<f64> {
    use genos_render::foliage::Plant;
    use genos_scene::{AmbientMode, Light, Vec3};

    let (_gpu, mut owner) = open();
    let mut world = card::empty_world();
    world.scene.lighting.cone.enabled = false;
    world.scene.lighting.ambient.mode = AmbientMode::Off;
    world.scene.lighting.direct.enabled = true;
    world.scene.lighting.shadows.enabled = false;
    world.scene.push_light(Light {
        position: Vec3::ZERO,
        direction: Vec3::new(0.6, 0., if backlit { 0.8 } else { -0.8 }),
        color: [4.; 3],
    });
    let base = [0., 0., 0.];
    let tip = [0., 1., 0.];
    world
        .add_plants(
            vec![base, [0.4, 0.5, 0.], tip, tip, [-0.4, 0.5, 0.], base],
            vec![[0., 0., 1.]; 6],
            vec![[0.09, 0.25, 0.04]; 6],
            &[Plant {
                root: Vec3::ZERO,
                height: 0.35,
                yaw: 0.,
            }],
        )
        .expect("plant");
    let mut camera = Camera::new(0., 0., 0.);
    camera.set_pose(Vec3::new(0., 0.175, 0.33), 0., 0.);
    let pixels = settled(
        &mut owner.window,
        &mut owner.device,
        &world,
        &camera,
        DebugView::default(),
    )
    .luma();
    let width = usize::try_from(owner.device.width()).expect("width");
    let height = pixels.len() / width;
    pixels
        .chunks_exact(width)
        .skip(height / 2 - 16)
        .take(32)
        .flat_map(|row| row[width / 2 - 16..width / 2 + 16].iter().copied())
        .collect()
}

#[test]
fn small_leaves_have_surface_detail() {
    let patch = leaf_patch(false);
    let range =
        patch.iter().copied().fold(0., f64::max) - patch.iter().copied().fold(255., f64::min);
    assert!(range > 9., "leaf patch range {range} (guard leaf_detail)");
}

#[test]
fn leaves_transmit_backlight() {
    let mean = |p: Vec<f64>| p.iter().sum::<f64>() / 1024.;
    let front = mean(leaf_patch(false));
    let back = mean(leaf_patch(true));
    assert!(
        front > 10. && back > front + 4.,
        "front {front}, back {back} (guard leaf_light)"
    );
}

#[allow(dead_code, reason = "reuse the fixed exposure backdrop and quad")]
mod scope_fixture;

#[test]
fn transient_snow_releases_the_background_in_one_frame() {
    use scope_fixture as sf;
    let (_gpu, mut owner) = open();
    owner.device.set_antialias(genos_render::Antialias::Taa);
    let mut camera = Camera::new(0., 0., 0.);
    camera.view_tan = sf::BASE_TAN;
    let (right, up, forward) = genos_render::scope::basis(&camera);
    let mut world = sf::dark_world();
    let quad = |distance, offset, half, emission| {
        sf::mesh(
            sf::quad(
                camera.position + forward * distance + right * offset,
                right,
                up,
                [half; 2],
            ),
            [0.; 3],
            [emission; 3],
            genos_render::identity_pose(),
            None,
        )
    };
    world.objects.push(quad(20., 0., 30., 0.03));
    let mut sample = |world: &World| {
        let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera);
        let y = frame.luma();
        let center = |x: usize| {
            (88..92)
                .map(|row| y[row * 320 + x - 2..row * 320 + x + 2].iter().sum::<f64>())
                .sum::<f64>()
                / 16.
        };
        [center(160), center(192)]
    };
    for _ in 0..8 {
        sample(&world);
    }
    let clear = sample(&world);
    let flake = world.objects.len();
    world.objects.push(quad(5., 0., 0.18, 1.));
    world.mark_transient_mesh(flake);
    let first = sample(&world);
    world.objects[flake] = quad(5., 1.025, 0.18, 1.);
    world.mark_transient_mesh(flake);
    let moved = sample(&world);
    world.objects.pop();
    let after = sample(&world);
    eprintln!("snow clear {clear:?} first {first:?} moved {moved:?} after {after:?}");
    assert!(
        first[0] > clear[0] + 50. && moved[1] > clear[1] + 50.,
        "(guard transient_history)"
    );
    assert!(
        (moved[0] - clear[0]).abs() <= 1.,
        "(guard transient_history)"
    );
    assert!(
        (after[1] - clear[1]).abs() <= 1.,
        "(guard transient_history)"
    );

    // Keep the flake over one pixel long enough to exhaust the single
    // preserved sample. Change the backdrop while the pixel is hidden.
    world.objects.push(quad(5., 0., 0.18, 1.));
    world.mark_transient_mesh(flake);
    sample(&world);
    world.objects[flake - 1] = quad(20., 0., 30., 0.);
    sample(&world);
    world.objects.pop();
    let uncovered = sample(&world);
    assert!(
        uncovered[0] <= 1.,
        "old backdrop {uncovered:?} (guard transient_history)"
    );
}

#[test]
fn haze_over_deep_water_is_independent_of_the_seabed() -> Result<(), String> {
    use genos_scene::{
        Floor, Vec3,
        weather::{Column, WeatherGrid},
    };

    let (_gpu, mut owner) = open();
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut camera = Camera::new(0., 0., 0.);
    camera.position.y = 20.;
    camera.pitch = -1.;
    let mut air = Column::new(0., 50., 5., [0.; 2]);
    air.layers[0].aerosol_per_m = 0.03;
    let field = WeatherGrid::new([-500., -500.], [1, 1], 1000., vec![air])?;
    let mut draw = |color, wet, haze| -> Result<[u8; 3], String> {
        let mut scene = Scene::empty(Floor {
            position: Vec3::new(0., -80., 0.),
            half_x: 300.,
            half_z: 300.,
            color,
        });
        scene.fog.enabled = false;
        scene.lighting.cone.enabled = false;
        scene.reflections.water = wet;
        scene.water.add_ocean(0., 80., vec![])?;
        let mut world = World::from_scene(scene);
        if haze {
            world.set_weather(Some(&field))?;
        }
        let frame =
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let w = owner.device.width() as usize;
        let h = owner.device.height() as usize;
        let at = (h / 2 * w + w / 2) * 4;
        Ok([frame.pixels[at], frame.pixels[at + 1], frame.pixels[at + 2]])
    };
    let red = [1., 0., 0.];
    let green = [0., 1., 0.];
    let distance = |a: [u8; 3], b: [u8; 3]| {
        a.into_iter()
            .zip(b)
            .map(|(x, y)| x.abs_diff(y))
            .max()
            .unwrap_or(0)
    };
    let a = draw(red, false, true)?;
    let b = draw(green, false, true)?;
    let c = draw(red, true, true)?;
    let d = draw(green, true, true)?;
    let clear = draw(green, true, false)?;
    eprintln!("bed {a:?} {b:?}, water {c:?} {d:?}, clear {clear:?}");
    assert!(distance(a, b) > 10, "bed colours must be distinguishable");
    assert!(distance(d, clear) > 5, "haze must affect water");
    assert!(
        distance(c, d) <= 2,
        "bed leaked through the air over deep water"
    );
    Ok(())
}

#[path = "gate_presented/streaks.rs"]
mod streaks;

#[test]
fn translucent_streaks_obey_depth_and_share_the_particle_pass() {
    streaks::check();
}

#[test]
fn curved_runway_keeps_sunlight_and_real_shadows() {
    use genos_load::{GltfMesh, GltfScene, MeshInstance, PbrMaterial, Primitive};
    use genos_scene::{HdrSettings, Light, LightingPreset, LightingSettings, Vec3};

    let (_gpu, mut owner) = open_size(129, 129);
    let mut world = card::empty_world();
    world.terrain_horizon_m = 64000.;
    world.scene.lighting = LightingSettings::preset(LightingPreset::High);
    world.scene.hdr = HdrSettings::legacy_bytes();
    world.scene.push_light(Light {
        position: Vec3::ZERO,
        direction: Vec3::new(-1., -1., 0.),
        color: [3.; 3],
    });
    let centre = Vec3::new(-80620., 22., 73200.);
    let mesh = |r: f32| GltfMesh {
        primitives: vec![Primitive {
            positions: vec![[-r, 0., -r], [-r, 0., r], [r, 0., r], [r, 0., -r]],
            normals: vec![[0., 1., 0.]; 4],
            indices: vec![0, 1, 2, 0, 2, 3],
            material: Some(0),
            ..Primitive::default()
        }],
        ..GltfMesh::default()
    };
    let instance = |mesh, at: Vec3| {
        let mut transform = genos_render::identity_pose();
        transform[12..15].copy_from_slice(&[at.x, at.y, at.z]);
        MeshInstance {
            mesh,
            transform,
            node_name: None,
            skin: None,
        }
    };
    let model = GltfScene {
        meshes: vec![mesh(10.), mesh(2.)],
        instances: vec![
            instance(0, centre),
            instance(1, centre + Vec3::new(6., 6., 0.)),
        ],
        materials: vec![PbrMaterial {
            metallic: 0.,
            ..PbrMaterial::default()
        }],
        ..GltfScene::default()
    };
    let blocker = world
        .add_landscape_instances(&model)
        .find_map(|(i, k)| (i == 1).then_some(k))
        .expect("overhead blocker");
    let mut camera = Camera::opening();
    camera.far = 65000.;
    camera.view_tan = 0.035;
    let view = DebugView {
        mode: ViewMode::Direct,
        ..DebugView::default()
    };
    for distance in [150_f32, 240., 400., 1000.] {
        camera.set_pose(
            centre + Vec3::new(0., distance * 0.15, distance),
            0.,
            -0.15_f32.atan(),
        );
        let mut sample = |hidden| {
            world.objects[blocker].hidden = hidden;
            let frame = settled(&mut owner.window, &mut owner.device, &world, &camera, view);
            frame.luma()[64 * 129 + 64]
        };
        let lit = sample(true);
        let shaded = sample(false);
        eprintln!("runway distance={distance} lit={lit} shaded={shaded}");
        assert!(
            lit > 80. && shaded < lit * 0.25,
            "distance {distance} (guard {})",
            genos_render::LANDSCAPE_SUN
        );
    }
}
