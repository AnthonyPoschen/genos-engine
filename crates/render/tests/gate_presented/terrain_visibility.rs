use super::{card, grass_terrain, open, Camera, DebugView, PresentedFrame, ViewMode, World};

#[test]
fn scenery_in_front_of_the_draw_list_cannot_expose_the_ocean_below_land() {
    let (_gpu, mut owner) = open();
    let mut world = grass_terrain();
    world
        .scene
        .water
        .add_ocean(-1., 60., vec![])
        .expect("ocean");
    let ground = world.objects.pop().expect("ground patch");
    let slot = world.surfaces.len();
    world.surfaces.push(genos_render::Surface::default());
    let prop = card::card(slot, 1., 1., -3., 0.01, 1.);
    let first = world.objects.len();
    world.objects.extend(std::iter::repeat_n(prop, 8192));
    let end = world.objects.len();
    let mut camera = Camera::new(0., 0., 0.);
    camera.position.y = 2.;
    camera.pitch = -0.4;
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let mut soil = |world: &World| {
        let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera);
        frame
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[2] > p[1].saturating_add(20) && p[2] > p[0].saturating_add(20))
            .count()
    };
    let sea = soil(&world);
    world.objects.push(ground);
    let crowded = soil(&world);
    world.objects.drain(first..end);
    let clear = soil(&world);
    eprintln!("soil pixels with ocean only {sea}, crowded {crowded}, clear {clear}");
    assert!(clear > sea + 10000);
    assert!(crowded.abs_diff(clear) < 100);
}

#[test]
fn a_50_km_target_drops_below_the_tangent_in_a_terrain_view() {
    let (_gpu, mut owner) = open();
    let mut world = card::empty_world();
    world.terrain_horizon_m = 64_000.;
    world.surfaces.push(genos_render::Surface::default());
    world
        .objects
        .push(card::card(0, 0., 1000., -50_000., 200., 1.));
    let mut camera = Camera::new(0., 0., 0.);
    camera.position.y = 1000.;
    camera.view_tan = 0.02;
    camera.far = 64_000.;
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
    let bright = |y: usize| {
        let i = (y * 320 + 160) * 4;
        frame.pixels[i..i + 3].iter().all(|v| *v > 120)
    };
    let rows: Vec<_> = (0..180).filter(|&y| bright(y)).collect();
    // The 196.2 m drop at this scale places the centre 17.7 px below the horizon.
    assert!(bright(108) && !bright(90), "bright rows {rows:?}");
}

fn sunlit_slope() -> World {
    use genos_render::{
        Bounds, DrawKind, Object, Surface, TerrainPatch, TerrainSample, TerrainVertex,
    };
    use genos_scene::{Light, Vec3};
    let mut world = card::empty_world();
    world.terrain_horizon_m = 12000.;
    world.scene.fog.enabled = false;
    world.scene.set_lights(vec![Light {
        position: Vec3::ZERO,
        direction: Vec3::new(-1., -1., 0.).normalize(),
        color: [3.; 3],
    }]);
    let corners = [[-160., -160.], [-160., 160.], [160., -160.], [160., 160.]];
    let vertices = [0, 1, 2, 2, 1, 3].map(|i| {
        let tile = TerrainSample {
            height: 96. + 0.5 * corners[i][1],
            normal: [0., 2. / 5_f32.sqrt(), -1. / 5_f32.sqrt()],
            color: [0.5; 3],
        };
        TerrainVertex::new(corners[i], tile, tile)
    });
    world.surfaces.push(Surface {
        material_flags: genos_render::MAT_TERRAIN,
        ..Surface::default()
    });
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [0., 96., 0.],
            half: [160., 80., 160.],
        },
        kind: DrawKind::Terrain {
            patch: TerrainPatch::new(vertices.to_vec()),
            surface: 0,
            blend: 0.,
        },
    });
    world
}

#[test]
fn cloud_shadow_follows_a_slope() -> Result<(), String> {
    use genos_scene::{
        weather::{Column, WeatherGrid},
        LightingPreset, Vec3,
    };
    let (_gpu, mut owner) = super::open_size(65, 65);
    let mut world = sunlit_slope();
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Direct,
        ..DebugView::default()
    });
    let mut camera = Camera::new(0., 0., 0.);
    camera.far = 3000.;
    // At 45 degrees a 128 m rise shifts the shadow 128 m along X.
    // Move the same cloud across both points in 32 m shadow texels.
    let mut reference: Option<[f64; 2]> = None;
    for preset in [LightingPreset::High, LightingPreset::Low] {
        world.scene.lighting = genos_scene::LightingSettings::preset(preset);
        world.scene.hdr = genos_scene::HdrSettings::for_preset(preset);
        world.scene.hdr.exposure_mode = genos_scene::ExposureMode::Fixed;
        let mut centres = Vec::new();
        for z in [-128_f32, 128.] {
            let y = 96. + 0.5 * z;
            camera.set_pose(Vec3::new(0., y + 16., z + 16.), 0., -45_f32.to_radians());
            let mut pass = Vec::new();
            for step in -8..=36 {
                let x = f64::from(step) * 32.;
                let mut cells = vec![Column::new(0., 12., 4., [0.; 2]); 23 * 5];
                for row in 0..5 {
                    cells[23 * row + 11].layers[3].liquid_g_kg = 0.03;
                }
                let field = WeatherGrid::new([x - 1472., -320.], [23, 5], 128., cells)?;
                let t = field
                    .solar_path([0., f64::from(y), f64::from(z)], [1., 1., 0.], 0, &[])
                    .ok_or("missing sunlight")?
                    .transmission;
                world.set_weather(Some(&field))?;
                let frame = PresentedFrame::from_draw(
                    &mut owner.window,
                    &mut owner.device,
                    &world,
                    &camera,
                );
                let green = frame.pixels[4 * (32 * 65 + 32) + 1];
                let image = owner.device.read_scene()?;
                let centre = 32 * 65 + 32;
                assert!((image.distance_m[centre] - 16. * std::f64::consts::SQRT_2).abs() < 0.1);
                pass.push((x, t, green, image.rgb[3 * centre + 1]));
            }
            // Use linear light for the centroid and the presented image
            // for contrast and the largest change in a single frame.
            let clear = pass[0].3;
            let mut weights = [0.; 2];
            let mut moments = [0.; 2];
            for &(x, t, _, linear) in &pass {
                for (i, value) in [1. - t, (1. - linear / clear).max(0.)]
                    .into_iter()
                    .enumerate()
                {
                    weights[i] += value;
                    moments[i] += x * value;
                }
            }
            let centre = [0, 1].map(|i| moments[i] / weights[i]);
            let darkest = pass.iter().map(|p| p.2).min().ok_or("empty sweep")?;
            let last = pass.last().ok_or("empty sweep")?.2;
            let jump = pass
                .windows(2)
                .map(|p| p[0].2.abs_diff(p[1].2))
                .max()
                .ok_or("short sweep")?;
            eprintln!("slope {preset:?} height={y} centres={centre:?} green={}..{darkest}..{last} jump={jump}",pass[0].2);
            assert!(
                pass[0].2.min(last).saturating_sub(darkest) > 30,
                "(guard weather_shadows) missing terrain shadow"
            );
            assert!(jump <= 20, "terrain shadow jumped at {y}");
            assert!(
                (centre[0] - centre[1]).abs() < 32.,
                "misplaced shadow at {y}"
            );
            centres.push(centre[1]);
        }
        assert!(
            (centres[0] - centres[1] - 128.).abs() < 32.,
            "(guard weather_shadows) {centres:?}"
        );
        let expected = reference.get_or_insert([centres[0], centres[1]]);
        for (a, b) in centres.iter().zip(expected.iter()) {
            assert!((a - b).abs() < 1., "preset shifted shadow by {} m", a - b);
        }
    }
    Ok(())
}
