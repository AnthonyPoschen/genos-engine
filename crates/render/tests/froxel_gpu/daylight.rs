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
    let air = (-4.5 * pitch.sin()).exp();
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

#[test]
fn still_water_mirrors_the_solar_disk() -> Result<(), String> {
    use genos_scene::{Floor, Light, Scene};
    let mut owner = open(129, 129)?;
    let mut camera = composed_frame_camera();
    camera.view_tan = 0.04;
    let mut scene = Scene::empty(Floor {
        position: Vec3::new(0., -80., 0.),
        half_x: 300.,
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
        direction: sun_direction(1., 20., 1.),
        color: [1.; 3],
    }]);
    scene.reflections.water = true;
    scene.water.add_ocean(0., 80., vec![])?;
    let world = World::from_scene(scene);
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
