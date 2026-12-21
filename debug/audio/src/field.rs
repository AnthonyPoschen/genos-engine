//! Same sources, paths, mixer and quantization as live playback.
//! Step a held device one simulation tick at a time for matched solo tracks.

use crate::{boat::Boat, controls::wait, elapsed, output::number, summary};
use genos_audio::environment::{Canopy, Drive, Environment, Levels, Soundscape};
use genos_audio::{FakeDevice, Listener, SpatialFrame, Vec3};
use genos_json::{array, float, int, object, string, Value};
use genos_load::{hex, sha256};
use genos_physics_debug::DT;
use std::time::Instant;

fn ramp(t: f32, a: f32, b: f32) -> f32 {
    ((t - a) / (b - a)).clamp(0.0, 1.0)
}

fn inputs(scene: &str, t: f32, speeds: Option<[f32; 3]>) -> (SpatialFrame, Environment) {
    let mut env = Environment::default();
    let listener = Listener {
        position: Vec3::ZERO,
        facing: -Vec3::Z,
        velocity: Vec3::ZERO,
    };
    let frame = SpatialFrame::new(listener, [], vec![]);
    if scene == "grove" {
        let gust = ramp(t, 0.4, 3.0) - ramp(t, 6.0, 8.8);
        env.tree = Some(Canopy {
            position: Vec3::new(-1.6, 1.7, -1.0),
            wind_mps: 3.0 + 12.0 * gust,
            bend: 0.14 * gust,
        });
    } else {
        let mut car = Drive {
            engine: Vec3::new(0.15, -0.42, -1.3),
            forward: -Vec3::Z,
            speed_mps: 0.0,
            throttle: 0.0,
            wind: Vec3::ZERO,
            cab: true,
            rpm: None,
            phase: genos_audio::environment::EnginePhase::default(),
        };
        if let ("revs", Some([idle, rev, load])) = (scene, speeds) {
            // Feed the shaft speed explicitly. No other vehicle recordings,
            // wind, room or acceleration model enter this comparison.
            let light = ramp(t, 3.0, 4.0) - ramp(t, 10.5, 11.5);
            let climb = ramp(t, 6.0, 7.5) - ramp(t, 9.5, 10.5);
            car.cab = false;
            car.rpm = Some(idle + (rev - idle) * light + (load - rev) * climb);
            car.throttle = 0.35 * light + 0.6 * climb;
            env.drive = Some(car);
        } else if scene == "drive" {
            let speed = ramp(t, 0.6, 7.0) - ramp(t, 10.0, 14.6);
            car.speed_mps = 2.0 + 30.0 * speed;
            car.throttle = ramp(t, 0.4, 0.9) - 0.56 * ramp(t, 7.0, 7.5) - 0.44 * ramp(t, 9.6, 10.0);
            car.wind = Vec3::Z * (2.5 * (3.5 * t).sin() * speed);
            env.drive = Some(car);
        } else {
            let run = t - if scene == "cold" { 7.1 } else { 0.0 };
            car.speed_mps = 1.7 * (ramp(run, 4.6, 6.4) - ramp(run, 7.3, 8.4));
            car.throttle = 0.94 * (ramp(run, 4.15, 4.9) - ramp(run, 7.1, 7.6));
            if run < 11.0 {
                env.drive = Some(car);
            }
        }
    }
    (frame, env)
}

fn snapshot(t: f32, l: Levels, env: Environment) -> Value {
    let f = |x: f32| float(f64::from(x));
    object([
        ("seconds", f(t)),
        ("starts", int(i64::from(l.starts))),
        ("rpm", f(l.rpm)),
        ("speed_mps", f(env.drive.map_or(0.0, |d| d.speed_mps))),
        ("airspeed_mps", f(l.airspeed_mps)),
        ("wind", f(l.wind)),
        ("leaves", f(l.leaves)),
        ("creaks", int(i64::from(l.creaks))),
        ("waves", f(l.waves)),
        ("river", f(l.river)),
        ("outboard_power", f(l.power)),
        ("wash", f(l.wash)),
        ("propeller", f(l.propeller)),
        (
            "through_water_mps",
            f(env.boat.map_or(0.0, |b| b.through_water_mps)),
        ),
        ("engine_x", f(env.boat.map_or(0.0, |b| b.engine.x))),
    ])
}

pub fn render(
    scene: &str,
    view: &str,
    solo: Option<&str>,
    bank: &std::path::Path,
) -> Result<(Vec<i16>, Value), String> {
    if scene == "revs" && solo.is_some_and(|name| name != "engine") {
        return Err("the revs scene contains only the engine bucket".into());
    }
    let ticks: u16 = match scene {
        "cold" => 21,
        "start" => 13,
        "revs" => 14,
        "drive" => 15,
        "grove" | "boat" => 10,
        _ => return Err("unknown scene".into()),
    } * 60;
    let mut boat = (scene == "boat").then(|| Boat::new("river")).transpose()?;
    let (device, capture) = FakeDevice::new(800, u32::from(ticks) * 800);
    capture.hold();
    let mut sound =
        Soundscape::open(device, bank)?.with_preheat(if scene == "cold" { 7.7 } else { 0.6 });
    if matches!(scene, "revs" | "start" | "cold" | "drive") && sound.reference_rpm().is_none() {
        return Err("this scene requires running engine clips in the audio bank".into());
    }
    if let Some(name) = solo {
        if sound.audio().bucket(name).is_none() {
            return Err(format!("unknown field bucket {name}"));
        }
        for b in sound.audio().buckets() {
            b.volume().mute(b.name() != name);
        }
    }
    let mut snapshots = Vec::new();
    let mut submit = Vec::new();
    let mut trace = Vec::new();
    for tick in 0..ticks {
        let t = f32::from(tick) * DT;
        let (frame, env) = if let Some(b) = &mut boat {
            b.passage(0.88 * (ramp(t, 1.25, 3.4) - ramp(t, 6.2, 7.8)), view)?
        } else {
            inputs(scene, t, sound.reference_rpm())
        };
        let start = Instant::now();
        sound.update(1, DT, frame, env).map_err(|e| e.to_string())?;
        submit.push(elapsed(start));
        wait(|| sound.audio().stats().published > u64::from(tick))?;
        trace.push(
            std::time::Duration::from_nanos(sound.audio().stats().last_trace_ns).as_secs_f64()
                * 1e6,
        );
        capture.release(1);
        wait(|| capture.filled() == (usize::from(tick) + 1) * 1600)?;
        if tick % 15 == 0 {
            snapshots.push(snapshot(t, sound.levels(), env));
        }
    }
    let stats = sound.audio().stats();
    if stats.rejected
        + stats.busy
        + stats.audio.audio_voice_drop
        + stats.audio.audio_command_drop
        + stats.audio.audio_pitch_history_misses
        != 0
    {
        return Err("lost a frame, voice, command or pitch history".into());
    }
    drop(sound);
    let mut samples = capture.samples().to_vec();
    // A hard cut at the end of a moving preview can sound like a mixer glitch.
    // Apply the same 20 ms tail to every solo, without normalizing any track.
    for (i, frame) in (0_i32..960).zip(samples.as_chunks_mut::<2>().0.iter_mut().rev()) {
        for sample in frame {
            *sample = i16::try_from(i32::from(*sample) * i / 960).unwrap_or_default();
        }
    }
    let bytes: Vec<_> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let peak = samples
        .iter()
        .map(|s| s.unsigned_abs())
        .max()
        .unwrap_or_default();
    let report = object([
        ("scene", string(scene)),
        ("audio_bank", string(bank.display().to_string())),
        ("solo", string(solo.unwrap_or("all"))),
        ("frames", number(samples.len() / 2)),
        ("peak_pcm", int(i64::from(peak))),
        (
            "full_scale",
            number(samples.iter().filter(|s| s.unsigned_abs() >= 32767).count()),
        ),
        ("sha256", string(hex(&sha256(&bytes)))),
        ("submit_us", summary(submit)),
        ("trace_us", summary(trace)),
        ("snapshots", array(snapshots)),
    ]);
    Ok((samples, report))
}
