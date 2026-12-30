//! A fixed observer sees a front cross the light path between weather ticks.
use super::{composed_frame_camera, open, wall_scene, PresentedFrame, World};
use genos_scene::{
    solar_angles, sun_angles, sun_direction,
    weather::{Column, WeatherGrid},
    NightSky, Sky, Vec3,
};

#[test]
fn sky_and_projected_sunlight_follow_cloud_phase() -> Result<(), String> {
    let mut owner = open(65, 65)?;
    for moon in [false, true] {
        let mut scene = if moon { wall_scene(5.) } else { super::shadow_receiver() };
        scene.fog.enabled = false;
        scene.lighting.clouds[3] = 0.;
        let mut camera = composed_frame_camera();
        if moon {
            scene.sky = Some(Sky { color: [0.4; 3] });
            scene.lighting.atmosphere_per_km = 0.12;
            let (az, el) = solar_angles(15., 1., 20.);
            scene.light_mut(0).direction = sun_direction(az, el, 1.);
            let sky = NightSky::at(15., 1., 20., 0.5);
            let (yaw, pitch) = sun_angles(-sky.moon);
            scene.night_sky = Some(sky);
            camera.view_tan = 0.015;
            camera.set_pose(Vec3::new(0., 20., 0.), yaw.to_radians(), pitch.to_radians());
        } else {
            scene.light_mut(0).direction = Vec3::new(0., -1., -1.).normalize();
            camera.far = 3000.;
            camera.set_pose(Vec3::new(0., 6., 0.), 0., 0.);
        }
        let grid = |fraction: f32| {
            let mut column = Column::new(0., 12., 4., [0.; 2]);
            column.layers[3].liquid_g_kg = 0.008 * f64::from(fraction);
            WeatherGrid::new([-2560.; 2], [10, 10], 512., vec![column; 100])
        };
        let mut sample = |world: &World| -> Result<f64, String> {
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera);
            if !moon {
                assert!(
                    owner.device.weather_shadow_age().is_some(),
                    "(guard weather_grid)"
                );
            }
            let image = owner.device.read_scene()?;
            let centre = usize::try_from((image.height / 2) * image.width + image.width / 2)
                .map_err(|e| e.to_string())?;
            Ok(image.rgb[3 * centre + 1])
        };
        // Extinction scales with liquid water in this layer. Compare with
        // independent static draws, since brightness itself is nonlinear.
        let phases = [0., 0.25, 0.5, 0.75, 1.];
        let mut reference = [0.; 5];
        let mut world = World::from_scene(scene);
        for (value, phase) in reference.iter_mut().zip(phases) {
            world.set_weather(Some(&grid(phase)?))?;
            *value = sample(&world)?;
        }
        eprintln!("moon={moon} static green={reference:?}");
        assert!(reference[0] > reference[4] * 1.5, "(guard weather_grid)");
        let clear = grid(0.)?;
        let wet = grid(1.)?;
        world.set_weather(Some(&clear))?;
        world.set_cloud_phase(0, 0.);
        let check = |value: f64, target: f64| {
            assert!(
                (value - target).abs() < 0.02 * reference[0],
                "moon={moon} green={value} expected={target}"
            );
        };
        check(sample(&world)?, reference[0]);
        world.set_weather(Some(&wet))?;
        for (phase, expected) in phases.into_iter().zip(reference) {
            // A runoff refresh can re-upload the current grid mid-tick.
            if phase > 0.5 {
                world.set_weather(Some(&wet))?;
            }
            world.set_cloud_phase(1, phase);
            check(sample(&world)?, expected);
        }
        world.set_weather(Some(&clear))?;
        world.set_cloud_phase(2, 0.);
        check(sample(&world)?, reference[4]);
        world.set_cloud_phase(2, 0.5);
        check(sample(&world)?, reference[2]);
        // A skipped tick cannot borrow a cloud from before the cut.
        world.set_weather(Some(&wet))?;
        world.set_cloud_phase(5, 0.);
        check(sample(&world)?, reference[4]);
    }
    Ok(())
}

#[test]
fn high_cloud_detail_advects_continuously_over_a_fixed_observer() -> Result<(), String> {
    let mut owner = open(65, 65)?;
    let mut scene = wall_scene(5.);
    scene.fog.enabled = false;
    scene.lighting.clouds[3] = 0.;
    scene.sky = Some(Sky { color: [0.4; 3] });
    scene.lighting.atmosphere_per_km = 0.12;
    scene.light_mut(0).direction = Vec3::new(0.1, -1., -0.7).normalize();
    let mut world = World::from_scene(scene);
    let mut camera = composed_frame_camera();
    camera.view_tan = 0.5;
    camera.set_pose(Vec3::new(0., 20., 0.), 0., 1.1);
    let mut column = Column::new(0., 25., 7., [12., -4.]);
    column.layers[4].liquid_g_kg = 0.014;
    let field = WeatherGrid::new([-4096.; 2], [8, 8], 1024., vec![column; 64])?;
    let mut draw = |world: &World, camera: &_| -> Result<Vec<f64>, String> {
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, camera);
        let image = owner.device.read_scene()?;
        Ok(image.rgb.chunks_exact(3).map(|c| c[1]).collect())
    };
    let change = |a: &[f64], b: &[f64]| {
        a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f64>() / super::pixel_count(a.len())
    };
    world.set_weather(Some(&field))?;
    let plain = draw(&world, &camera)?;
    world.set_nested_weather(&field, [])?;
    world.set_cloud_phase(1, 0.);
    let initial = draw(&world, &camera)?;
    let detail = change(&plain, &initial);
    let mut previous = initial.clone();
    let mut largest = 0_f64;
    for step in 1_u8..=20 {
        world.set_cloud_phase(1, f32::from(step) / 20.);
        let next = draw(&world, &camera)?;
        largest = largest.max(change(&previous, &next));
        previous = next;
    }
    let movement = change(&initial, &previous);
    world.set_nested_weather(&field, [])?;
    world.set_cloud_phase(2, 0.);
    let boundary = change(&previous, &draw(&world, &camera)?);
    eprintln!(
        "cloud texture detail={detail} movement={movement} largest={largest} boundary={boundary}"
    );
    assert!(detail > 0.005 && movement > 0.005, "(guard weather_grid)");
    assert!(largest < movement * 0.3 && boundary < 0.001);
    // In a uniform, opaque deck only diffuse fill reaches the lower
    // surface. Wind should move much less texture through that shadow
    // than across a sunlit wisp in the same view.
    column.layers[4].liquid_g_kg = 0.45;
    let dense = WeatherGrid::new([-4096.; 2], [8, 8], 1024., vec![column; 64])?;
    world.set_nested_weather(&dense, [])?;
    world.set_cloud_phase(1, 0.);
    let shaded = draw(&world, &camera)?;
    world.set_cloud_phase(1, 1.);
    let dark_movement = change(&shaded, &draw(&world, &camera)?);
    eprintln!("shaded cloud movement={dark_movement}, sunlit={movement}");
    assert!(dark_movement < 0.5 * movement, "grain visible in dense shadow");
    // Thicken a nearby wisp in front of a fixed opaque cloud 10 km
    // farther away. The distant texture should fade in place. Sampling
    // at the mean distance sweeps unrelated noise through the clear gap.
    camera.set_pose(Vec3::new(0., 1900., 0.), 0., 0.);
    camera.view_tan = 0.025;
    let mut previous = Vec::new();
    let mut variation = 0.;
    let mut first = Vec::new();
    for step in 0..=16 {
        let mut cells = vec![Column::new(0., 24., 5., [0.; 2]); 8 * 56];
        for row in [4, 5, 6, 48] {
            for cell in &mut cells[row * 8..row * 8 + 8] {
                cell.layers[4].liquid_g_kg = if row == 48 {
                    f64::from(step) * 0.002
                } else {
                    0.05
                };
            }
        }
        let grid = WeatherGrid::new([-1024., -14336.], [8, 56], 256., cells)?;
        world.set_nested_weather(&grid, [])?;
        world.set_cloud_phase(10, 1.);
        let frame = draw(&world, &camera)?;
        if step == 0 {
            first = frame.clone();
        } else {
            variation += change(&previous, &frame);
        }
        previous = frame;
    }
    let fade = change(&first, &previous);
    eprintln!("separated clouds fade={fade} variation={variation}");
    assert!(
        fade > 0.001 && variation < 2. * fade,
        "(guard weather_grid)"
    );
    Ok(())
}

#[test]
fn regional_storm_lighting_survives_a_lateral_grid_shift() -> Result<(), String> {
    let mut owner = open(65, 65)?;
    let mut scene = wall_scene(5.);
    scene.fog.enabled = false;
    scene.lighting.clouds[3] = 0.;
    scene.sky = Some(Sky { color: [0.4; 3] });
    scene.lighting.atmosphere_per_km = 0.12;
    scene.light_mut(0).direction = Vec3::new(-0.1, -1., -0.7).normalize();
    let mut world = World::from_scene(scene);
    let mut camera = composed_frame_camera();
    camera.view_tan = 0.025;
    camera.set_pose(Vec3::new(0., 650., 0.), 0.19, 0.38);
    // The first cloudy regional row begins to contribute 5.2 km away.
    // Its density is constant across x, so sliding the side faces of
    // the grid must not expose a bright line through the opaque core.
    let mut cells = vec![Column::new(0., 28., 15., [0.; 2]); 16 * 8];
    let clear = WeatherGrid::new([-20480., -19280.], [16, 8], 2560., cells.clone())?;
    world.set_nested_weather(&clear, [])?;
    PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
    let centre = 3 * (32 * 65 + 32) + 1;
    let sky = owner.device.read_scene()?.rgb[centre];
    for cell in &mut cells[..16 * 5] {
        cell.layers[4].liquid_g_kg = 0.95;
        let top = &mut cell.layers[4];
        top.humidity_g_kg = genos_scene::weather::saturation_g_kg(top.temperature_c, top.pressure_pa);
        assert!(cell.cloud_top_m() > 5000.);
    }
    let mut values = Vec::new();
    for offset in 0..=20 {
        let field = WeatherGrid::new(
            [-20480. + f64::from(offset) * 128., -19280.],
            [16, 8],
            2560.,
            cells.clone(),
        )?;
        world.set_nested_weather(&field, [])?;
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let image = owner.device.read_scene()?;
        values.push(image.rgb[centre]);
    }
    let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    eprintln!("regional storm lateral shift {lo}..{hi} clear={sky} samples={values:?}");
    assert!((sky - lo).abs() > 0.01, "storm absent from the probe");
    assert!(lo > 0. && hi - lo < 0.01);
    Ok(())
}

#[test]
fn regional_crown_matches_aircraft_visibility_above_the_anvil() -> Result<(), String> {
    use genos_scene::weather::{Band, saturation_g_kg};
    let mut owner = open(65, 65)?;
    let mut camera = composed_frame_camera();
    camera.far = 1000.;
    camera.set_pose(Vec3::new(0., 11700., 0.), 0., 0.);
    let mut scene = super::wall_target(850., 150.);
    scene.wall_mut(0).base += 11699.;
    scene.fog.enabled = false;
    scene.light_mut(0).direction = Vec3::new(-0.1, -1., -0.15).normalize();
    let mut white = World::from_scene(scene.clone());
    scene.wall_mut(0).color = [0.; 3];
    let mut black = World::from_scene(scene);
    let air = Column::new(0., 30., 20., [0.; 2]);
    let mut tower = air;
    let top = &mut tower.layers[4];
    top.liquid_g_kg = 3.;
    top.humidity_g_kg = saturation_g_kg(top.temperature_c, top.pressure_pa);
    // Translate the field under the same 800 m flight path. The wall
    // lies beyond the weather grid, keeping its illumination constant.
    let mut measure = |field: WeatherGrid, distance: f64| -> Result<(f64, f64), String> {
        let mut draw = |world: &mut World| -> Result<f64, String> {
            world.set_nested_weather(&field, [])?;
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera);
            Ok(owner.device.read_scene()?.rgb[3 * (32 * 65 + 32)])
        };
        let cpu = field
            .optics_between([0., 11700., 0.], [0., 11700., -distance], 0, Band::Visible)
            .ok_or("missing high flight path")?;
        Ok((draw(&mut white)? - draw(&mut black)?, cpu.transmission))
    };
    let clear = measure(
        WeatherGrid::new([-1280., -800.], [2, 1], 2560., vec![air; 2])?,
        800.,
    )?
    .0;
    assert!(clear > 0.01);
    // A ray at 2850 m passes through the last tall column and then
    // clears the sloping top halfway to the shorter neighbour.
    let mut shoulder = air;
    shoulder.ground_m = 11700. - 2850.;
    shoulder.layers[4].liquid_g_kg = 0.04;
    for x in [896., 1024.] {
        let mut cells = vec![air; 9];
        cells[..5].fill(shoulder);
        let field = WeatherGrid::new([-x, -245.], [9, 5], 256., cells.repeat(5))?;
        let (contrast, expected) = measure(field, 245.)?;
        let measured = contrast / clear;
        eprintln!("fine crown x={x} measured={measured} expected={expected}");
        assert!((measured - expected).abs() < 0.01);
        assert_eq!(expected > 0.99, x == 1024.);
    }
    let mut probe = |x: f64, column, crossing: bool, distance: f64| {
        if crossing {
            measure(
                WeatherGrid::new([-1280., -3840.], [1, 2], 2560., vec![air, column])?,
                850.,
            )
        } else {
            measure(
                WeatherGrid::new([-1280. - x, -distance], [2, 1], 2560., vec![column, air])?,
                distance,
            )
        }
    };
    // Translate a shallow bank vertically under the same flight path.
    // Leave 650 m of clear sky behind the bank so the light ray from
    // the wall passes above the cloud before entering the grid.
    for height in [1300., 1900., 2500.] {
        let mut bank = air;
        bank.ground_m = 11700. - height;
        bank.layers[4].liquid_g_kg = 0.02;
        for x in [0., 1920.] {
            let (contrast, expected) = probe(x, bank, false, 200.)?;
            let measured = contrast / clear;
            eprintln!("bank height={height} offset={x} measured={measured} expected={expected}");
            assert!((measured - expected).abs() < 0.01);
            if x > 0. && height != 1900. {
                assert!(expected > 0.999);
            } else {
                assert!(expected < 0.8);
            }
        }
    }
    // The thin margin of a detached cloud leaves this sightline clear.
    // Condensate below it should close the gap at the same coordinate.
    let mut bank = air;
    bank.ground_m = 11700. - 1150.;
    bank.layers[4].liquid_g_kg = 0.02;
    for wet in [false, true] {
        if wet {
            bank.layers[3].liquid_g_kg = 0.1;
        }
        let (contrast, expected) = probe(1920., bank, false, 200.)?;
        let measured = contrast / clear;
        eprintln!("lower deck wet={wet} measured={measured} expected={expected}");
        assert!((measured - expected).abs() < 0.01);
        if wet {
            assert!(expected < 0.9);
        } else {
            assert!(expected > 0.999);
        }
    }
    for x in [0., 40., 80., 120., 160., 240., 1280.] {
        let (contrast, expected) = probe(x, tower, false, 800.)?;
        let measured = contrast / clear;
        eprintln!("crown offset={x} measured={measured} expected={expected}");
        assert!((measured - expected).abs() < 0.01);
        if x == 0. {
            assert!(expected < 0.99);
        }
        if x == 1280. {
            assert!(expected > 0.9999);
        }
    }
    // Turn across the gradient. This flight starts at the peak and
    // leaves the crown well before reaching the wall.
    let (contrast, expected) = probe(0., tower, true, 850.)?;
    let measured = contrast / probe(0., air, true, 850.)?.0;
    eprintln!("crown crossing measured={measured} expected={expected}");
    assert!((0.1..0.99).contains(&expected) && (measured - expected).abs() < 0.01);
    Ok(())
}

#[test]
fn regional_sky_preserves_the_direct_view_as_the_camera_turns() -> Result<(), String> {
    let mut owner = open(129, 97)?;
    let mut scene = wall_scene(5.);
    scene.fog.enabled = false;
    scene.lighting = genos_scene::LightingSettings::preset(genos_scene::LightingPreset::High);
    scene.lighting.clouds[3] = 0.;
    scene.sky = Some(Sky { color: [0.4; 3] });
    scene.lighting.atmosphere_per_km = 0.12;
    scene.light_mut(0).direction = Vec3::new(0.1, -1., -0.7).normalize();
    let mut world = World::from_scene(scene);
    let mut camera = composed_frame_camera();
    camera.view_tan = 0.25;
    // Both grids cover the entire ray to the ceiling. Only the larger
    // upload uses the shared sky. A half-cloudy field reveals stale views.
    let field = |n: usize| {
        let mut cells = vec![Column::new(0., 25., 7., [12., -4.]); n * n];
        for row in cells.chunks_exact_mut(n) {
            for cell in &mut row[..n / 2] {
                cell.layers[4].liquid_g_kg = 0.08;
            }
        }
        WeatherGrid::new([-(f64::from(u32::try_from(n).expect("grid side"))) * 512.; 2], [n, n], 1024., cells)
    };
    let local = field(16)?;
    let regional = field(32)?;
    let mut means = Vec::new();
    for yaw in [-1.2, 0., 1.2] {
        camera.set_pose(Vec3::new(0., 20., 0.), yaw, 1.0);
        let mut draw = |grid| -> Result<Vec<f64>, String> {
            world.set_nested_weather(grid, [])?;
            world.set_cloud_phase(2, 0.);
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            Ok(owner.device.read_scene()?.rgb)
        };
        let reference = draw(&local)?;
        let sky = draw(&regional)?;
        assert_eq!(owner.device.weather_sky_age(), Some(0));
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        assert_eq!(owner.device.weather_sky_age(), Some(1));
        // A quality change must invalidate the old sampling layout even
        // when neither the camera nor the underlying weather moved.
        let original = owner.device.lighting_settings();
        assert_eq!(owner.device.weather_sky_samples(), Some([176, 104]));
        for (preset, dims) in [
            (genos_scene::LightingPreset::Low, [96, 56]),
            (genos_scene::LightingPreset::High, [176, 104]),
        ] {
            let mut settings = genos_scene::LightingSettings::preset(preset);
            settings.clouds = original.clouds;
            settings.atmosphere_per_km = original.atmosphere_per_km;
            owner.device.set_lighting_settings(settings);
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            assert_eq!(owner.device.lighting_settings().preset, preset);
            assert_eq!(owner.device.weather_sky_samples(), Some(dims));
            assert_eq!(owner.device.weather_sky_age(), Some(0));
            let image = owner.device.read_scene()?.rgb;
            let error = image.iter().zip(&reference).map(|(a, b)| (a - b).abs()).sum::<f64>()
                / super::pixel_count(image.len());
            eprintln!("regional sky {preset:?} yaw={yaw} error={error}");
            assert!(error < 0.01);
        }
        world.set_cloud_phase(2, 0.5);
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        assert_eq!(owner.device.weather_sky_age(), Some(0));
        camera.set_pose(Vec3::new(0., 20., 0.), yaw + 0.1, 1.0);
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        assert_eq!(owner.device.weather_sky_age(), Some(0));
        let error = sky
            .iter()
            .zip(&reference)
            .map(|(x, y)| (x - y).abs())
            .sum::<f64>()
            / super::pixel_count(sky.len());
        let mean = sky.iter().sum::<f64>() / super::pixel_count(sky.len());
        eprintln!("regional sky yaw={yaw} mean={mean} mean absolute error={error}");
        assert!(error < 0.01);
        means.push(mean);
    }
    assert!((means[0] - means[2]).abs() > 0.01);
    Ok(())
}

#[test]
fn regional_bank_lighting_crosses_the_fine_grid_edge() -> Result<(), String> {
    let mut owner = open(65, 65)?;
    let mut scene = wall_scene(5.);
    scene.fog.enabled = false;
    scene.lighting.clouds[3] = 0.;
    scene.sky = Some(Sky { color: [0.4; 3] });
    scene.lighting.atmosphere_per_km = 0.12;
    scene.light_mut(0).direction = Vec3::new(0., -1., -0.2).normalize();
    let mut world = World::from_scene(scene);
    let mut camera = composed_frame_camera();
    camera.view_tan = 0.015;
    // The sightline runs parallel to the site boundary. At the edge the
    // upper bank comes from the neighbouring regional columns on both sides.
    let dry = Column::new(0., 25., 10., [0.; 2]);
    let mut wet = dry;
    wet.layers[4].liquid_g_kg = 0.12;
    let region = |c| WeatherGrid::new([-7680., -12800.], [6, 6], 2560., vec![c; 36]);
    let site = WeatherGrid::new([-2560., -10240.], [10, 40], 256., vec![dry; 400])?;
    let mut sample = |world: &World, x| -> Result<f64, String> {
        camera.set_pose(Vec3::new(x, 300., -512.), 0., 0.29);
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, &camera);
        Ok(owner.device.read_scene()?.rgb[3 * (32 * 65 + 32) + 1])
    };
    world.set_nested_weather(&region(dry)?, [&site])?;
    let sky = sample(&world, -1.)?;
    world.set_nested_weather(&region(wet)?, [&site])?;
    let inside = sample(&world, -1.)?;
    let outside = sample(&world, 1.)?;
    eprintln!("bank across site boundary: sky={sky} inside={inside} outside={outside}");
    assert!((sky - outside).abs() > 0.01);
    assert!((inside - outside).abs() < 0.01);
    Ok(())
}

#[test]
fn projected_sunlight_keeps_the_coastal_shadow_during_a_climb() -> Result<(), String> {
    let mut owner = open(65, 65)?;
    let mut camera = composed_frame_camera();
    camera.far = 4000.;
    let mut scene = super::shadow_receiver();
    scene.fog.enabled = false;
    scene.light_mut(0).direction = Vec3::new(-2., -1., -1.).normalize();
    let mut world = World::from_scene(scene);
    let mut draw = |altitude: f32, grid: &WeatherGrid| -> Result<f64, String> {
        // Hold the centre ray on the same wall 32 m above sea level.
        let drop = altitude - 32.;
        camera.set_pose(Vec3::new(32., altitude, 0.), 0., -drop.atan2(1800.));
        world.set_weather(Some(grid))?;
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let image = owner.device.read_scene()?;
        let i = usize::try_from((image.height / 2) * image.width + image.width / 2)
            .map_err(|e| e.to_string())?;
        assert!((image.distance_m[i] - f64::from(drop.hypot(1800.))).abs() < 2.);
        Ok(image.rgb[3 * i])
    };
    let dry = Column::new(0., 12., 4., [0.; 2]);
    let mut cloud = dry;
    cloud.layers[3].liquid_g_kg = 0.014;
    let mut fog = dry;
    fog.layers[1].liquid_g_kg = 0.02;
    let tiled = |air| WeatherGrid::new([-2560.; 2], [10, 10], 512., vec![air; 100]);
    // The camera ray stays at x=32. Only the sun ray crosses this bank,
    // so the cloud cannot darken the wall through view extinction alone.
    let bank = WeatherGrid::new(
        [-2560.; 2],
        [10, 10],
        512.,
        (0..100).map(|i| if i % 10 >= 6 { cloud } else { dry }).collect(),
    )?;
    let mut initial = None;
    for altitude in [1023., 1024., 1200., 3300.] {
        let lit = draw(altitude, &tiled(dry)?)?;
        let shadow = draw(altitude, &bank)?;
        eprintln!("altitude {altitude} clear {lit} shadow {shadow}");
        assert!(shadow < lit * 0.85, "(guard weather_shadows)");
        let transmission = shadow / lit;
        let reference = *initial.get_or_insert(transmission);
        assert!((transmission - reference).abs() < 0.01, "shadow moved at {altitude} m");
        for air in [cloud, fog] {
            let direct = WeatherGrid::new([-2560.; 2], [1, 1], 5120., vec![air])?;
            let traced = draw(altitude, &direct)?;
            let cached = draw(altitude, &tiled(air)?)?;
            eprintln!("altitude {altitude} lit {lit} traced {traced} cached {cached}");
            assert!(traced > 0. && traced < lit);
            assert!((cached / traced - 1.).abs() < 0.02);
        }
    }
    Ok(())
}

#[test]
fn distant_sky_keeps_the_bank_in_a_narrow_view() -> Result<(), String> {
    let mut owner = open(129, 97)?;
    let mut scene = wall_scene(5.);
    scene.fog.enabled = false;
    scene.lighting.clouds[3] = 0.;
    scene.sky = Some(Sky { color: [0.4; 3] });
    scene.lighting.atmosphere_per_km = 0.003;
    scene.light_mut(0).direction = Vec3::new(0.1, -1., -0.7).normalize();
    let mut world = World::from_scene(scene);
    let mut camera = composed_frame_camera();
    camera.view_tan = 0.025;
    camera.set_pose(Vec3::new(0., 2000., 0.), 0., 0.);
    // A wider empty margin selects the projected path while leaving all
    // columns along the camera rays unchanged. The bank straddles 61 km.
    let mut draw = |width: usize, water: f64| -> Result<Vec<f64>, String> {
        let mut cells = vec![Column::new(0., 25., 7., [0.; 2]); width * 20];
        for row in cells.chunks_exact_mut(width).skip(7).take(2) {
            row[width / 2].layers[4].liquid_g_kg = water;
        }
        let grid = WeatherGrid::new(
            [-(f64::from(u32::try_from(width).expect("grid width"))) * 2560., -102_400.],
            [width, 20],
            5120.,
            cells,
        )?;
        world.set_nested_weather(&grid, [])?;
        world.set_cloud_phase(2, 0.);
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        assert_eq!(owner.device.weather_sky_age().is_some(), width == 64);
        Ok(owner.device.read_scene()?.rgb)
    };
    let dry = draw(8, 0.)?;
    let direct = draw(8, 0.008)?;
    let projected = draw(64, 0.008)?;
    let difference = |image: &[f64]| {
        direct
            .iter()
            .zip(image)
            .map(|(x, y)| (x - y).abs())
            .sum::<f64>()
            / super::pixel_count(direct.len())
    };
    let signal = difference(&dry);
    let error = difference(&projected);
    eprintln!("distant bank mean change {signal}, projection error {error}");
    assert!(signal > 0.01 && error < signal * 0.1);
    Ok(())
}

#[test]
fn projected_sunlight_matches_direct_rays_on_both_sides_of_a_ridge() -> Result<(), String> {
    let mut owner = open(65, 65)?;
    let mut camera = composed_frame_camera();
    camera.far = 4000.;
    let mut scene = super::shadow_receiver();
    scene.wall_mut(0).base += 1768.;
    scene.fog.enabled = false;
    scene.light_mut(0).direction = Vec3::new(-2., -1., -1.).normalize();
    let mut world = World::from_scene(scene);
    let dry = Column::new(1768., 12., 4., [0.; 2]);
    let mut cloud = dry;
    cloud.layers[3].liquid_g_kg = 0.014;
    let mut fog = dry;
    fog.layers[1].liquid_g_kg = 0.02;
    // The same wall at 1800 m lies in the uphill and downhill bands.
    // Fog intersects the receiver, so those taps must use the direct ray.
    for altitude in [1536_f32, 2048.] {
        let drop = altitude - 1800.;
        camera.set_pose(Vec3::new(32., altitude, 0.), 0., -drop.atan2(1800.));
        let mut draw = |air, side: usize| -> Result<f64, String> {
            let step = if side == 1 { 5120. } else { 512. };
            let grid = WeatherGrid::new([-2560.; 2], [side; 2], step, vec![air; side * side])?;
            world.set_weather(Some(&grid))?;
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            let image = owner.device.read_scene()?;
            let i = usize::try_from((image.height / 2) * image.width + image.width / 2)
                .map_err(|e| e.to_string())?;
            assert!((image.distance_m[i] - f64::from(drop.hypot(1800.))).abs() < 2.);
            Ok(image.rgb[3 * i])
        };
        let lit = draw(dry, 1)?;
        for air in [cloud, fog] {
            let traced = draw(air, 1)?;
            let cached = draw(air, 10)?;
            eprintln!("ridge {altitude} lit {lit} traced {traced} cached {cached}");
            assert!(traced > 0. && traced < lit);
            assert!((cached / traced - 1.).abs() < 0.02);
        }
    }
    Ok(())
}

#[test]
fn descending_view_preserves_haze_to_the_edge_of_a_distant_wall() -> Result<(), String> {
    // Both right and bottom edges end inside a partial projection interval.
    let mut owner = open(131, 99)?;
    let mut camera = composed_frame_camera();
    camera.far = 5000.;
    camera.view_tan = 0.08;
    camera.set_pose(Vec3::new(0., 1800., 0.), 0., -0.5_f32.atan());
    let mut scene = super::shadow_receiver();
    scene.wall_mut(0).base += 899.;
    scene.wall_mut(0).color = [0.; 3];
    scene.fog.enabled = false;
    scene.sky = Some(Sky { color: [0.4; 3] });
    scene.lighting.atmosphere_per_km = 0.003;
    let mut world = World::from_scene(scene);
    let mut draw = |width: usize, water: f64| -> Result<_, String> {
        let mut column = Column::new(0., 25., 7., [0.; 2]);
        column.layers[4].liquid_g_kg = water;
        let grid = WeatherGrid::new(
            [-(f64::from(u32::try_from(width).expect("grid width"))) * 256., -5120.],
            [width, 20],
            512.,
            vec![column; width * 20],
        )?;
        world.set_nested_weather(&grid, [])?;
        PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        assert_eq!(owner.device.weather_sky_age().is_some(), width == 64);
        owner.device.read_scene()
    };
    let dry = draw(8, 0.)?;
    let direct = draw(8, 0.001)?;
    let cached = draw(64, 0.001)?;
    let mut hits = 0;
    let mut signal = 0_f64;
    let mut error = 0_f64;
    for (i, &metres) in direct.distance_m.iter().enumerate() {
        if (1800.0..2300.0).contains(&metres) {
            hits += 1;
            signal = signal.max((direct.rgb[3 * i] - dry.rgb[3 * i]).abs());
            error = error.max((direct.rgb[3 * i] - cached.rgb[3 * i]).abs());
        }
    }
    eprintln!("descending wall pixels {hits} signal {signal} error {error}");
    assert!(hits > 1000 && hits < direct.distance_m.len() / 2);
    assert!(signal > 0.01 && error < 0.005);
    Ok(())
}
