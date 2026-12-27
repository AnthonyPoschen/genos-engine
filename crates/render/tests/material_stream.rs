#![cfg_attr(
    test,
    expect(
        clippy::expect_used,
        reason = "a test aborts when the window or the draw fails"
    )
)]
#![cfg_attr(
    test,
    expect(clippy::as_conversions, reason = "a miss count is a handful of faults")
)]
#![cfg_attr(
    test,
    expect(
        clippy::cast_precision_loss,
        reason = "a miss count is a handful of faults"
    )
)]

//! The frame's streamer, read back from a headless draw.
//!
//! ```text
//! cargo test -p genos-render --test material_stream -- --nocapture
//! ```
//!
//! `frame_streamer` is 0 when the renderer's own streamer has the colour
//! atlas, mip 0 is resident, the first albedo readback is that coarse page,
//! and both readbacks are the resident mip: the device atlas and the page
//! image the blit copied. The CPU chain does not supply either texel. A
//! staging-buffer copy into the atlas leaves those two bytes different.

mod common;

use genos_render::{
    identity_pose, Bounds, DebugView, DrawKind, MaterialAtlas, MaterialStats, Object, Renderer,
    StreamedTexture, Surface, ViewMode, World,
};
use genos_scene::{Camera, Floor, Scene, Vec3};
use genos_window::Window;

/// A hung GPU wait fails the run instead of blocking it. Override with
/// `GENOS_TEST_TIMEOUT_SECS`.
#[expect(
    clippy::disallowed_methods,
    reason = "test harness watchdog: reads its timeout and sleeps on its own thread"
)]
fn watchdog() {
    static ARMED: std::sync::Once = std::sync::Once::new();
    ARMED.call_once(|| {
        let secs = std::env::var("GENOS_TEST_TIMEOUT_SECS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(300);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(secs));
            eprintln!("material_stream: timed out after {secs}s (GPU wait hung)");
            genos_window::exit(124);
        });
    });
}

fn open() -> (
    std::sync::MutexGuard<'static, ()>,
    genos_window::Lifecycle<Renderer>,
) {
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    watchdog();
    let guard = GPU
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut window = Window::open_proof(640, 360).expect("proof window");
    let frame = window.pump();
    let (renderer, permit) =
        Renderer::open(window.display, window.surface, frame.width, frame.height)
            .expect("renderer");
    let owner = genos_window::Lifecycle::new(window, renderer, permit);
    (guard, owner)
}

fn scene() -> Scene {
    {
        let mut __scene = Scene::from_lists(
            Floor {
                position: Vec3::new(0.0, 0.0, 0.0),
                half_x: 8.0,
                half_z: 8.0,
                color: [0.0, 0.0, 0.0],
            },
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        __scene.ceiling = None;
        __scene.sky = None;
        __scene.lighting = genos_scene::LightingSettings::default();
        __scene.debug = genos_scene::DebugSettings::default();
        __scene.fps_counter = genos_scene::FpsCounterSettings::default();
        __scene.event_loop = genos_scene::EventLoopSettings::default();
        __scene.hdr = genos_scene::HdrSettings::default();
        __scene.fog = genos_scene::FogSettings::default();
        __scene.reflections = genos_scene::ReflectionSettings::default();
        __scene.menu = genos_scene::MenuSettings::default();
        __scene.particles = genos_scene::ParticleSettings::default();
        __scene
        }
}

fn checker_atlas() -> MaterialAtlas {
    let width = 8u32;
    let height = 8u32;
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let index = ((y * width + x) * 4) as usize;
            if x < width / 2 {
                rgba[index] = 255;
            } else {
                rgba[index + 2] = 255;
            }
            rgba[index + 3] = 255;
        }
    }
    MaterialAtlas::from_rgba(width, height, rgba)
}

fn world() -> World {
    let mut world = World::from_scene(scene());
    let atlas = checker_atlas();
    let width = atlas.width;
    let height = atlas.height;
    world.color_atlas = atlas;
    world.surfaces.push(Surface {
        color: [0, 0, width, height],
        normal: [0, 0, 0, 0],
        cutoff: 0.0,
        two_sided: false,
        roughness: 1.0,
        metallic: 0.0,
        material_flags: 0,
        ..Default::default()
    });
    let vertices = vec![[-1.2, 0.3, 0.0], [1.2, 0.3, 0.0], [0.0, 2.4, 0.0]];
    let texcoords = vec![[0.0, 1.0], [1.0, 1.0], [0.0, 0.0]];
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [0.0, 1.2, 0.0],
            half: [3.0, 3.0, 3.0],
        },
        kind: DrawKind::Mesh {
            vertices: vertices.into(),
            normals: Default::default(),
            texcoords: texcoords.into(),
            color: [1.0, 1.0, 1.0],
            colors: Default::default(),
            pose: identity_pose(),
            emission: [0.0; 3],
            surface: Some(0),
        },
    });
    world
}

fn solid_atlas(size: u32, red: u8) -> MaterialAtlas {
    let texels = usize::try_from(u64::from(size) * u64::from(size)).unwrap_or(0);
    let mut rgba = vec![0u8; texels * 4];
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel[0] = red;
        pixel[3] = 255;
    }
    MaterialAtlas::from_rgba(size, size, rgba)
}

/// A card facing the camera at `z`, `span` metres on a side. `bounds` is the
/// distance the streamer reads, independent of the card that sets the footprint.
fn stream_card(span: f32, place_z: f32, bounds_z: f32) -> Object {
    let y = 1.7f32;
    let half = span * 0.5;
    Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [0.0, y, bounds_z],
            half: [40.0, 40.0, 40.0],
        },
        kind: DrawKind::Mesh {
            vertices: vec![
                [-half, y - half, place_z],
                [half, y - half, place_z],
                [-half, y + half, place_z],
            ].into(),
            normals: Default::default(),
            texcoords: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]].into(),
            color: [1.0, 1.0, 1.0],
            colors: Default::default(),
            pose: identity_pose(),
            emission: [0.0; 3],
            surface: None,
        },
    }
}

fn push_stream(world: &mut World, size: u32, red: u8, span: f32, place_z: f32, bounds_z: f32) {
    let object = world.objects.len();
    world.objects.push(stream_card(span, place_z, bounds_z));
    world.stream_textures.push(StreamedTexture {
        atlas: solid_atlas(size, red),
        object,
    });
}

/// Four 256² chains, each large on screen, so the heap test is not one 340-byte image.
fn large_world() -> World {
    let mut world = World::from_scene(scene());
    for slot in 0..4 {
        push_stream(&mut world, 256, 40 * (slot + 1), 1.64, 2.0, 2.0);
    }
    world
}

/// Three 256² chains, each large and near so the first frames can admit mip 0.
fn ordered_world() -> World {
    let mut world = World::from_scene(scene());
    push_stream(&mut world, 256, 255, 1.64, 2.0, 2.0);
    push_stream(&mut world, 256, 128, 1.64, 2.0, 2.0);
    push_stream(&mut world, 256, 64, 1.64, 2.0, 2.0);
    world
}

/// Move the three cards to ρ ≈ 1, 12, and 22 at distances 100, 5, and 1.
/// The triangle stays 2 m in front; the bounds carry the distance.
fn place_pressure(world: &mut World) {
    // Camera::new(0, 4, 0) sits at z = 4. Spans sit mid-band so λ floors to 0, 3, and 4.
    let cards = [
        (1.642_f32, 4.0 - 100.0),
        (0.137, 4.0 - 5.0),
        (0.075, 4.0 - 1.0),
    ];
    for (index, (span, bounds_z)) in cards.into_iter().enumerate() {
        let Some(slot) = world.stream_textures.get(index).map(|item| item.object) else {
            continue;
        };
        let Some(object) = world.objects.get_mut(slot) else {
            continue;
        };
        place_card(object, span, 2.0, bounds_z);
    }
}

fn place_card(object: &mut Object, span: f32, place_z: f32, bounds_z: f32) {
    let y = 1.7f32;
    let half = span * 0.5;
    object.bounds.center = [0.0, y, bounds_z];
    object.bounds.half = [40.0, 40.0, 40.0];
    let DrawKind::Mesh { vertices, .. } = &mut object.kind else {
        return;
    };
    *vertices = vec![
        [-half, y - half, place_z],
        [half, y - half, place_z],
        [-half, y + half, place_z],
    ].into();
}

fn flood_meter(renderer: &mut Renderer) {
    renderer.observe_material_disk(1_000_000_000, 1);
    renderer.observe_material_decode(1_000_000_000, 1);
}

fn draw(window: &mut Window, renderer: &mut Renderer, world: &World, camera: &Camera) -> Vec<u8> {
    let _ = window.pump();
    renderer
        .draw(world, camera, true)
        .expect("draw")
        .expect("readback")
}

#[test]
fn material_stats_line_names_the_counters() {
    let stats = MaterialStats {
        committed: 340,
        budget: 170,
        refused: 1,
        evictions: 2,
        thrash: 3,
        holes: 4,
        rate: 5,
        stream_ms: 1.5,
    };
    assert_eq!(
        stats.line(),
        "materials committed=340 budget=170 refused=1 evictions=2 thrash=3 holes=4 rate=5 stream_ms=1.500"
    );
}

fn channel_max(pixels: &[u8], offset: usize) -> u8 {
    pixels
        .chunks(4)
        .filter_map(|pixel| pixel.get(offset).copied())
        .max()
        .unwrap_or(0)
}

#[test]
fn the_frame_streamer_is_read_back() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    renderer.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        lamp: 0,
    });
    let world = world();
    let camera = Camera::new(0.0, 4.0, 0.0);
    let first = draw(window, renderer, &world, &camera);
    let (count, _) = renderer.material_residency();
    let coarse = channel_max(&first, 2);
    let mut finest = None;
    let mut texel = [0u8; 2];
    for _ in 0..4 {
        let _frame = draw(window, renderer, &world, &camera);
        finest = renderer.material_residency().1;
        texel = renderer.material_texel();
    }
    let mut misses = 0u32;
    if count == 0 {
        misses += 1;
    }
    if finest != Some(0) {
        misses += 1;
    }
    // Linear of the 1×1 average (sRGB 127) is about 54. A missed draw stays 0.
    if !(40..=80).contains(&coarse) {
        misses += 1;
    }
    // [atlas, page]. Both are the resident mip only when the blit sourced the page.
    if texel != [255, 255] {
        misses += 1;
    }
    let value = misses as f32;
    let status = if value <= 0.0 { "PASS" } else { "FAIL" };
    eprintln!(
        "frame_streamer {value:.6} 0.000000 {status} textures {count} finest {finest:?} coarse {coarse} texel {texel:?}"
    );
    assert!(
        value <= 0.0,
        "frame_streamer {value} finest {finest:?} coarse {coarse} texel {texel:?}"
    );
    renderer.set_preview_world(true);
    let _preview = draw(window, renderer, &World::from_scene(scene()), &camera);
    renderer.set_preview_world(false);
    let restored = draw(window, renderer, &world, &camera);
    assert!(channel_max(&restored, 2) > 200, "first frame after preview lost the checkerboard");
}

#[test]
fn heap_pressure_defers_refinement_without_losing_the_fallback() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let world = world();
    let camera = Camera::new(0.0, 4.0, 0.0);
    renderer.set_heap_budget_override(Some((4 << 30, 4 << 30)));
    for _ in 0..6 {
        draw(window, renderer, &world, &camera);
    }
    assert_eq!(renderer.material_texel(), [127, 127]);
    assert!(renderer.material_stats().refused > 0);
    renderer.set_heap_budget_override(Some((4 << 30, 1 << 30)));
    for _ in 0..128 {
        draw(window, renderer, &world, &camera);
        if renderer.material_texel() == [255, 255] {
            break;
        }
    }
    assert_eq!(renderer.material_texel(), [255, 255]);
}

#[test]
fn an_evicted_mip_can_be_uploaded_again_after_staging_is_cleared() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut settings = renderer.material_settings();
    settings.headroom_percent = 0;
    settings.headroom_floor_mb = 0;
    settings.dwell_frames = 0;
    renderer.set_material_settings(settings);
    let world = world();
    let camera = Camera::new(0.0, 4.0, 0.0);
    for (target, level, red) in [(None, 0, 255), (Some(4), 3, 127), (None, 0, 255)] {
        let heap = renderer.vram_budget().non_texture;
        renderer.set_heap_budget_override(target.map(|bytes| (heap + bytes, 0)));
        for _ in 0..128 {
            draw(window, renderer, &world, &camera);
            if renderer.stream_probe().textures[0].shown == Some(level) {
                break;
            }
        }
        draw(window, renderer, &world, &camera);
        assert_eq!(renderer.material_residency().1, Some(level));
        assert_eq!(renderer.material_texel(), [red, red], "texture budget {target:?}");
    }
}

// The shape upload counter measures the legacy vertex cache. Solid
// cards use the separate Nanite cluster pool on capable devices.
fn draw_wire(window: &mut Window, renderer: &mut Renderer, world: &World, camera: &Camera) {
    let _ = window.pump();
    renderer
        .draw_with_overlay(world, camera, &[], true, true)
        .expect("wireframe draw")
        .expect("readback");
}

#[test]
fn a_turn_reuses_nearby_geometry_until_the_vram_reserve_is_needed() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut world = World::from_scene(scene());
    world.objects.clear();
    for z in [-4.0, -512.0] {
        let mut card = stream_card(1.0, z, z);
        card.bounds.half = [0.5, 0.5, 0.01];
        world.objects.push(card);
    }
    let mut front = Camera::new(0.0, 4.0, 0.0);
    front.far = 1024.0;
    let mut back = front.clone();
    back.yaw = std::f32::consts::PI;
    let gib = 1_u64 << 30;
    renderer.set_heap_budget_override(Some((4 * gib, gib)));
    draw_wire(window, renderer, &world, &front);
    let both = renderer.shape_upload_bytes();
    assert!(both > 0);
    for (used, expected) in [(gib, 0), (3 * gib + gib / 4, both / 2), (4 * gib, both), (4 * gib, both), (gib, 0)] {
        renderer.set_heap_budget_override(Some((4 * gib, used)));
        let before = renderer.shape_upload_bytes();
        draw_wire(window, renderer, &world, &back);
        draw_wire(window, renderer, &world, &front);
        assert_eq!(renderer.shape_upload_bytes() - before, expected, "usage {used}");
    }
}

#[test]
fn a_distant_mesh_survives_a_turn_but_yields_after_travel() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut world = World::from_scene(scene());
    world.terrain_horizon_m = 64_000.0;
    world.objects = vec![stream_card(1.0, -2048.0, -2048.0)];
    let mut front = Camera::new(0.0, 4.0, 0.0);
    front.far = 64_000.0;
    let mut away = front.clone();
    away.yaw = std::f32::consts::PI;
    renderer.set_heap_budget_override(Some((4 << 30, 1 << 30)));
    draw_wire(window, renderer, &world, &front);
    let initial = renderer.shape_upload_bytes();
    assert!(initial > 0);
    draw_wire(window, renderer, &world, &away);
    draw_wire(window, renderer, &world, &front);
    assert_eq!(renderer.shape_upload_bytes(), initial);
    for _ in 0..3 {
        away.position.x += 500.0;
        draw_wire(window, renderer, &world, &away);
    }
    draw_wire(window, renderer, &world, &front);
    assert_eq!(renderer.shape_upload_bytes(), 2 * initial);
}

#[test]
fn a_smaller_heap_budget_evicts_on_the_renderer() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut settings = renderer.material_settings();
    settings.headroom_percent = 0;
    settings.headroom_floor_mb = 0;
    renderer.set_material_settings(settings);
    flood_meter(renderer);
    let world = large_world();
    let camera = Camera::new(0.0, 4.0, 0.0);
    let mut committed = 0u64;
    let mut finest = None;
    for _ in 0..16 {
        let _frame = draw(window, renderer, &world, &camera);
        committed = renderer.material_committed();
        finest = renderer.material_residency().1;
        if finest == Some(0) && committed > 65_536 {
            break;
        }
    }
    let ready = finest == Some(0) && committed > 65_536;
    let non_texture = renderer.vram_budget().non_texture;
    // Half the resident chain, so the engine is over heapBudget and dwell does not hold.
    let heap = non_texture.saturating_add(committed / 2);
    renderer.set_heap_budget_override(Some((heap, 0)));
    let mut until = 7u32;
    let mut now = committed;
    let mut target = 0u64;
    if ready {
        for frame in 1..=6 {
            let _frame = draw(window, renderer, &world, &camera);
            now = renderer.material_committed();
            target = renderer.vram_budget().texture_target();
            if now <= target {
                until = frame;
                break;
            }
        }
    }
    let value = if ready { until as f32 } else { 7.0 };
    let status = if value <= 6.0 { "PASS" } else { "FAIL" };
    eprintln!(
        "heap_shrink {value:.6} 6.000000 {status} committed {now} target {target} before {committed}"
    );
    assert!(
        value <= 6.0,
        "heap_shrink {value} committed {now} target {target}"
    );
}

#[test]
fn an_out_of_device_memory_retry_frees_device_memory() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let world = world();
    let camera = Camera::new(0.0, 4.0, 0.0);
    let mut pages = 0u64;
    for _ in 0..8 {
        let _frame = draw(window, renderer, &world, &camera);
        pages = renderer.material_page_bytes();
        if renderer.material_residency().1 == Some(0) && pages > 0 {
            break;
        }
    }
    let before = renderer.device_bytes();
    renderer.fail_next_device_allocs(1);
    let retried = renderer.retry_texture_alloc();
    let event = renderer.take_allocation_failure().expect("the failed request must survive the retry");
    assert!(event.contains("result=injected") && event.contains("requested_bytes="));
    assert!(renderer.take_allocation_failure().is_none());
    let after = renderer.device_bytes();
    let pages_after = renderer.material_page_bytes();
    let dropped = before.saturating_sub(after);
    let value = u32::from(retried.is_err() || after >= before);
    let status = if value == 0 { "PASS" } else { "FAIL" };
    eprintln!(
        "oom_device {value}.000000 0.000000 {status} device_bytes {before} -> {after} dropped {dropped} pages {pages} -> {pages_after}"
    );
    assert!(retried.is_ok(), "oom retry failed: {retried:?}");
    assert!(
        after < before,
        "device bytes did not drop: {before} -> {after} pages {pages} -> {pages_after}"
    );
}

#[test]
fn eviction_order_on_real_textures_follows_importance() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut settings = renderer.material_settings();
    settings.headroom_percent = 0;
    settings.headroom_floor_mb = 1;
    settings.dwell_frames = 0;
    renderer.set_material_settings(settings);
    flood_meter(renderer);
    let mut world = ordered_world();
    let camera = Camera::new(0.0, 4.0, 0.0);
    let mut loaded = false;
    for _ in 0..16 {
        let _frame = draw(window, renderer, &world, &camera);
        loaded = (0..3).all(|index| renderer.material_finest(index) == Some(0));
        if loaded {
            break;
        }
    }
    let committed = renderer.material_committed();
    let non_texture = renderer.vram_budget().non_texture;
    if loaded {
        place_pressure(&mut world);
        renderer.set_heap_budget_override(Some((non_texture.saturating_add(committed), 0)));
    }
    let mut got = Vec::new();
    if loaded {
        for _ in 0..4 {
            let _frame = draw(window, renderer, &world, &camera);
            got = renderer.material_evicted();
            if got.len() >= 5 {
                break;
            }
        }
    }
    let expected = [(2usize, 0u32), (2, 1), (2, 2), (1, 0), (1, 1)];
    let mut misses = 0u32;
    if !loaded {
        misses = u32::try_from(expected.len()).unwrap_or(0);
    }
    for (index, wanted) in expected.iter().enumerate() {
        if got.get(index).copied() != Some(*wanted) {
            misses = misses.saturating_add(1);
        }
    }
    let value = misses as f32;
    let status = if value <= 0.0 { "PASS" } else { "FAIL" };
    eprintln!(
        "evict_order {value:.6} 0.000000 {status} textures {} committed {committed} victims {got:?}",
        renderer.material_texture_count()
    );
    assert!(
        value <= 0.0,
        "evict_order {value} victims {got:?} committed {committed}"
    );
}

#[test]
fn the_renderer_reports_the_live_streamer() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let world = world();
    let camera = Camera::new(0.0, 4.0, 0.0);
    let mut stats = renderer.material_stats();
    for _ in 0..8 {
        let _frame = draw(window, renderer, &world, &camera);
        stats = renderer.material_stats();
        if renderer.material_residency().1 == Some(0) && stats.committed > 0 {
            break;
        }
    }
    assert_eq!(stats.committed, renderer.material_committed());
    assert_eq!(stats.budget, renderer.vram_budget().texture_target());
    assert!(stats.committed > 0, "committed {}", stats.committed);
    assert!(stats.budget > stats.committed, "budget {}", stats.budget);
    let line = stats.line();
    assert!(
        line.contains(&format!("committed={}", stats.committed)),
        "{line}"
    );
    assert!(line.contains(&format!("budget={}", stats.budget)), "{line}");
    eprintln!("material_stats {line}");
}

/// A scene program draws one world, then loads another. The second world's
/// atlas has to reach the picture as the first world's would.
#[test]
fn a_world_swapped_in_after_the_first_draws_shows_its_atlas() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    renderer.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        lamp: 0,
    });
    let camera = Camera::new(0.0, 4.0, 0.0);
    let plain = World::from_scene(scene());
    for _ in 0..3 {
        let _frame = draw(window, renderer, &plain, &camera);
    }
    let textured = world();
    let mut brightest = 0u8;
    let mut finest = None;
    for _ in 0..8 {
        let frame = draw(window, renderer, &textured, &camera);
        brightest = channel_max(&frame, 2);
        finest = renderer.material_residency().1;
    }
    eprintln!("swapped_world brightest {brightest} finest {finest:?} texel {:?}", renderer.material_texel());
    assert!(
        brightest >= 40,
        "the swapped-in world's atlas is not in the picture: brightest {brightest} finest {finest:?}"
    );
}

#[test]
fn a_material_beyond_the_device_limit_keeps_its_colour() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    renderer.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        lamp: 0,
    });
    let camera = Camera::new(0.0, 4.0, 0.0);
    let mut card = world();
    let side = 32;
    let red = [250, 10, 10, 255];
    card.color_atlas = MaterialAtlas::from_rgba(side, side, red.repeat(1024));
    card.surfaces[0].color = [0, 0, side, side];
    let render = |window: &mut Window, renderer: &mut Renderer, card: &World| {
        for _ in 0..12 {
            let _ = draw(window, renderer, card, &camera);
        }
        common::PresentedFrame::from_draw(window, renderer, card, &camera)
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[2].saturating_sub(p[0]) > 80)
            .count()
    };
    let reference = render(window, renderer, &card);
    assert!(reference > 100, "missing red reference card: {reference}");
    let limit = renderer.stream_probe().textures[0].max_image_2d;
    let mut pixels = [10, 10, 250, 255].repeat((side * limit) as usize);
    pixels.extend(red.repeat(1024));
    let mut tall = world();
    tall.color_atlas = MaterialAtlas::from_rgba(side, limit + side, pixels);
    tall.surfaces[0].color = [0, limit, side, side];
    let visible = render(window, renderer, &tall);
    let texture = renderer.stream_probe().textures[0];
    assert!(texture.width.max(texture.height) <= limit, "{texture:?}");
    assert!(visible.abs_diff(reference) < reference / 20, "red pixels {visible} vs {reference} (guard atlas_strips)");
}

#[test]
fn a_published_large_atlas_releases_its_transfer_images_and_can_change_level() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut settings = renderer.material_settings();
    settings.headroom_percent = 0;
    settings.headroom_floor_mb = 0;
    settings.dwell_frames = 0;
    renderer.set_material_settings(settings);
    let mut card = world();
    card.color_atlas = solid_atlas(1024, 211);
    let camera = Camera::new(0.0, 4.0, 0.0);
    for (target, level) in [(None, 0), (Some(2 << 20), 1), (None, 0)] {
        let heap = renderer.vram_budget().non_texture;
        renderer.set_heap_budget_override(target.map(|bytes| (heap + bytes, 0)));
        for _ in 0..128 {
            draw(window, renderer, &card, &camera);
            if renderer.stream_probe().textures[0].shown == Some(level) {
                break;
            }
        }
        for _ in 0..3 {
            draw(window, renderer, &card, &camera);
            assert_eq!(renderer.stream_probe().textures[0].shown, Some(level));
            assert_eq!(renderer.material_texel(), [211, 211]);
            let pages = renderer.material_page_bytes();
            assert!(pages < 1 << 20, "still holding {pages} bytes of transfer images");
        }
    }
}

#[test]
fn preview_reuses_the_world_atlas_until_the_heap_needs_it() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let main = world();
    let mut preview = world();
    preview.color_atlas = solid_atlas(64, 99);
    let camera = Camera::new(0.0, 4.0, 0.0);
    renderer.set_heap_budget_override(Some((4 << 30, 0)));
    for _ in 0..6 {
        draw(window, renderer, &main, &camera);
    }
    assert_eq!(renderer.material_texel(), [255, 255]);
    for pressure in [false, true] {
        renderer.set_preview_world(true);
        for _ in 0..6 {
            draw(window, renderer, &preview, &camera);
        }
        assert_eq!(renderer.material_texel(), [99, 99]);
        let mut bench = world();
        bench.color_atlas = solid_atlas(64, 47);
        renderer.push_world_layer();
        for _ in 0..6 {
            draw(window, renderer, &bench, &camera);
        }
        assert_eq!(renderer.material_texel(), [47, 47]);
        let allocated = renderer.vk_traffic().create_image;
        renderer.pop_world_layer();
        draw(window, renderer, &preview, &camera);
        assert_eq!(renderer.material_texel(), [99, 99]);
        assert_eq!(renderer.vk_traffic().create_image, allocated);
        if pressure {
            renderer.set_heap_budget_override(Some((4 << 30, 4 << 30)));
            draw(window, renderer, &preview, &camera);
            renderer.set_heap_budget_override(Some((4 << 30, 0)));
        }
        let before = renderer.vk_traffic().create_image;
        renderer.set_preview_world(false);
        draw(window, renderer, &main, &camera);
        let images = renderer.vk_traffic().create_image - before;
        eprintln!("preview return pressure={pressure} new images={images}");
        assert_eq!(images > 0, pressure);
        assert_eq!(renderer.material_texel(), [255, 255]);
    }

    renderer.set_preview_world(true);
    draw(window, renderer, &preview, &camera);
    let mut replacement = world();
    replacement.color_atlas = solid_atlas(8, 53);
    renderer.set_preview_world(false);
    draw(window, renderer, &replacement, &camera);
    assert_eq!(renderer.material_texel(), [53, 53]);
}
