#![cfg_attr(
    test,
    expect(
        clippy::expect_used,
        reason = "a test aborts when the window or the draw fails"
    )
)]

//! The material atlas is filtered: magnified, a red texel next to a blue one
//! shades a blend between them, not two hard squares.
//!
//! ```text
//! cargo test (on a Wayland compositor; lavapipe works) -p genos-render --test material_filter -- --nocapture
//! ```
//!
//! The atlas used to be read with one `texelFetch` (the nearest texel): a
//! baked weapon map showed square blocks on every worn edge.

use genos_render::{identity_pose, Bounds, DebugView, DrawKind, MaterialAtlas, Object, Renderer, Surface, ViewMode, World};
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
        let secs = std::env::var("GENOS_TEST_TIMEOUT_SECS").ok().and_then(|value| value.parse::<u64>().ok()).unwrap_or(300);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(secs));
            eprintln!("material_filter: timed out after {secs}s (GPU wait hung)");
            genos_window::exit(124);
        });
    });
}

fn scene() -> Scene {
    let mut scene = Scene::from_lists(
        Floor { position: Vec3::new(0.0, 0.0, 0.0), half_x: 8.0, half_z: 8.0, color: [0.0, 0.0, 0.0] },
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    scene.ceiling = None;
    scene.sky = None;
    scene
}

/// 8 x 8 texels: the left half red, the right half blue.
fn split_atlas() -> MaterialAtlas {
    let side = 8_usize;
    let mut rgba = vec![0_u8; side * side * 4];
    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *pixel = if i % side < side / 2 { [255, 0, 0, 255] } else { [0, 0, 255, 255] };
    }
    MaterialAtlas::from_rgba(8, 8, rgba)
}

fn world() -> World {
    let mut world = World::from_scene(scene());
    world.color_atlas = split_atlas();
    world.surfaces.push(Surface { color: [0, 0, 8, 8], normal: [0, 0, 0, 0], cutoff: 0.0, two_sided: false, roughness: 1.0, metallic: 0.0, material_flags: 0, ..Default::default() });
    // A large triangle filling the view: 8 texels across hundreds of pixels.
    let vertices = vec![[-3.0, -1.0, 0.0], [3.0, -1.0, 0.0], [0.0, 4.0, 0.0]];
    let texcoords = vec![[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]];
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds { center: [0.0, 1.5, 0.0], half: [4.0, 4.0, 4.0] },
        kind: DrawKind::Mesh { vertices: vertices.into(), normals: Default::default(), texcoords: texcoords.into(), color: [1.0, 1.0, 1.0], colors: Default::default(), pose: identity_pose(), emission: [0.0; 3], surface: Some(0) },
    });
    world
}

#[test]
fn a_magnified_atlas_blends_between_texels() {
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    watchdog();
    let _guard = GPU.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut window = Window::open_proof(640, 360).expect("proof window");
    let frame = window.pump();
    let (renderer, permit) = Renderer::open(window.display, window.surface, frame.width, frame.height).expect("renderer");
    let mut owner = genos_window::Lifecycle::new(window, renderer, permit);
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    renderer.set_debug_view(DebugView { mode: ViewMode::Albedo, lamp: 0 });
    let world = world();
    let camera = Camera::new(0.0, 2.5, 0.0);
    let mut pixels = Vec::new();
    // The streamer brings mip 0 in over a few frames.
    for _ in 0..6 {
        let _ = window.pump();
        pixels = renderer.draw(&world, &camera, true).expect("draw").expect("readback");
    }
    let (mut red, mut blue, mut blend) = (0_usize, 0_usize, 0_usize);
    for pixel in pixels.chunks(4) {
        let (r, b) = (pixel[0], pixel[2]);
        if r > 40 && b > 40 {
            blend += 1;
        } else if r > 40 {
            red += 1;
        } else if b > 40 {
            blue += 1;
        }
    }
    eprintln!("material_filter red {red} blue {blue} blend {blend}");
    assert!(red > 1000 && blue > 1000, "the triangle is drawn with both halves: red {red} blue {blue}");
    // Nearest sampling gives no pixel with both; a filtered read gives a band
    // about one magnified texel wide down the middle.
    assert!(blend > 200, "a filtered atlas blends red into blue: {blend} blended pixels (red {red}, blue {blue})");
}
