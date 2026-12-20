//! Drive one real loop from a game system. Only the fake device is stepped by hand.

use std::time::{Duration, Instant};

use genos_audio::{start_audio, Bus, FakeDevice, Listener, PlaybackState, SpatialFrame, Vec3};
use genos_json::{array, float, int, object, string, Value};
use genos_load::{load_pcm, FileSource};

use crate::{output, RATE};

pub(super) fn wait(done: impl Fn() -> bool) -> Result<(), String> {
    let start = Instant::now();
    while !done() {
        if start.elapsed() > Duration::from_secs(3) {
            return Err("audio callback timed out".into());
        }
        std::thread::yield_now();
    }
    Ok(())
}

fn targets(tick: u16) -> (f32, f32) {
    let rise = (f32::from(tick.saturating_sub(150)) / 200.0).min(1.0);
    let fall = (f32::from(tick.saturating_sub(450)) / 100.0).min(1.0);
    (0.6 + 0.4 * rise - 0.3 * fall, 1.0 + 0.8 * rise - 0.9 * fall)
}

pub fn run(path: &str) -> Result<(Vec<i16>, Value), String> {
    let clip = load_pcm(&FileSource::new(path)).map_err(|e| e.to_string())?;
    let (device, capture) = FakeDevice::new(480, RATE * 8);
    capture.hold();
    let mut audio = start_audio(device, vec![clip], &[("vehicles", Bus::World)])?;
    let vehicles = audio.bucket("vehicles").ok_or("missing vehicles")?;
    let motor = vehicles
        .play_loop_at(0, -Vec3::Z)
        .map_err(|e| e.to_string())?;
    let listener = Listener {
        position: Vec3::ZERO,
        facing: -Vec3::Z,
        velocity: Vec3::ZERO,
    };
    audio
        .update(SpatialFrame::new(listener, [], vec![]))
        .map_err(|e| e.to_string())?;
    wait(|| audio.stats().published == 1)?;
    let mut checkpoints = vec![];
    for tick in 0..800_u16 {
        if tick < 750 {
            let (volume, pitch) = targets(tick);
            motor.set_mix(volume, pitch).map_err(|e| e.to_string())?;
        }
        match tick {
            550 => vehicles.volume().set(0.45).map_err(|e| e.to_string())?,
            600 => audio.master().mute(true),
            650 => {
                vehicles.volume().set(1.0).map_err(|e| e.to_string())?;
                audio.master().mute(false);
            }
            675 => audio.set_muffle(1.0),
            725 => audio.set_muffle(0.0),
            750 if !motor.stop() => return Err("motor stopped before requested".into()),
            _ => {}
        }
        capture.release(1);
        wait(|| capture.filled() == (usize::from(tick) + 1) * 960)?;
        if matches!(tick, 0 | 150 | 350 | 450 | 550 | 600 | 650 | 675 | 725 | 750) {
            let (volume, pitch) = motor.settings().unwrap_or_default();
            checkpoints.push(object([
                ("seconds", float(f64::from(tick) / 100.0)),
                ("state", string(format!("{:?}", motor.state()))),
                ("volume", float(f64::from(volume))),
                ("pitch", float(f64::from(pitch))),
                ("bucket", float(f64::from(vehicles.volume().level()))),
                ("muffle", float(f64::from(audio.stats().audio.muffle))),
                ("master_muted", Value::Bool(audio.master().muted())),
            ]));
        }
    }
    let stats = audio.stats();
    if motor.state() != PlaybackState::Finished || stats.audio.audio_pitch_history_misses != 0 {
        return Err("loop or pitch history failed".into());
    }
    drop(audio);
    let samples = capture.samples();
    let audible =
        |start: usize, end: usize| samples[start * 960..end * 960].iter().any(|s| *s != 0);
    if !audible(0, 150) || audible(601, 650) || !audible(651, 750) || audible(751, 800) {
        return Err("expected audible playback, mute, resume and stop".into());
    }
    let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    let report = object([
        ("scene", string("controls")),
        ("frames", output::number(samples.len() / 2)),
        ("peak_pcm", int(i64::from(peak))),
        ("plays", int(1)),
        ("checkpoints", array(checkpoints)),
    ]);
    Ok((samples.to_vec(), report))
}
