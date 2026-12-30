use super::{Camera, DebugView, PresentedFrame, Scene, ViewMode, World, card, open};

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

pub(super) fn water_flows_below_a_dry_deck() {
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

pub(super) fn river_motion_reaches_the_far_bank() {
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

pub(super) fn a_wake_requires_motion_through_water() {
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

pub(super) fn the_gpu_ocean_matches_the_sampled_waterline() {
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

pub(super) fn crest_foam_tracks_compressed_waves() {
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

pub(super) fn water_colour_follows_daylight_and_submerged_depth() {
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

pub(super) fn water_appearance_follows_the_region_and_the_eye() {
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

pub(super) fn a_visible_object_colours_its_water_reflection() {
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

pub(super) fn caustics_light_submerged_surfaces_only_in_sunlight() {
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

pub(super) fn surfacing_splits_the_view_at_the_waterline() {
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

pub(super) fn prepared_water_matches_a_serial_draw_with_a_changing_overlay() {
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

pub(super) fn ordinary_draws_start_water_only_for_wet_worlds() {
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
