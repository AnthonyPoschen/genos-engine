#![cfg_attr(
    test,
    expect(
        clippy::expect_used,
        reason = "a test aborts when the window or the draw fails"
    )
)]

//! A GPU-skinned mesh draws the wearer as the equipped slot options make it
//! (`docs/systems/slot-hides-and-shapes.md`): a hidden region is a skipped
//! triangle range and draws nothing; a slot shape's `morph` offsets go on
//! the bind pose before DQS skinning and move the drawn vertices.
//!
//! ```text
//! cargo test (on a Wayland compositor; lavapipe works) -p genos-render --test skinned_regions -- --nocapture
//! ```

use genos_render::{identity_pose, BoneDualQuat, Bounds, DebugView, DrawKind, Object, Renderer, ViewMode, World};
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
            eprintln!("skinned_regions: timed out after {secs}s (GPU wait hung)");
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

/// Two triangles of a quad facing +Z, from `low` to `high` in x and y.
fn quad(low: [f32; 2], high: [f32; 2]) -> Vec<[f32; 3]> {
    let [x0, y0] = low;
    let [x1, y1] = high;
    vec![[x0, y0, 0.0], [x1, y0, 0.0], [x1, y1, 0.0], [x0, y0, 0.0], [x1, y1, 0.0], [x0, y1, 0.0]]
}

/// A skinned mesh of two quads on one bone: triangles 0 and 1 are the green
/// "hand" on the left, triangles 2 and 3 the red "ear" on the right.
fn world(hidden: Vec<[u32; 2]>, morph: Vec<[f32; 3]>) -> World {
    let mut world = World::from_scene(scene());
    let mut vertices = quad([-1.2, 1.2], [-0.2, 2.2]);
    vertices.extend(quad([0.2, 1.2], [1.2, 2.2]));
    let mut colors = vec![[0.0, 1.0, 0.0]; 6];
    colors.extend(vec![[1.0, 0.0, 1.0]; 6]);
    let count = vertices.len();
    world.skins = vec![vec![BoneDualQuat::IDENTITY]];
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds { center: [0.0, 1.7, 0.0], half: [3.0, 3.0, 3.0] },
        kind: DrawKind::SkinnedMesh {
            vertices: vertices.into(),
            normals: Vec::new().into(),
            texcoords: Vec::new().into(),
            color: [1.0; 3],
            colors: colors.into(),
            joints: vec![[0; 4]; count].into(),
            weights: vec![[1.0, 0.0, 0.0, 0.0]; count].into(),
            pose: identity_pose(),
            emission: [0.0; 3],
            surface: None,
            skin: 0,
            morph,
            hidden,
        },
    });
    world
}

/// Pixels whose green channel is lit and whose other two are dark (the
/// hand), and pixels lit in the two outer channels with dark green (the ear).
/// Each split by the picture's middle row: (hand, ear top half, ear bottom half).
fn count(pixels: &[u8], width: usize) -> (usize, usize, usize) {
    let rows = pixels.len() / 4 / width.max(1);
    let (mut hand, mut ear_top, mut ear_low) = (0, 0, 0);
    for (i, p) in pixels.chunks(4).enumerate() {
        let (a, g, b) = (p[0], p[1], p[2]);
        if g > 60 && a < 30 && b < 30 {
            hand += 1;
        } else if a > 60 && b > 60 && g < 30 {
            if i / width < rows / 2 {
                ear_top += 1;
            } else {
                ear_low += 1;
            }
        }
    }
    (hand, ear_top, ear_low)
}

#[test]
fn a_hidden_region_draws_nothing_and_a_slot_shape_moves_the_skinned_vertices() {
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    watchdog();
    let _guard = GPU.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut window = Window::open_proof(640, 360).expect("proof window");
    let frame = window.pump();
    let width = usize::try_from(frame.width).expect("width");
    let (renderer, permit) = Renderer::open(window.display, window.surface, frame.width, frame.height).expect("renderer");
    let mut owner = genos_window::Lifecycle::new(window, renderer, permit);
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    renderer.set_debug_view(DebugView { mode: ViewMode::Albedo, lamp: 0 });
    let camera = Camera::new(0.0, 3.0, 0.0);
    let mut draw = |world: &World, expected_cache: Option<u32>| {
        renderer.set_skin_cache_enabled(expected_cache.is_some());
        let mut pixels = Vec::new();
        for _ in 0..3 {
            let _ = window.pump();
            pixels = renderer.draw(world, &camera, true).expect("draw").expect("readback");
        }
        assert_eq!(renderer.skin_cache_failure(), None);
        assert_eq!(renderer.skin_cache_vertices(), expected_cache.unwrap_or_default());
        count(&pixels, width)
    };
    let worn = draw(&world(Vec::new(), Vec::new()), Some(0));
    eprintln!("skinned_regions bare: hand {} ear top {} ear low {}", worn.0, worn.1, worn.2);
    assert!(worn.0 > 1000 && worn.1 + worn.2 > 1000, "both quads draw: {worn:?}");
    assert!(worn.1 > 100 && worn.2 > 100, "the ear straddles the middle row: {worn:?}");

    let gloved = draw(&world(vec![[0, 2]], Vec::new()), Some(0));
    eprintln!("skinned_regions gloved: hand {} ear top {} ear low {}", gloved.0, gloved.1, gloved.2);
    assert_eq!(gloved.0, 0, "the hidden hand draws nothing: {gloved:?}");
    assert!((gloved.1 + gloved.2).abs_diff(worn.1 + worn.2) < 50, "the ear still draws: {gloved:?} vs {worn:?}");

    // The ear's slot shape lifts it 0.8 m before skinning.
    let mut morph = vec![[0.0; 3]; 6];
    morph.extend(vec![[0.0, 0.8, 0.0]; 6]);
    let tucked = draw(&world(Vec::new(), morph), Some(0));
    eprintln!("skinned_regions tucked: hand {} ear top {} ear low {}", tucked.0, tucked.1, tucked.2);
    assert!(tucked.0.abs_diff(worn.0) < 50, "the hand has no offset and stays: {tucked:?} vs {worn:?}");
    assert!(tucked.2 < worn.2 / 4, "the lifted ear leaves the lower half: {tucked:?} vs {worn:?}");
    assert!(tucked.1 > worn.1, "and fills more of the upper half: {tucked:?} vs {worn:?}");

    // Two bones blend to +0.2 m. Two half-weight drivers add +0.3 m
    // each, one turning the X offset into Y through the parent's rotation.
    let mut corrected = world(Vec::new(), Vec::new());
    let mut joints = vec![[0; 4]; 6];
    joints.extend((2..8).map(|id| [id, 0, 0, 0]));
    if let Some(Object { kind: DrawKind::SkinnedMesh { joints: ids, .. }, .. }) = corrected.objects.last_mut() {
        *ids = joints.into();
    }
    let shape = |delta| genos_scene::SnapshotCorrective {
        bone: 1,
        parent: Some(0),
        axis: [0., 0., 1.],
        trigger_deg: 90.,
        falloff_deg: 90.,
        deltas: (0..6).map(|i| (i, delta)).collect(),
    };
    let table = genos_render::CorrectiveTable::new(
        2,
        &[([0, 1, 0, 0], [0.75, 0.25, 0., 0.]); 6],
        &[shape([0.6, 0., 0.]), shape([0., 0.6, 0.])],
    ).expect("valid corrective table");
    corrected.correctives.insert(0, table.into());
    let q = std::f32::consts::FRAC_1_SQRT_2;
    corrected.skins[0].extend([
        BoneDualQuat { dual: [0., 0.4, 0., 0.], ..BoneDualQuat::IDENTITY },
        BoneDualQuat { real: [0., 0., q, q], dual: [0.5, 0., 0., 0.] },
        BoneDualQuat { dual: [0.5, 0., 0., 0.], ..BoneDualQuat::IDENTITY },
    ]);
    let full = draw(&corrected, Some(6));
    eprintln!("skinned_regions GPU correctives: {full:?} reference: {tucked:?}");
    assert!(full.0.abs_diff(worn.0) < 50 && full.1.abs_diff(tucked.1) < 50 && full.2.abs_diff(tucked.2) < 50);
    assert_eq!(draw(&corrected, None), full, "direct and cached poses match");
    let pose = corrected.skins[0].clone();
    corrected.skins[0].truncate(2);
    let blended = draw(&corrected, Some(0));
    eprintln!("skinned_regions bones only: {blended:?}");
    assert!(full.2 < blended.2 && blended.2 < worn.2, "bones alone still lift the ear by 0.2 m");

    // The body only draws the green hand. Its *last* six bindings also
    // drive the garment's first six, exercising both halves of a remap word.
    let mut layered = world(vec![[2, 4]], Vec::new());
    let mut garment = corrected.objects.last().expect("ear").clone();
    if let DrawKind::SkinnedMesh { skin, hidden, .. } = &mut garment.kind {
        *skin = 1;
        *hidden = vec![[0, 2]];
    }
    layered.objects.push(garment);
    layered.skins = vec![pose.clone(), pose];
    let binding = ([0, 1, 0, 0], [0.75, 0.25, 0., 0.]);
    let mut shapes = [shape([0.6, 0., 0.]), shape([0., 0.6, 0.])];
    shapes[1].trigger_deg = 45.;
    let mut layer = genos_render::CorrectiveTable::new(2, &[binding; 6], &shapes).expect("garment");
    for driver in &mut shapes {
        for (i, _) in &mut driver.deltas {
            *i += 6;
        }
    }
    let body = std::sync::Arc::new(genos_render::CorrectiveTable::new(2, &[binding; 12], &shapes).expect("body"));
    assert!(layer.share_with(&body));
    layered.correctives.insert(0, body);
    layered.correctives.insert(1, layer.into());
    assert_eq!(draw(&layered, Some(12)), full, "garment reuses the lifted ear from the body");
    assert_eq!(draw(&layered, None), full, "garment fallback uses original deltas");
    layered.skins[1][3].dual[0] = 0.;
    let split = draw(&layered, Some(18));
    assert_eq!(split, draw(&layered, None), "divergent layer uses its own pose");

    check_crowd(renderer, window, &camera, width);
}

fn check_crowd(renderer: &mut Renderer, window: &mut Window, camera: &Camera, width: usize) {
    // More actors than two compute lane blocks. The near wall completely
    // covers the left column. Only the right column should reach raster.
    let mut crowd = world(Vec::new(), Vec::new());
    let actor = crowd.objects.pop().expect("actor");
    for n in 0..130 {
        let x = if n % 2 == 0 { -2.5 } else { 2.5 };
        let mut member = actor.clone();
        member.bounds = Bounds { center: [x, 1.7, -3.], half: [1.21, 0.51, 0.05] };
        if let DrawKind::SkinnedMesh { pose, .. } = &mut member.kind {
            pose[12] = x;
            pose[14] = -3.;
        }
        crowd.objects.push(member);
    }
    crowd.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds { center: [-1.3, 1.7, 0.], half: [1.1, 1.1, 0.01] },
        kind: DrawKind::Mesh {
            vertices: quad([-2.4, 0.6], [-0.2, 2.8]).into(),
            normals: Default::default(),
            texcoords: Default::default(),
            color: [0.3; 3],
            colors: Default::default(),
            pose: identity_pose(),
            emission: [0.; 3],
            surface: None,
        },
    });
    let mut draw = |renderer: &mut Renderer| {
        let mut pixels = Vec::new();
        for _ in 0..3 {
            let _ = window.pump();
            pixels = renderer.draw(&crowd, camera, true).expect("draw").expect("pixels");
        }
        count(&pixels, width)
    };
    let batched = draw(renderer);
    let stats = renderer.skin_draw_stats();
    eprintln!("skinned_regions crowd: {batched:?} {stats:?}");
    assert_eq!(stats.candidates, 130);
    assert_eq!(stats.batches, 1);
    assert!(stats.hiz);
    assert_eq!(stats.visible, Some(65));
    assert!(batched.0 > 1000 && batched.1 + batched.2 > 1000);
    renderer.set_skin_draws_enabled(false);
    assert_eq!(draw(renderer), batched, "direct and indirect match");
    check_distant_scenery(renderer, window, camera, crowd);
}

fn check_distant_scenery(renderer: &mut Renderer, window: &mut Window, camera: &Camera, mut crowd: World) {
    // Both columns are in the frustum. Only the left one is behind the wall.
    for i in 0..130 {
        let x = if i % 2 == 0 { -16. } else { 16. };
        let mut pose = identity_pose();
        pose[12] = x;
        pose[14] = -37.;
        crowd.objects.push(Object {
            hidden: false,
            affects_light: false,
            bounds: Bounds { center: [x, 1.7, -37.], half: [2., 2., 0.01] },
            kind: DrawKind::Mesh {
                vertices: quad([-2., -0.3], [2., 3.7]).into(),
                normals: Default::default(),
                texcoords: Default::default(),
                color: [1., 0., 0.],
                colors: Default::default(),
                pose,
                emission: [0.; 3],
                surface: None,
            },
        });
    }
    let mut render = |batched| {
        renderer.set_skin_draws_enabled(batched);
        let mut pixels = Vec::new();
        for _ in 0..3 {
            let _ = window.pump();
            pixels = renderer.draw(&crowd, camera, true).expect("draw").expect("pixels");
        }
        (pixels, renderer.skin_draw_stats())
    };
    let (direct, _) = render(false);
    let (batched, stats) = render(true);
    assert_eq!(stats.candidates, 260);
    assert_eq!(stats.visible, Some(130));
    assert!(direct == batched, "occlusion changed the visible actors or scenery");
}
