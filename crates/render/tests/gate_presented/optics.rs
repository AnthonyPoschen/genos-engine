#[test]
fn a_mesh_mirror_follows_its_pose_and_respects_depth() {
    use genos_render::{DrawKind, Surface};
    let (_gpu, mut owner) = open();
    let mut world = genos_render::grade_world(genos_math::optics::ReflectionPreset::Medium);
    world.objects.clear();
    world.reflectors.clear();
    world.reflection_swatch = false;
    world.terrain_horizon_m = 64_000.0;
    let camera = genos_render::grade_camera();
    world.surfaces = vec![Surface {
        mirror: true,
        ..Surface::default()
    }];
    world.objects.push(card::card(0, 0.0, 1.5, 0.0, 2.0, 1.0));
    let panel = |x, z, color| {
        let mut panel = card::card(0, x, 1.5, z, 2.0, 1.0);
        if let DrawKind::Mesh {
            surface,
            color: rgb,
            ..
        } = &mut panel.kind
        {
            *surface = None;
            *rgb = color;
        }
        panel
    };
    world.objects.push(panel(0.0, 6.0, [1.0, 0.0, 0.0]));
    world.objects.push(panel(6.0, 6.0, [0.0, 1.0, 0.0]));
    let mut centre = |world: &World| {
        let renderer = &mut *owner.device;
        let image = PresentedFrame::from_draw(&mut owner.window, renderer, world, &camera);
        let i =
            usize::try_from((renderer.height() / 2 * renderer.width() + renderer.width() / 2) * 4)
                .expect("centre");
        [image.pixels[i + 2], image.pixels[i + 1], image.pixels[i]]
    };
    let front = centre(&world);
    assert!(
        front[0] > 190 && front[1] < 50,
        "red target behind the eye {front:?} (guard mesh_mirror)"
    );
    world.scene.lighting = genos_scene::LightingSettings::preset(genos_scene::LightingPreset::High);
    world.scene.hdr = genos_scene::HdrSettings::for_preset(genos_scene::LightingPreset::High);
    for output in [
        genos_scene::OutputMode::Hdr10,
        genos_scene::OutputMode::Scrgb,
    ] {
        world.scene.hdr.output = output;
        let reflected = centre(&world);
        assert!(
            reflected[0] > 190 && reflected[1] < 50,
            "{output:?} lost the mirror {reflected:?}"
        );
    }
    if let DrawKind::Mesh { pose, .. } = &mut world.objects[0].kind {
        let (s, c) = 22.5_f32.to_radians().sin_cos();
        pose[0] = c;
        pose[2] = -s;
        pose[8] = s;
        pose[10] = c;
    }
    let turned = centre(&world);
    assert!(
        turned[1] > 190 && turned[0] < 50,
        "green target after rotation {turned:?}"
    );
    world.objects.push(panel(0.0, 2.0, [0.0, 0.0, 1.0]));
    let blocked = centre(&world);
    assert!(blocked[1] < 100, "foreground hides the mirror {blocked:?}");
}

#[test]
fn thin_glass_transmits_the_scene_and_stays_behind_opaque_objects() {
    use genos_render::{DrawKind, Glass, Surface};
    let (_gpu, mut owner) = open();
    let mut world = genos_render::grade_world(genos_math::optics::ReflectionPreset::Medium);
    world.objects.clear();
    world.reflectors.clear();
    world.reflection_swatch = false;
    world.scene.lighting = genos_scene::LightingSettings::preset(genos_scene::LightingPreset::High);
    owner.device.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        ..DebugView::default()
    });
    let camera = genos_render::grade_camera();
    world.surfaces = vec![Surface {
        glass: Some(Glass::pane(0.35)),
        ..Surface::default()
    }];
    let panel = |z, slot, color| {
        let mut panel = card::card(0, 0.0, 1.5, z, 2.0, 1.0);
        if let DrawKind::Mesh {
            surface,
            color: rgb,
            ..
        } = &mut panel.kind
        {
            *surface = slot;
            *rgb = color;
        }
        panel
    };
    let mut centre = |world: &World| {
        let renderer = &mut *owner.device;
        let image = PresentedFrame::from_draw(&mut owner.window, renderer, world, &camera);
        let i =
            usize::try_from((renderer.height() / 2 * renderer.width() + renderer.width() / 2) * 4)
                .expect("centre");
        [image.pixels[i + 2], image.pixels[i + 1], image.pixels[i]]
    };
    world.objects.push(panel(1., Some(0), [0., 1., 0.]));
    world.objects.push(panel(0., None, [1., 0., 0.]));
    let through = centre(&world);
    assert!(
        through[0] > 100 && through[1] > 50 && through[2] < 50,
        "glass over red {through:?} (guard thin_glass)"
    );
    world.objects[0].hidden = true;
    let clear = centre(&world);
    assert!(
        clear[0] > through[0] && clear[1] < 20,
        "removed pane {clear:?}"
    );
    world.objects.push(panel(2., None, [0., 0., 1.]));
    let blue = centre(&world);
    world.objects[0].hidden = false;
    assert_eq!(centre(&world), blue, "pane behind opaque blue");
}

#[test]
fn a_fog_bank_in_front_of_glass_hides_the_pane_but_a_bank_behind_does_not() {
    use genos_render::{DrawKind, Glass, Surface};
    use genos_scene::weather::{Column, WeatherGrid};
    let (_gpu, mut owner) = open();
    let mut world = genos_render::grade_world(genos_math::optics::ReflectionPreset::Medium);
    world.objects.clear();
    world.reflectors.clear();
    world.reflection_swatch = false;
    world.scene.lighting = genos_scene::LightingSettings::preset(genos_scene::LightingPreset::High);
    world.surfaces = vec![Surface {
        glass: Some(Glass::pane(0.85)),
        ..Surface::default()
    }];
    let camera = genos_render::grade_camera();
    let mut pane = card::card(0, 0., 1.5, 1., 2., 1.);
    if let DrawKind::Mesh { surface, color, .. } = &mut pane.kind {
        *surface = Some(0);
        *color = [0., 1., 0.];
    }
    world.objects.push(pane);
    let mut contrast = |z| {
        let mut bank = Column::new(0., 12., 5., [0.; 2]);
        bank.layers[0].aerosol_per_m = 12.;
        let grid = WeatherGrid::new([-0.5, z], [1, 1], 1., vec![bank]).expect("bank");
        world.set_weather(Some(&grid)).expect("upload");
        let mut green = |hidden| {
            world.objects[0].hidden = hidden;
            let image = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            let i = usize::try_from((owner.device.height() / 2 * owner.device.width()
                + owner.device.width() / 2) * 4).expect("centre");
            image.pixels[i + 1]
        };
        green(false).abs_diff(green(true))
    };
    let behind = contrast(-1.);
    let front = contrast(2.);
    eprintln!("glass delta behind={behind} front={front}");
    assert!(behind > 30 && front <= 2, "guard weather_grid");
}

#[test]
fn passing_cloud_dims_the_sun_reflected_by_glass() -> Result<(), String> {
    use genos_render::{Glass, Surface};
    use genos_scene::{
        sun_direction,
        weather::{Column, WeatherGrid},
        Light, LightingPreset, Sky, Vec3,
    };
    let (_gpu, mut owner) = open_size(129, 129);
    let mut world = card::empty_world();
    world.scene.lighting = genos_scene::LightingSettings::preset(LightingPreset::High);
    world.scene.lighting.cone.enabled = false;
    world.scene.lighting.compose_reuse = false;
    world.scene.lighting.atmosphere_per_km = 0.14;
    world.scene.hdr = genos_scene::HdrSettings::for_preset(LightingPreset::High);
    world.scene.hdr.exposure_mode = genos_scene::ExposureMode::Fixed;
    world.scene.sky = Some(Sky { color: [0.4; 3] });
    world.scene.fog.enabled = false;
    world.scene.set_lights(vec![Light {
        position: Vec3::ZERO,
        direction: sun_direction(180., 45., 1.),
        color: [1.; 3],
    }]);
    world.surfaces = vec![Surface {
        glass: Some(Glass::pane(0.1)),
        ..Surface::default()
    }];
    let pane_index = world.objects.len();
    world.objects.push(card::card(0, 0., 161., 0., 16., 1.));
    let mut camera = genos_render::grade_camera();
    camera.far = 2500.;
    camera.view_tan = 0.04;
    camera.set_pose(Vec3::new(0., 1., 160.), 0., 45_f32.to_radians());

    // At z=240 the reflected ray is 401 m up in the cloud. The direct
    // ray from the eye passes underneath at 81 m. The bank stays behind
    // the camera, out of the transmitted view through the pane.
    let mut samples = Vec::new();
    for step in -12..=12 {
        let x = f64::from(step) * 8.;
        let mut columns = vec![Column::new(0., 12., 4., [0.; 2]); 11 * 14];
        for row in 9..12 {
            for col in 4..7 {
                columns[row * 11 + col].layers[3].liquid_g_kg = 0.5;
            }
        }
        let bank = WeatherGrid::new([x - 176., -96.], [11, 14], 32., columns)?;
        let solar = |p| {
            bank.solar_path(p, [0., 1., 1.], 0, &[])
                .map(|r| r.transmission)
                .ok_or("missing solar ray")
        };
        assert!(solar([0., 1., 160.])? > 0.99);
        let t = solar([0., 161., 0.])?;
        world.set_weather(Some(&bank))?;
        let mut green = |hidden| {
            world.objects[pane_index].hidden = hidden;
            let frame =
                PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            frame.pixels[4 * (64 * 129 + 64) + 1]
        };
        let pane = green(false);
        let sky = green(true);
        eprintln!("glass x={x} t={t} pane={pane} sky={sky}");
        samples.push((t, pane, sky));
    }
    // Compare against the transmitted sky at each step so a brightness
    // change affecting the whole frame cannot pass for a reflection.
    assert!(samples[0].0 > 0.99 && samples[12].0 < 0.001);
    let contrast = |i: usize| samples[i].1.saturating_sub(samples[i].2);
    assert!(
        contrast(0).saturating_sub(contrast(12)) > 40,
        "(guard weather_grid) {samples:?}"
    );
    for (i, &(t, _, sky)) in samples.iter().enumerate() {
        assert!(sky.abs_diff(samples[0].2) <= 10, "background shifted at {i}");
        assert!(contrast(i).abs_diff(contrast(samples.len() - 1 - i)) <= 10);
        if t > 0.99 {
            assert!(contrast(i) > 50, "missing reflection at {i}");
        } else if t < 0.01 {
            assert!(contrast(i) < 20, "sunlight leaked through the cloud at {i}");
        }
    }

    // Keep the bank behind the eye. Move the pane close and look five
    // degrees off the solar disc so the broad reflection uses the grid.
    camera.set_pose(Vec3::new(0., 1., 4.), 0., 45_f32.to_radians());
    world.objects[pane_index] = card::card(0, 0., 5., 0., 4., 1.);
    world.surfaces[0].glass = Some(Glass { ior: 2.4, ..Glass::pane(0.) });
    world.scene.light_mut(0).direction = sun_direction(180., 50., 1.);
    world.scene.light_mut(0).color = [5.; 3];
    world.scene.sky = Some(Sky { color: [0.08; 3] });
    world.scene.lighting.clouds[3] = 0.;
    world.scene.hdr.bloom = false;
    let mut halo = |width, cloudy, hidden| -> Result<_, String> {
        let mut columns = vec![Column::new(0., 12., 4., [0.; 2]); width * 32];
        if cloudy {
            for column in &mut columns[4 * width..10 * width] {
                column.layers[3].liquid_g_kg = 0.5;
            }
        }
        let bank = WeatherGrid::new([-512., 64.], [width, 32], 64., columns)?;
        world.set_weather(Some(&bank))?;
        world.objects[pane_index].hidden = hidden;
        let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        Ok((frame.pixels[4 * (64 * 129 + 64) + 1], owner.device.weather_sky_age()))
    };
    // Extra columns outside the view raise the upload above 64 KiB.
    // With weather fixed, only a change in pane visibility resets the grid age.
    let (direct_clear, small_clear) = halo(16, false, false)?;
    let (direct_shade, small_shade) = halo(16, true, false)?;
    assert_eq!([small_clear, small_shade], [None, None]);
    let (shade, first) = halo(32, true, false)?;
    let (clear, cleared) = halo(32, false, false)?;
    // The cloud can dim the reflection to within two codes of the bare sky.
    // Hold clear weather for the removal and restoration check.
    let (steady, reused) = halo(32, false, false)?;
    let (bare, removed) = halo(32, false, true)?;
    let (restored, rebuilt) = halo(32, false, false)?;
    eprintln!("glass halo direct={direct_shade} -> {direct_clear} regional={shade} -> {clear} bare={bare} restored={restored}");
    assert_eq!([first, cleared, reused, removed, rebuilt], [Some(0), Some(0), Some(1), Some(0), Some(0)]);
    assert!(clear > shade.saturating_add(10), "cloud missed the reflected halo");
    assert!(clear.abs_diff(direct_clear) <= 3 && shade.abs_diff(direct_shade) <= 3);
    assert!(clear > bare.saturating_add(10), "removal left the reflected halo");
    assert!(steady.abs_diff(clear) <= 2 && restored.abs_diff(clear) <= 2);
    Ok(())
}

#[test]
fn monitor_keeps_the_sensor_horizon_in_fog() {
    use genos_render::monitor::{MonitorView, Screen};
    use genos_scene::{
        HdrSettings, Light, LightingPreset, Sky, Vec3, Wall,
        weather::{Column, WeatherGrid},
    };
    let (_gpu, mut owner) = open_size(161, 161);
    // The top of the dark wall meets the horizon at the sensor's height.
    // The pilot is outside both the wall and the fog bank.
    let mut scene = genos_render::composed_frame_scene(false).replace_parts(
        vec![Wall {
            position: Vec3::new(0., 0., -200.1),
            half_x: 80.,
            half_z: 0.1,
            height: 42.,
            base: -40.,
            color: [0.05; 3],
            absorption: 0.,
            reflectance: -1.,
            color_mix: -1.,
        }],
        vec![],
        vec![Light {
            position: Vec3::ZERO,
            color: [1.; 3],
            direction: Vec3::new(-1., -0.1, -0.25).normalize(),
        }],
    );
    scene.sky = Some(Sky { color: [0.4; 3] });
    scene.hdr = HdrSettings::for_preset(LightingPreset::High);
    scene.hdr.exposure_mode = genos_scene::ExposureMode::Fixed;
    scene.hdr.ev100 = 0.;
    scene.hdr.bloom = false;
    scene.hdr.output = genos_scene::OutputMode::Sdr;
    scene.lighting.compose_reuse = false;
    let mut world = World::from_scene(scene);
    let mut sensor = genos_render::composed_frame_camera();
    sensor.view_tan = 0.4;
    sensor.far = 2000.;
    let mut pilot = sensor.clone();
    pilot.position.x = 600.;
    pilot.view_tan = 0.8;
    let (right, up, forward) = pilot.basis();
    let screen = Screen {
        center: pilot.position + forward,
        right: right * 0.4,
        up: up * 0.4,
    };
    let mut draw = |liquid, remote, zoom| {
        let mut column = Column::new(0., 24., 8., [0.; 2]);
        column.layers[0].liquid_g_kg = liquid;
        let grid = WeatherGrid::new([-512.; 2], [4, 4], 256., vec![column; 16]).expect("bank");
        world.set_nested_weather(&grid, []).expect("weather");
        let mut camera = sensor.clone();
        camera.view_tan /= zoom;
        owner.device.set_monitor(if remote {
            Some(MonitorView {
                camera: camera.clone(),
                screens: [Some(screen), None],
            })
        } else {
            None
        });
        if remote {
            camera = pilot.clone();
        }
        let frame =
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let luma = frame.luma();
        // The monitor is half the frame height. Compare equal angular offsets.
        let offset = if remote { 3 } else { 6 };
        let width = usize::try_from(owner.device.width()).expect("width");
        let height = usize::try_from(owner.device.height()).expect("height");
        let centre = height / 2 * width + width / 2;
        [luma[centre - width * offset], luma[centre + width * offset]]
    };
    for zoom in [1., 4.] {
        // Sky minus wall in presented SDR levels for clear air, mist and fog.
        for (liquid, expected) in [(0., 140.0..190.0), (0.006, 80.0..135.0), (0.2, 0.0..10.0)] {
            let direct = draw(liquid, false, zoom);
            let feed = draw(liquid, true, zoom);
            eprintln!("monitor {zoom}x liquid={liquid} direct={direct:?} feed={feed:?}");
            let contrast = (feed[0] - feed[1]).abs();
            assert!(
                expected.contains(&contrast),
                "monitor contrast {contrast} (guard weather_grid)"
            );
            for (a, b) in direct.into_iter().zip(feed) {
                assert!(
                    (a - b).abs() < 5.,
                    "monitor luma {b}, sensor {a} (guard weather_grid)"
                );
            }
        }
    }
}
