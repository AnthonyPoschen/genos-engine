//! Clear sky, measured before exposure and tone mapping.
use super::{composed_frame_camera, open, wall_scene, PresentedFrame, World};
use genos_scene::{sun_direction, Sky, Vec3};

// March along a physical ray, independent of the LUT's altitude substitution.
// Integrate both exponential densities in the same 65,536 intervals.
fn column(sine: f64, altitude: f64) -> [f64; 2] {
    let radius = f64::from(genos_math::curvature::RADIUS_M);
    let origin = radius + altitude;
    let tangent = origin * sine;
    let distance =
        (tangent * tangent + (radius + 120_000.).powi(2) - origin * origin).sqrt() - tangent;
    let steps = 65_536;
    let step = distance / f64::from(steps);
    let mut mass = [0.; 2];
    for i in 0..steps {
        let s = step * (f64::from(i) + 0.5);
        let height = (origin * origin + s * (s + 2. * tangent)).sqrt() - radius;
        for (sum, scale) in mass.iter_mut().zip([8000., 350.]) {
            *sum += (-height / scale).exp() * step / scale;
        }
    }
    mass
}

// The infinite sum of the retained half-flux series is 2 tanh(tau / 2).
// Use the authored directional distribution, excluding the solar disk.
fn radiance(
    sun: f64,
    haze: f64,
    mass: [f64; 2],
    above: [f64; 2],
    azimuth: f64,
    pitch: f64,
) -> [f64; 3] {
    let cosine = sun.sin() * pitch.sin() + sun.cos() * pitch.cos() * azimuth.cos();
    let forward = cosine.max(0.);
    let fraction = haze * 0.7 * above[1];
    let halo =
        (0.05 * above[0] + 0.28 * fraction) * forward.powi(9) + 0.24 * above[1] * forward.powi(160);
    let air = (-12.5 * pitch.sin()).exp();
    std::array::from_fn(|i| {
        let gas = [0.045, 0.098, 0.215][i];
        let vertical = gas + 0.35 * haze;
        let slant = gas * mass[0] + 0.35 * haze * mass[1];
        let beam = (vertical - slant).exp();
        let fill = (0.065 + 0.935 * sun.sin()) * (slant / 2.).tanh() / (vertical / 2.).tanh();
        let zenith = [0.34, 0.69, 1.35][i];
        let horizon = [2.4, 2., 1.65][i];
        let molecular = (zenith + air * (horizon - zenith)) * (0.85 + 0.35 * cosine * cosine);
        0.4 * fill * ((1. - fraction) * molecular * above[0] + fraction * horizon) + beam * halo
    })
}

#[test]
fn clear_sky_matches_integrated_air_columns() -> Result<(), String> {
    let mut owner = open(65, 65)?;
    let mut camera = composed_frame_camera();
    camera.view_tan = 0.01;
    let mut scene = wall_scene(5.);
    scene.fog.enabled = false;
    scene.sky = Some(Sky { color: [0.4; 3] });
    scene.lighting.clouds[3] = 0.;
    let mut world = World::from_scene(scene);
    let mut peak = 0_f64;
    for degrees in [5_f32, 20., 60.] {
        let sun = f64::from(degrees).to_radians();
        let mass = column(sun.sin(), 0.);
        world.scene.light_mut(0).direction = sun_direction(0., degrees, 1.);
        for altitude in [20_f32, 350., 2000., 8000.] {
            let above = column(1., altitude.into());
            for haze in [0.01_f32, 0.14, 0.65] {
                world.scene.lighting.atmosphere_per_km = haze;
                for (yaw, pitch) in [(90_f32, 1_f32), (180., 85.), (0., degrees + 3.)] {
                    camera.set_pose(
                        Vec3::new(0., altitude, 0.),
                        yaw.to_radians(),
                        pitch.to_radians(),
                    );
                    let _ = PresentedFrame::from_draw(
                        &mut owner.window,
                        &mut owner.device,
                        &world,
                        &camera,
                    );
                    let image = owner.device.read_scene()?;
                    let centre = usize::try_from(image.height / 2 * image.width + image.width / 2)
                        .map_err(|e| e.to_string())?;
                    let rgb = &image.rgb[3 * centre..3 * centre + 3];
                    let reference = radiance(
                        sun,
                        haze.into(),
                        mass,
                        above,
                        f64::from(camera.yaw),
                        // set_pose limits elevation near the zenith.
                        f64::from(camera.pitch),
                    );
                    for (&channel, expected) in rgb.iter().zip(reference) {
                        let error = (channel - expected).abs();
                        assert!(error < 0.003, "(guard sky_scattering) sun {degrees} height {altitude} haze {haze} yaw {yaw} pitch {pitch}: {rgb:?} vs {reference:?}");
                        peak = peak.max(error);
                    }
                }
            }
        }
    }
    eprintln!("sky peak absolute RGB error {peak}");
    Ok(())
}

fn still_ocean(azimuth: f32, elevation: f32) -> Result<World, String> {
    use genos_scene::{Floor, Light, Scene};
    let mut scene = Scene::empty(Floor {
        position: Vec3::new(0., -80., 0.),
        // The narrowest pitch still keeps every seabed hit within 16 m of centre.
        // Avoid building a 600 m wide voxel field during shader compilation.
        half_x: 32.,
        half_z: 300.,
        color: [0.1; 3],
    });
    scene.fog.enabled = false;
    scene.lighting.cone.enabled = false;
    scene.hdr = genos_scene::HdrSettings::for_preset(genos_scene::LightingPreset::High);
    scene.hdr.exposure_mode = genos_scene::ExposureMode::Fixed;
    scene.lighting.compose_reuse = false;
    scene.lighting.direct.resolution_scale = 1;
    scene.lighting.atmosphere_per_km = 0.14;
    scene.sky = Some(Sky { color: [0.4; 3] });
    scene.set_lights(vec![Light {
        position: Vec3::ZERO,
        direction: sun_direction(azimuth, elevation, 1.),
        color: [1.; 3],
    }]);
    scene.reflections.water = true;
    scene.water.add_ocean(0., 80., vec![])?;
    Ok(World::from_scene(scene))
}

#[test]
fn still_water_mirrors_the_solar_disk() -> Result<(), String> {
    let mut owner = open(129, 129)?;
    let mut camera = composed_frame_camera();
    camera.view_tan = 0.04;
    let world = still_ocean(1., 20.)?;
    let mut centroid = |pitch: f32| {
        camera.set_pose(Vec3::new(0., 5., 0.), 0., pitch.to_radians());
        let frame =
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let green: Vec<_> = frame.pixels.chunks_exact(4).map(|p| p[1]).collect();
        let low = green.iter().min().copied().unwrap();
        let high = green.iter().max().copied().unwrap();
        // The disk is about 15 pixels across before bloom. Isolate the
        // bright core in each image independently of Fresnel attenuation.
        let mut sum = [0.; 3];
        for (index, &channel) in green.iter().enumerate() {
            if channel > high - (high - low) / 10 {
                sum[0] += f64::from(u32::try_from(index % 129).unwrap());
                sum[1] += f64::from(u32::try_from(index / 129).unwrap());
                sum[2] += 1.;
            }
        }
        assert!(
            high - low > 20 && (60.0..320.0).contains(&sum[2]),
            "(guard water_light) pitch {pitch} range {low}..{high} disk pixels {}",
            sum[2]
        );
        [sum[0] / sum[2], sum[1] / sum[2]]
    };
    let sky = centroid(19.);
    let water = centroid(-19.);
    eprintln!("disk {sky:?} reflection {water:?}");
    assert!((sky[0] - 64.).abs() > 15. && (sky[1] - 64.).abs() > 15.);
    assert!(
        (sky[0] - water[0]).abs() < 1. && (sky[1] + water[1] - 128.).abs() < 1.,
        "(guard water_light) disk {sky:?} reflection {water:?}"
    );
    Ok(())
}

fn coastal_bank(x: f64) -> Result<genos_scene::weather::WeatherGrid, &'static str> {
    use genos_scene::weather::{Column, WeatherGrid};
    let mut cells = vec![Column::new(0., 12., 4., [0.; 2]); 11 * 34];
    for row in 4..7 {
        for col in 4..7 {
            cells[row * 11 + col].layers[3].liquid_g_kg = 0.5;
        }
    }
    WeatherGrid::new([x - 176., -1024.], [11, 34], 32., cells)
}

#[test]
fn moving_bank_shades_the_reflected_disk_under_a_clear_sun() -> Result<(), String> {
    let mut owner = open(129, 129)?;
    let mut camera = composed_frame_camera();
    camera.view_tan = 0.04;
    camera.set_pose(Vec3::new(0., 112., 0.), 0., -45_f32.to_radians());
    let mut world = still_ocean(0., 45.)?;
    // Lock the exposure from frame one, before the bank starts moving.
    world.scene.hdr.adapt_down = 0.0001;
    world.scene.hdr.adapt_up = 0.0001;
    // The central ray hits the ocean at z=-112. At 736 m altitude
    // the reflected ray is at z=-848 and the eye's sun ray at -624.
    let mut samples = Vec::new();
    for step in -12..=12 {
        let x = f64::from(step) * 8.;
        let bank = coastal_bank(x)?;
        let toward = [
            0.,
            std::f64::consts::FRAC_1_SQRT_2,
            -std::f64::consts::FRAC_1_SQRT_2,
        ];
        let sun = |p| {
            bank.solar_path(p, toward, 0, &[])
                .map(|ray| ray.transmission)
                .ok_or("missing solar path")
        };
        let t = sun([0., 0., -112.])?;
        assert!(sun([0., 112., 0.])? > 0.99);
        world.set_weather(Some(&bank))?;
        let frame =
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let green = frame.pixels[4 * (64 * 129 + 64) + 1];
        eprintln!("x={x} t={t} green={green}");
        samples.push((t, green));
    }
    assert!(samples[0].0 > 0.99 && samples[12].0 < 0.001);
    let (clear, shaded) = (samples[0].1, samples[12].1);
    assert!(
        clear.abs_diff(shaded) > 80 && clear > shaded,
        "(guard weather_grid) {samples:?}"
    );
    for (i, &(t, green)) in samples.iter().enumerate() {
        let mirror = samples[samples.len() - 1 - i].1;
        assert!(green.abs_diff(mirror) <= 3, "asymmetric crossing at {i}");
        if i < 12 {
            assert!(
                samples[i + 1].1 <= green.saturating_add(3),
                "glint brightened at {i}"
            );
        }
        if t > 0.99 {
            assert!(green.abs_diff(clear) <= 3, "glint missing at {i}");
        } else if t < 0.01 {
            assert!(green.abs_diff(shaded) <= 10, "glint leaked at {i}");
        }
    }
    Ok(())
}

#[test]
fn coastal_descent_tracks_one_cloud_on_glass_water_and_land() -> Result<(), String> {
    use genos_render::{
        identity_pose, Bounds, DrawKind, Glass, Object, Surface, TerrainPatch, TerrainSample,
        TerrainVertex,
    };
    let mut owner = open(129, 129)?;
    let mut camera = composed_frame_camera();
    camera.view_tan = 0.04;
    let mut world = still_ocean(0., 45.)?;
    camera.far = 3000.;
    world.terrain_horizon_m = 12000.;
    // The left bank rises inland. Its edge divides the reflected solar
    // disk between a horizontal pane on the bank and the sea to the right.
    let corners = [[-16., -150.], [-16., -50.], [0., -150.], [0., -50.]];
    let vertices = [0, 1, 2, 2, 1, 3].map(|i| {
        let tile = TerrainSample {
            height: 8. - 0.5 * corners[i][0],
            normal: [1. / 5_f32.sqrt(), 2. / 5_f32.sqrt(), 0.],
            color: [0.6; 3],
        };
        TerrainVertex::new(corners[i], tile, tile)
    });
    let land = world.surfaces.len();
    world.surfaces.push(Surface {
        material_flags: genos_render::MAT_TERRAIN,
        ..Surface::default()
    });
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [-8., 12., -100.],
            half: [8., 4., 50.],
        },
        kind: DrawKind::Terrain {
            patch: TerrainPatch::new(vertices.to_vec()),
            surface: land,
            blend: 0.,
        },
    });
    world.surfaces.push(Surface {
        glass: Some(Glass::pane(0.1)),
        ..Surface::default()
    });
    let pane = world.objects.len();
    let quad = [
        [-2., 24., -96.],
        [-2., 24., -80.],
        [0., 24., -96.],
        [0., 24., -80.],
    ];
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [-1., 24., -88.],
            half: [1., 0.01, 8.],
        },
        kind: DrawKind::Mesh {
            vertices: [0, 1, 2, 2, 1, 3].map(|i| quad[i]).to_vec().into(),
            normals: Default::default(),
            texcoords: Default::default(),
            color: [1.; 3],
            colors: Default::default(),
            pose: identity_pose(),
            emission: [0.; 3],
            surface: Some(land + 1),
        },
    });
    for ev in [0., 1., 2.] {
        let mut reference = None;
        for preset in [
            genos_scene::LightingPreset::Low,
            genos_scene::LightingPreset::High,
        ] {
            world.scene.lighting = genos_scene::LightingSettings::preset(preset);
            world.scene.lighting.atmosphere_per_km = 0.14;
            world.scene.hdr = genos_scene::HdrSettings::for_preset(preset);
            world.scene.hdr.exposure_mode = genos_scene::ExposureMode::Fixed;
            world.scene.hdr.adapt_down = 0.0001;
            world.scene.hdr.adapt_up = 0.0001;
            world.scene.hdr.ev100 = ev;
            world.scene.hdr.transition = 0.;

            // Fly the same 12 m descent twice so hiding the pane never
            // interrupts the moving view. The central water hit stays at z=-112.
            let mut pass = |hidden| -> Result<Vec<[u8; 3]>, String> {
                world.objects[pane].hidden = hidden;
                let mut samples = Vec::new();
                for step in -24_i16..=24 {
                    let h = 112. - f32::from(step) * 0.25;
                    camera.set_pose(Vec3::new(0., h, h - 112.), 0., -45_f32.to_radians());
                    let grid = coastal_bank(f64::from(step) * 4.)?;
                    let sun = |point| {
                        grid.solar_path(point, [0., 1., -1.], 0, &[])
                            .map(|r| r.transmission)
                            .ok_or("missing sun ray")
                    };
                    assert!(sun([0., h.into(), (h - 112.).into()])? > 0.99);
                    for point in [[-4., 10., -102.], [-0.25, 24., -88.], [0.3, 0., -112.]] {
                        let t = sun(point)?;
                        if step.abs() <= 8 {
                            assert!(t < 0.01, "shaded {point:?} t={t}");
                        } else if step.abs() >= 20 {
                            assert!(t > 0.99, "clear {point:?} t={t}");
                        }
                    }
                    world.set_weather(Some(&grid))?;
                    let frame = PresentedFrame::from_draw(
                        &mut owner.window,
                        &mut owner.device,
                        &world,
                        &camera,
                    );
                    samples.push([20_usize, 61, 67].map(|u| frame.pixels[4 * (64 * 129 + u) + 1]));
                }
                Ok(samples)
            };
            let visible = pass(false)?;
            let bare = pass(true)?;
            if let Some(previous) = reference.replace(visible.clone()) {
                let peak = visible
                    .iter()
                    .flatten()
                    .zip(previous.iter().flatten())
                    .map(|(a, b)| a.abs_diff(*b))
                    .max()
                    .ok_or("empty pass")?;
                eprintln!("peak Low/High green difference={peak}");
                assert!(peak <= 16, "coastal preset divergence {peak}");
            }
            let mut clear = [255; 3];
            let mut dark = [0; 3];
            for (i, (view, reference)) in visible.iter().zip(bare).enumerate() {
                let channels = [view[0], view[1].abs_diff(reference[1]), view[2]];
                let d = i.abs_diff(24);
                for k in 0..3 {
                    if d >= 20 {
                        clear[k] = clear[k].min(channels[k]);
                    } else if d <= 8 {
                        dark[k] = dark[k].max(channels[k]);
                    }
                }
                if i % 8 == 0 {
                    eprintln!("{preset:?} frame={i} slope/glass/sea={channels:?}");
                }
            }
            eprintln!("{preset:?} EV {ev} minimum clear={clear:?} maximum shaded={dark:?}");
            // Keep the absolute glint margin at the review exposure. AgX
            // compresses both ends of the range. At every exposure the disk
            // must be bright and lose over 60% of its signal under the bank.
            assert!(clear[2] > 180 && f64::from(dark[2]) < 0.4 * f64::from(clear[2]));
            if ev == 1. {
                assert!(clear[2].saturating_sub(dark[2]) > 150);
            }
            for (k, margin) in [12, 50].into_iter().enumerate() {
                assert!(
                    clear[k].saturating_sub(dark[k]) > margin,
                    "(guard weather_grid) {preset:?} channel {k}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn distant_sea_tracks_the_reflected_sun_across_a_bank() -> Result<(), String> {
    use genos_scene::weather::{Column, WeatherGrid};
    let mut owner = open(129, 129)?;
    let mut camera = composed_frame_camera();
    camera.view_tan = 0.04;
    let mut world = still_ocean(0., 45.)?;
    for height in [180., 224., 300.] {
        camera.set_pose(Vec3::new(0., height, 0.), 0., -45_f32.to_radians());
        let mut samples = Vec::new();
        for x in [-256., 0., 256.] {
            // Add clear columns on both sides to enable the regional cache
            // without changing the central eye, reflected or solar paths.
            let mut draw = |width: usize| -> Result<u8, String> {
                let mut cells = vec![Column::new(0., 12., 4., [0.; 2]); width * 36];
                for row in 3..10 {
                    for col in width / 2 - 2..width / 2 + 2 {
                        cells[row * width + col].layers[3].liquid_g_kg = 0.5;
                    }
                }
                let bank =
                    WeatherGrid::new([x - 16. * f64::from(u32::try_from(width).expect("grid width")), -1152.], [width, 36], 32., cells)?;
                world.set_weather(Some(&bank))?;
                let frame = PresentedFrame::from_draw(
                    &mut owner.window,
                    &mut owner.device,
                    &world,
                    &camera,
                );
                Ok(frame.pixels[4 * (64 * 129 + 64) + 1])
            };
            let direct = draw(20)?;
            let cached = draw(32)?;
            eprintln!("reflected sun height={height} x={x} direct={direct} cached={cached}");
            assert!(direct.abs_diff(cached) <= 5);
            samples.push(cached);
        }
        assert!(samples[0].min(samples[2]) > samples[1].saturating_add(80));
    }
    Ok(())
}

#[test]
fn cloud_height_keeps_neighbouring_sightlines_continuous() -> Result<(), String> {
    let mut owner = open(768, 320)?;
    let mut camera = composed_frame_camera();
    let mut scene = wall_scene(5.);
    scene.fog.enabled = false;
    scene.sky = Some(Sky {
        color: [0.3675, 0.48, 0.615],
    });
    scene.lighting.atmosphere_per_km = 0.12;
    scene.lighting.clouds = [0., 0., 1050., 0.48];
    scene.light_mut(0).direction = Vec3::new(0.78, -1., 0.57);
    scene.light_mut(0).color = [5.12, 4.88, 4.56];
    let world = World::from_scene(scene);
    // At this crossing the old first sample moved up to 1.5 km away
    // on near-horizontal rays, leaving clear stripes through nearby cloud.
    for (height, pitch) in [(1241.17, -0.206), (1100., 0.)] {
        camera.set_pose(Vec3::new(-80900.92, height, 65460.527), -6.351_396, pitch);
        let _ = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
        let image = owner.device.read_scene()?;
        let width = usize::try_from(image.width).expect("image width");
        // Compare row means in scene-linear green. This rejects coherent
        // bands while allowing local changes across a billowing edge.
        let rows: Vec<_> = image
            .rgb
            .chunks_exact(3 * width)
            .map(|row| row.iter().skip(1).step_by(3).sum::<f64>() / f64::from(image.width))
            .collect();
        assert!(rows.iter().any(|&v| v < 0.6) && rows.iter().any(|&v| v > 1.4));
        let peak = rows
            .windows(3)
            .map(|r| (r[1] - f64::midpoint(r[0], r[2])).abs())
            .fold(0., f64::max);
        eprintln!("cloud height {height} m peak row deviation {peak}");
        assert!(peak < 0.02, "cloud bands at {height} m, deviation {peak}");
    }
    Ok(())
}

#[test]
fn intensifier_preserves_the_intervening_fog_in_a_four_power_scope() -> Result<(), String> {
    use super::scope_fixture;
    use genos_scene::weather::{Column, WeatherGrid};

    let mut owner = open(320, 240)?;
    let mut camera = composed_frame_camera();
    camera.view_tan = scope_fixture::BASE_TAN;
    camera.far = 1000.;
    camera.set_pose(Vec3::new(0., 6., 0.), 0., 0.);
    let mut scene = wall_scene(250.);
    scene.fog.enabled = false;
    scene.hdr.exposure_mode = genos_scene::ExposureMode::Fixed;
    scene.hdr.ev100 = 0.;
    scene.sky = Some(Sky { color: [0.002; 3] });
    scene.light_mut(0).direction = Vec3::new(-1., -0.1, -1.).normalize();
    scene.light_mut(0).color = [0.03; 3];
    let clear = Column::new(0., 10., 5., [0.; 2]);
    let mut fog = clear;
    fog.layers[0].liquid_g_kg = 1.;
    let mut world = World::from_scene(scene);
    for scoped in [false, true] {
        if scoped {
            owner.device.set_native_scope(true);
            owner.device.set_scope(Some(scope_fixture::acog_view(
                [0.; 3],
                scope_fixture::measure_settings(),
            )));
        }
        let mut draw = |gain, middle, white| -> Result<f64, String> {
            let field = WeatherGrid::new([-50., -275.], [1, 3], 100., vec![clear, middle, clear])?;
            world.set_weather(Some(&field))?;
            world.image_intensifier = gain;
            world.scene.wall_mut(0).color = [if white { 1. } else { 0. }; 3];
            let frame =
                PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            assert_eq!(owner.device.native_scope_active(), scoped);
            let linear = owner.device.read_scene()?;
            // Average a small area inside the lens, clear of the reticle.
            let mut green = 0.;
            for y in 110..115 {
                for x in 166..171 {
                    let i = y * 320 + x;
                    assert!((linear.distance_m[i] - 250.).abs() < 2.);
                    green += f64::from(frame.pixels[4 * i + 1]);
                }
            }
            Ok(green / 25.)
        };
        let plain = draw(0, clear, true)?;
        let bright = draw(4, clear, true)?;
        let dark = draw(4, clear, false)?;
        let hidden = draw(4, fog, true)?;
        let background = draw(4, fog, false)?;
        eprintln!(
            "scope={scoped} plain={plain} intensified={bright}/{dark} fog={hidden}/{background}"
        );
        assert!(bright > plain + 10.);
        assert!(bright > dark + 20.);
        assert!((hidden - background).abs() < (bright - dark) * 0.05);
    }
    Ok(())
}

#[test]
fn sea_and_foreground_haze_share_one_exposure() -> Result<(), String> {
    use genos_scene::weather::{Column, WeatherGrid};

    let mut camera = composed_frame_camera();
    camera.view_tan = 0.04;
    camera.set_pose(Vec3::new(0., 112., 0.), 0., -45_f32.to_radians());
    let mut world = still_ocean(15., 45.)?;
    world.scene.hdr.display = genos_scene::DisplayTransform::Legacy;
    world.scene.hdr.bloom = false;
    world.scene.hdr.compensation = 0.;
    world.scene.hdr.adapt_down = 0.0001;
    world.scene.hdr.adapt_up = 0.0001;
    world.scene.hdr.transition = 0.;
    let mut samples = [[0.; 2]; 2];
    for (row, ev) in samples.iter_mut().zip([0., 1.]) {
        let mut owner = open(129, 129)?;
        world.scene.hdr.ev100 = ev;
        for (sample, density) in row.iter_mut().zip([0., 0.01]) {
            // Cross only the camera leg, leaving the reflected sky clear.
            let mut air = Column::new(0., 12., 4., [0.; 2]);
            for layer in &mut air.layers {
                layer.aerosol_per_m = density;
            }
            let field = WeatherGrid::new([-32., -80.], [1, 1], 64., vec![air])?;
            world.set_weather(Some(&field))?;
            let mut draw = |display| {
                world.scene.hdr.display = display;
                let frame = PresentedFrame::from_draw(
                    &mut owner.window,
                    &mut owner.device,
                    &world,
                    &camera,
                );
                let i = 4 * (64 * 129 + 64);
                [2, 1, 0].map(|channel| f64::from(frame.pixels[i + channel]))
            };
            let linear = draw(genos_scene::DisplayTransform::Legacy);
            assert!(linear.iter().all(|&c| c > 0. && c < 160.));
            *sample = linear[1];
            let expected = genos_render::agx_rec709(linear.map(|c| c / 255.));
            let formed = draw(genos_scene::DisplayTransform::Agx);
            eprintln!(
                "EV {ev} density {density} linear={linear:?} agx={formed:?} expected={expected:?}"
            );
            for (code, reference) in formed.into_iter().zip(expected) {
                assert!((code - 255. * reference).abs() < 4.);
            }
        }
    }
    eprintln!("water green at EV 0 and 1, clear and hazy: {samples:?}");
    assert!((samples[0][0] - samples[0][1]).abs() > 5.);
    for (full, half) in samples[0].into_iter().zip(samples[1]) {
        // Both samples lie in the linear portion of the display shoulder.
        assert!((10.0..160.0).contains(&full));
        assert!((full - 2. * half).abs() <= 2.);
    }
    Ok(())
}
