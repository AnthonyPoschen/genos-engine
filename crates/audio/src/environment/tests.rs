use super::{bank, Canopy, Drive, EnginePhase, Environment, Levels, Motorboat, Shore, Soundscape};
use crate::{FakeCapture, FakeDevice, Listener, SpatialFrame, Vec3};
use genos_physics::{water::Water, WidePos};
use std::time::{Duration, Instant};

struct Test {
    sound: Soundscape,
    device: FakeCapture,
    tick: u16,
}

impl Test {
    fn new() -> Result<Self, String> {
        let (device, capture) = FakeDevice::new(800, 48_000);
        capture.hold();
        let sound = Soundscape::new(bank::fixture(device)?);
        Ok(Self {
            sound,
            device: capture,
            tick: 0,
        })
    }

    fn step(&mut self, generation: u64, dt: f32, env: Environment) -> Result<Levels, String> {
        let listener = Listener {
            position: Vec3::ZERO,
            facing: -Vec3::Z,
            velocity: Vec3::ZERO,
        };
        self.sound
            .update(generation, dt, SpatialFrame::new(listener, [], vec![]), env)
            .map_err(|e| e.to_string())?;
        self.tick += 1;
        let start = Instant::now();
        while self.sound.audio().stats().published != u64::from(self.tick) {
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::yield_now();
        }
        self.device.release(1);
        while self.device.filled() != usize::from(self.tick) * 1600 {
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::yield_now();
        }
        Ok(self.sound.levels())
    }

    fn drive(&mut self, car: Drive, dt: f32) -> Result<Levels, String> {
        self.step(
            0,
            dt,
            Environment {
                drive: Some(car),
                ..Environment::default()
            },
        )
    }
}

fn car() -> Drive {
    Drive {
        engine: -Vec3::Z,
        forward: -Vec3::Z,
        wind: Vec3::ZERO,
        cab: true,
        speed_mps: 0.0,
        throttle: 0.0,
        rpm: None,
        phase: EnginePhase::default(),
    }
}

#[test]
fn starting_switching_views_and_shifting_do_not_retrigger_the_starter() -> Result<(), String> {
    let mut test = Test::new()?;
    let mut car = car();
    test.sound = test.sound.with_preheat(7.7);
    assert_eq!(test.drive(car, 0.0)?.starts, 1);
    assert!(test.drive(car, 7.69)?.rpm.abs() < 0.01);
    assert!(test.drive(car, 0.2)?.rpm.abs() < 0.01);
    assert!(test.drive(car, 0.3)?.rpm > 620.0);
    car.cab = false;
    assert!((test.drive(car, 3.0)?.rpm - 620.0).abs() < 1.0);
    car.throttle = 1.0;
    car.speed_mps = 1.7;
    assert!((1360.0..1490.0).contains(&test.drive(car, 1.5)?.rpm));
    car.rpm = Some(2400.0);
    assert!(test.drive(car, 0.5)?.rpm > 2390.0);
    car.rpm = Some(1450.0);
    let after = test.drive(car, 0.5)?;
    assert!((after.rpm - 1450.0).abs() < 2.0);
    assert_eq!(after.starts, 1);
    test.step(0, 0.1, Environment::default())?;
    assert_eq!(test.drive(self::car(), 0.01)?.starts, 2);
    assert_eq!(test.step(1, 0.0, Environment::default())?.starts, 0);
    Ok(())
}

#[test]
fn a_listener_can_arrive_after_startup_or_hear_a_cancelled_start() -> Result<(), String> {
    let mut test = Test::new()?;
    let mut truck = car();
    truck.cab = false;
    truck.phase = EnginePhase::Running;
    let idle = test.drive(truck, 0.01)?;
    assert_eq!(idle.starts, 0);
    assert!((idle.rpm - 620.0).abs() < 1.0);

    test.step(0, 0.1, Environment::default())?;
    truck.phase = EnginePhase::Cranking;
    test.drive(truck, 0.1)?;
    let turning = test.drive(truck, 3.0)?;
    assert_eq!(turning.starts, 1);
    assert!(turning.rpm.abs() < 0.01);
    test.step(0, 0.1, Environment::default())?;
    assert_eq!(test.drive(truck, 0.1)?.starts, 2);
    truck.phase = EnginePhase::Running;
    let running = test.drive(truck, 0.1)?;
    assert_eq!(running.starts, 2);
    assert!(running.rpm > 600.0);
    Ok(())
}

#[test]
fn only_air_hitting_the_front_of_the_cab_reaches_the_wind_bucket() -> Result<(), String> {
    let mut test = Test::new()?;
    for bucket in test.sound.audio().buckets() {
        bucket.volume().mute(bucket.name() != "wind");
    }
    let mut car = car();
    car.speed_mps = 21.0;
    car.wind = -Vec3::Z * 18.0;
    assert!(test.drive(car, 0.02)?.wind.abs() < 0.001);
    car.wind = Vec3::Z * 10.0;
    assert!(test.drive(car, 0.02)?.wind > 0.6);
    test.sound.audio().master().mute(true);
    test.drive(car, 0.02)?;
    test.sound.audio().master().mute(false);
    car.cab = false;
    assert!(test.drive(car, 0.02)?.wind.abs() < 0.001);
    test.drive(car, 0.02)?;
    drop(test.sound);
    let sample = |tick: usize| test.device.samples()[tick * 1600 + 1400];
    assert_eq!(sample(0), 0);
    assert!(sample(1) > 4000);
    assert_eq!(sample(2), 0);
    assert_eq!(sample(4), 0);
    Ok(())
}

#[test]
fn the_gust_follows_the_crown_and_a_steady_bend_cannot_retrigger_each_tick() -> Result<(), String> {
    let mut test = Test::new()?;
    let mut tree = Canopy {
        position: -Vec3::Z,
        wind_mps: 2.0,
        bend: 0.1,
    };
    let mut sample = |tree| {
        test.step(
            0,
            0.5,
            Environment {
                tree: Some(tree),
                ..Environment::default()
            },
        )
    };
    assert!(sample(tree)?.leaves.abs() < 0.001);
    tree.wind_mps = 15.0;
    let gust = sample(tree)?;
    assert!(gust.leaves > 0.7);
    tree.position = -Vec3::Z * 10.0;
    for _ in 0..5 {
        assert_eq!(sample(tree)?.creaks, 1);
    }
    drop(test.sound);
    let pcm = test.device.samples();
    assert!(pcm[3000] > 4 * pcm[11000]);
    Ok(())
}

#[test]
fn current_and_contact_control_wash_independently_of_throttle() -> Result<(), String> {
    let mut test = Test::new()?;
    let mut boat = Motorboat {
        engine: -Vec3::Z,
        propeller: -Vec3::Y,
        bow: Vec3::X,
        throttle: -1.0,
        wet: true,
        through_water_mps: 0.0,
        impact_mps: 0.0,
    };
    let mut sample = |boat| {
        test.step(
            0,
            0.5,
            Environment {
                boat: Some(boat),
                ..Environment::default()
            },
        )
    };
    let idle = sample(boat)?;
    assert!(idle.wash.abs() < 0.001 && idle.propeller > 0.6);
    boat.throttle = 0.0;
    boat.through_water_mps = 4.0;
    assert!(sample(boat)?.wash > 0.65);
    boat.wet = false;
    let dry = sample(boat)?;
    assert!(dry.propeller.abs() + dry.wash.abs() < 0.001);
    Ok(())
}

#[test]
fn a_bank_can_be_audible_but_a_buried_or_distant_listener_gets_no_waves() -> Result<(), String> {
    let mut lake = Water::new();
    lake.add_lake(
        vec![[100.0, 0.0], [120.0, 0.0], [120.0, 30.0], [100.0, 30.0]],
        10.0,
        4.0,
    )?;
    let origin = WidePos::new(99.0, 10.0, 10.0);
    let bank = Shore::near(&lake, origin, 0.0, Vec3::Y).ok_or("silent bank")?;
    assert!((bank.position.x - 2.0).abs() < 0.01 && (bank.position.y - 0.16).abs() < 0.01);
    assert!(Shore::near(&lake, origin, 0.0, Vec3::new(4.0, -4.1, 0.0)).is_none());
    assert!(Shore::near(&lake, origin, 0.0, -Vec3::X * 15.0).is_none());
    Ok(())
}

#[test]
fn a_gearbox_can_sweep_all_three_layers_and_return_to_idle() -> Result<(), String> {
    let mut test = Test::new()?;
    let mut vehicle = car();
    for rpm in [620.0, 920.0, 1380.0, 620.0] {
        vehicle.rpm = Some(rpm);
        let levels = test.drive(vehicle, 1.0)?;
        assert_eq!(levels.starts, 0);
    }
    drop(test.sound);
    let pcm = test.device.samples();
    let end = |i: usize| pcm[1600 * i + 1500];
    // With zero pedal, these are the three distinct fixture levels mixed
    // at the centre of the stereo field, after the 5 ms control ramp.
    assert!((5700..5900).contains(&end(0)));
    assert!((-4700..-4500).contains(&end(1)));
    assert!((1700..1900).contains(&end(2)));
    assert_eq!(end(0), end(3));
    Ok(())
}

#[test]
fn a_project_can_supply_only_engine_loops_in_any_order() -> Result<(), String> {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("genos-project-audio-{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let bank = dir.join("audio.json");
    let write = |path, bytes: &[u8]| fs::write(path, bytes).map_err(|e| e.to_string());
    // One 48 kHz mono sample, repeated indefinitely by the mixer.
    for (name, value) in [("a", 10_000_i16), ("b", -8000), ("c", 4000)] {
        let mut wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\x02\0\0\0".to_vec();
        wav.extend(value.to_le_bytes());
        write(dir.join(name), &wav)?;
    }
    let config = r#"{"clips":{"rev":"b","load":"c","idle":"a"},"rpm":[700,1100,1800],"correlation":[0.2,0.3]}"#;
    let extended = config.replace(
        r#""clips":"#,
        r#""optional_clips":{"future_motor":"unavailable.wav"},"clips":"#,
    );
    write(bank.clone(), extended.as_bytes())?;
    let (device, capture) = FakeDevice::new(800, 4800);
    capture.hold();
    let sound = Soundscape::open(device, &bank)?;
    let mut test = Test {
        sound,
        device: capture,
        tick: 0,
    };
    let mut vehicle = car();
    for rpm in [700., 1100., 1800.] {
        vehicle.rpm = Some(rpm);
        test.drive(vehicle, 1.)?;
    }
    drop(test.sound);
    let pcm = test.device.samples();
    assert!(pcm[1500] > 5000 && pcm[3100] < -4000 && (1600..2100).contains(&pcm[4700]));

    for (bad, reason) in [
        (config.replace("1100", "200"), "rpm"),
        (config.replace("0.2", "1.2"), "correlation"),
        (config.replace("rev", "wrong"), "wrong"),
        (config.replace("\"a\"", "\"../a\""), "relative path"),
        (config.replace("\"c\"", "\"lost.wav\""), "lost.wav"),
        (r#"{"clips":{"idle":"a"}}"#.into(), "together"),
    ] {
        write(bank.clone(), bad.as_bytes())?;
        let (device, _) = FakeDevice::new(800, 800);
        let error = Soundscape::open(device, &bank)
            .err()
            .ok_or("accepted bad project bank")?;
        assert!(error.contains(reason), "{error}");
    }
    fs::remove_dir_all(dir).map_err(|e| e.to_string())
}
