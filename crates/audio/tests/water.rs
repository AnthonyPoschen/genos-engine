use genos_audio::{AcousticScene, Listener, Medium, Paths, Propagation, Route, Vec3};
use genos_load::Pcm;
use genos_physics::{
    water::{GerstnerWave, RiverPoint, Water},
    WidePos, World,
};

fn listener(position: Vec3) -> Listener {
    Listener {
        position,
        facing: -Vec3::Z,
        velocity: Vec3::ZERO,
    }
}

fn impulse(paths: &Paths) -> Vec<f32> {
    let pcm = Pcm {
        channels: 1,
        sample_rate: 48_000,
        samples: vec![30_000],
    };
    let mut voice = Propagation::new(paths);
    let mut out = vec![0.0; 8000];
    for block in out.chunks_mut(960) {
        if !voice.mix_into(block, &pcm, false, 1.0, 48_000) {
            break;
        }
    }
    out.as_chunks::<2>().0.iter().map(|p| p[1]).collect()
}

#[test]
fn submerged_sound_arrives_sooner_and_the_surface_reverses_its_polarity() -> Result<(), String> {
    let mut water = Water::new();
    water.add_ocean(0.0, 40.0, vec![])?;
    let scene = AcousticScene::new(&[])?.with_water(&water, WidePos::ZERO, 0.0);
    for (height, first, echo, sign) in [(-7.4, 480, 679, -1.0), (7.4, 2071, 2929, 1.0)] {
        let paths = scene.trace(Vec3::new(14.8, height, 0.0), &listener(Vec3::Y * height))?;
        assert_eq!(paths.arrivals()[1].route, Route::WaterSurface);
        let out = impulse(&paths);
        assert!(out[..first].iter().all(|x| *x == 0.0));
        assert!((out[first] - 2027.027).abs() < 0.1);
        assert!(out[first + 1..echo].iter().all(|x| *x == 0.0));
        assert!(out[echo] * sign > 700.0);
    }
    Ok(())
}

fn magnitude(out: &[f32], hz: f64) -> f64 {
    let mut phase = 0.0_f64;
    let mut total = (0.0_f64, 0.0_f64);
    for x in out {
        total.0 += f64::from(*x) * phase.cos();
        total.1 += f64::from(*x) * phase.sin();
        phase += std::f64::consts::TAU * hz / 48_000.0;
    }
    total.0.hypot(total.1)
}

#[test]
fn an_interface_adds_both_flight_times_and_passes_more_bass_in_either_direction(
) -> Result<(), String> {
    let mut water = Water::new();
    water.add_ocean(0.0, 40.0, vec![])?;
    let scene = AcousticScene::new(&[])?.with_water(&water, WidePos::ZERO, 0.0);
    for (source, receiver, medium) in [(3.43, -14.8, Medium::Air), (-14.8, 3.43, Medium::Water)] {
        let paths = scene.trace(Vec3::Y * source, &listener(Vec3::Y * receiver))?;
        assert_eq!(paths.source_medium, medium);
        assert_ne!(paths.listener_medium, medium);
        let direct = paths.arrivals()[0];
        assert!((direct.water_meters - 14.8).abs() < 0.001);
        let out = impulse(&paths);
        assert!(out[..960].iter().all(|x| *x == 0.0));
        assert!(out[960] > 4.0);
        let bass = magnitude(&out, 125.0);
        let treble = magnitude(&out, 8000.0);
        assert!(bass > 38.0 && bass < 40.0 && treble < bass / 7.0);
        for hz in [125.0, 1000.0, 8000.0] {
            let expected =
                f64::from(direct.gain_at(hz, 48_000)) * 30_000.0 * std::f64::consts::FRAC_1_SQRT_2;
            assert!((magnitude(&out, f64::from(hz)) - expected).abs() < 0.01);
        }
    }
    Ok(())
}

#[test]
fn local_river_lake_bed_and_bridge_use_the_physics_origin() -> Result<(), String> {
    let mut world = World::new(Vec3::ZERO);
    world.shift_origin(WidePos::new(24_000.0, 100.0, -18_000.0));
    world.water.add_ocean(105.0, 50.0, vec![])?;
    let river = |x, y| RiverPoint {
        center: WidePos::new(x, y, -18_000.0),
        depth: 3.0,
        width: 4.0,
        speed: 1.0,
    };
    world
        .water
        .add_river(vec![river(23_990.0, 102.0), river(24_010.0, 100.0)])?;
    world.water.add_lake(
        vec![
            [23_999.0, -18_001.0],
            [24_001.0, -18_001.0],
            [24_001.0, -17_999.0],
            [23_999.0, -17_999.0],
        ],
        100.5,
        2.0,
    )?;
    let scene = AcousticScene::new(&[])?.with_world(&world);
    let at = |x, y, z| scene.medium_at(Vec3::new(x, y, z));
    assert_eq!(at(-5.0, 1.0, 0.0), Medium::Water);
    assert_eq!(at(5.0, 1.0, 0.0), Medium::Air);
    assert_eq!(at(-5.0, 4.0, 0.0), Medium::Air);
    assert_eq!(at(-5.0, -2.0, 0.0), Medium::Air);
    assert_eq!(at(0.0, 0.6, 0.0), Medium::Air);
    assert_eq!(at(0.0, 0.4, 0.0), Medium::Water);
    assert_eq!(at(0.0, 4.0, 3.0), Medium::Water);
    let path = scene.trace(
        Vec3::new(-5.0, 4.5, 0.0),
        &listener(Vec3::new(-5.0, -2.5, 0.0)),
    )?;
    assert!((path.arrivals()[0].water_meters - 3.0).abs() < 0.001);
    Ok(())
}

#[test]
fn a_wave_crosses_the_listener_without_restarting_a_loop_or_clicking() -> Result<(), String> {
    let mut world = World::new(Vec3::ZERO);
    world.water.add_ocean(
        0.0,
        10.0,
        vec![GerstnerWave {
            direction: [1.0, 0.0],
            amplitude: 0.32,
            wavelength: 4.0,
            speed: 2.0,
            steepness: 0.0,
        }],
    )?;
    let pcm = Pcm {
        channels: 1,
        sample_rate: 48_000,
        samples: vec![6000],
    };
    let mut voice = None;
    let mut last = 0.0;
    let mut max_step = 0.0_f32;
    let mut levels = [0.0; 2];
    for i in 0..=120 {
        world.water_seconds = f64::from(i) / 60.0;
        let scene = AcousticScene::new(&[])?.with_world(&world);
        let paths = scene.trace(Vec3::Y * 2.0, &listener(Vec3::ZERO))?;
        let state = voice.get_or_insert_with(|| Propagation::new(&paths));
        state.update(&paths);
        let mut block = [0.0; 1600];
        assert!(state.mix_into(&mut block, &pcm, true, 1.0, 48_000));
        for pair in block.as_chunks::<2>().0 {
            if i > 1 {
                max_step = max_step.max((pair[0] - last).abs());
            }
            last = pair[0];
        }
        if i == 30 || i == 90 {
            levels[usize::from(paths.listener_medium == Medium::Water)] = last;
        }
    }
    assert!(
        levels[0] > 3000.0 && levels[1] > 50.0 && levels[1] < 100.0,
        "{levels:?}"
    );
    assert!(max_step < 45.0, "largest adjacent sample step {max_step}");
    Ok(())
}

#[test]
fn a_dry_local_override_interrupts_the_submerged_surface_echo() -> Result<(), String> {
    let mut water = Water::new();
    water.add_ocean(0.0, 10.0, vec![])?;
    let receiver = listener(Vec3::new(16.0, -2.0, 0.0));
    let trace = |water: &Water| {
        AcousticScene::new(&[])?
            .with_water(water, WidePos::ZERO, 0.0)
            .trace(-Vec3::Y * 2.0, &receiver)
    };
    assert_eq!(trace(&water)?.arrivals().len(), 2);
    water.add_lake(
        vec![[2.0, -2.0], [6.0, -2.0], [6.0, 2.0], [2.0, 2.0]],
        -4.0,
        3.0,
    )?;
    let interrupted = trace(&water)?;
    assert!((interrupted.arrivals()[0].water_meters - 12.0).abs() < 0.01);
    assert_eq!(interrupted.arrivals().len(), 1);
    Ok(())
}

#[test]
fn a_dry_path_just_above_wave_crests_keeps_its_direct_level() -> Result<(), String> {
    let mut water = Water::new();
    water.add_ocean(
        0.0,
        10.0,
        vec![GerstnerWave {
            direction: [1.0, 0.0],
            amplitude: 0.12,
            wavelength: 2.0,
            speed: 1.0,
            steepness: 0.0,
        }],
    )?;
    let scene = AcousticScene::new(&[])?.with_water(&water, WidePos::ZERO, 0.0);
    let paths = scene.trace(
        Vec3::new(-0.5, 0.13, 0.0),
        &listener(Vec3::new(7.5, 0.13, 0.0)),
    )?;
    let p = paths.arrivals()[0];
    assert!(p.water_meters < 0.001);
    assert!(
        (p.gain_at(8000.0, 48_000) - 0.125).abs() < 0.001,
        "dry path {p:?}"
    );
    Ok(())
}
