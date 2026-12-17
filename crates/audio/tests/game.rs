use std::error::Error;
use std::time::{Duration, Instant};

use genos_audio::{
    start_audio, AudioError, Bus, Command, FakeCapture, FakeDevice, GameAudio, Listener,
    PlaybackState, SpatialFrame, Vec3,
};
use genos_load::Pcm;

type Test = Result<(), Box<dyn Error>>;

fn clip(samples: Vec<i16>) -> Pcm {
    Pcm {
        channels: 1,
        sample_rate: 48_000,
        samples,
    }
}

fn frame() -> SpatialFrame {
    SpatialFrame::new(
        Listener {
            position: Vec3::ZERO,
            facing: -Vec3::Z,
            velocity: Vec3::ZERO,
        },
        [],
        vec![],
    )
}

fn until(done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(3), "audio stalled");
        std::thread::yield_now();
    }
}

fn tick(audio: &mut GameAudio) -> Test {
    let count = audio.stats().published;
    audio.update(frame())?;
    until(|| audio.stats().published == count + 1);
    Ok(())
}

fn period(capture: &FakeCapture) {
    let end = capture.filled() + 960;
    capture.release(1);
    until(|| capture.filled() == end);
}

#[test]
fn every_play_requires_a_registered_bucket() -> Test {
    for invalid in [
        vec![],
        vec![("  ", Bus::Music)],
        vec![("fx", Bus::World), (" fx ", Bus::Ui)],
    ] {
        assert!(start_audio(FakeDevice::new(480, 480).0, vec![], &invalid).is_err());
    }
    let (device, capture) = FakeDevice::new(480, 480);
    capture.hold();
    let mut audio = start_audio(device, vec![clip(vec![10])], &[("menu", Bus::Ui)])?;
    assert!(audio.bucket("unknown").is_none());
    let mut bypass = frame();
    bypass.commands.push(Command::Stop { voice: 0 });
    assert_eq!(audio.update(bypass), Err(AudioError::RawCommands));
    let bucket = audio.bucket("menu").ok_or("missing menu")?;
    assert!(matches!(bucket.play(1), Err(AudioError::UnknownClip)));
    assert!(matches!(
        bucket.play_at(0, Vec3::X),
        Err(AudioError::InvalidPosition)
    ));
    assert_eq!(audio.master().set(f32::NAN), Err(AudioError::InvalidVolume));
    let voices = (0..32)
        .map(|_| bucket.play(0))
        .collect::<Result<Vec<_>, _>>()?;
    assert!(matches!(bucket.play(0), Err(AudioError::NoFreeVoice)));
    assert!(voices[0].stop());
    let replacement = bucket.play(0)?;
    assert!(!voices[0].stop());
    assert_eq!(voices[0].set_volume(0.0), Err(AudioError::Finished));
    assert_eq!(replacement.state(), PlaybackState::Queued);
    tick(&mut audio)?;
    period(&capture);
    assert_eq!(replacement.state(), PlaybackState::Finished);
    drop(audio);
    assert!(matches!(bucket.play(0), Err(AudioError::Closed)));
    assert_eq!(&capture.samples()[..2], &[320, 320]);
    assert!(capture.samples()[2..].iter().all(|s| *s == 0));
    Ok(())
}

#[test]
fn shared_bucket_and_master_dials_multiply_all_voices_and_mute_without_stopping() -> Test {
    let (device, capture) = FakeDevice::new(480, 480 * 6);
    capture.hold();
    let mut audio = start_audio(
        device,
        vec![clip(vec![8000]), clip(vec![4000])],
        &[
            ("vehicles", Bus::World),
            ("radio", Bus::Music),
            ("menu", Bus::Ui),
        ],
    )?;
    let vehicles = audio.bucket("vehicles").ok_or("missing vehicles")?;
    let radio = audio.bucket("radio").ok_or("missing radio")?;
    let menu = audio.bucket("menu").ok_or("missing menu")?;
    let engine = vehicles.play_loop(0)?;
    let other = vehicles.clone();
    let second = std::thread::spawn(move || other.play_loop(0))
        .join()
        .map_err(|_| "producer panicked")??;
    let music = radio.play_loop(1)?;
    let click = menu.play(1)?;
    engine.set_volume(0.5)?;
    audio
        .bucket("vehicles")
        .ok_or("missing vehicles")?
        .volume()
        .set(0.5)?;
    audio.master().set(0.5)?;
    tick(&mut audio)?;
    period(&capture);
    assert_eq!(click.state(), PlaybackState::Finished);
    assert_eq!(second.state(), PlaybackState::Playing);
    assert_eq!(music.state(), PlaybackState::Playing);
    vehicles.volume().mute(true);
    period(&capture);
    audio.master().mute(true);
    period(&capture);
    assert!(engine.is_playing());
    vehicles.volume().mute(false);
    period(&capture);
    audio.master().mute(false);
    period(&capture);
    assert!(engine.stop());
    assert_eq!(engine.state(), PlaybackState::Stopping);
    period(&capture);
    assert_eq!(engine.state(), PlaybackState::Finished);
    assert!(second.looping());
    drop(audio);
    assert_eq!(second.state(), PlaybackState::Finished);
    let out = capture.samples();
    assert_eq!(out[0], 7000);
    assert_eq!(
        [out[959], out[1919], out[2879], out[3839], out[4799], out[5759]],
        [5000, 2000, 0, 0, 5000, 4000]
    );
    assert!(out
        .as_chunks::<2>()
        .0
        .windows(2)
        .skip(1)
        .all(|w| w[0][0].abs_diff(w[1][0]) <= 21));
    Ok(())
}

#[test]
fn a_spatial_loop_changes_pitch_and_position_without_restarting() -> Test {
    // 500 Hz triangle. The first delay of 140 frames puts the first edit mid-cycle.
    let cycle = (0..96_i16).map(|n| 500 * ((n - 48).abs() - 24)).collect();
    let (device, capture) = FakeDevice::new(480, 480 * 7);
    capture.hold();
    let mut audio = start_audio(device, vec![clip(cycle)], &[("vehicles", Bus::World)])?;
    let bucket = audio.bucket("vehicles").ok_or("missing vehicles")?;
    let motor = bucket.play_loop_at(0, Vec3::X)?;
    tick(&mut audio)?;
    period(&capture);
    assert_eq!(motor.state(), PlaybackState::Playing);
    assert_eq!(motor.set_pitch(0.0), Err(AudioError::InvalidPitch));
    assert_eq!(motor.set_volume(f32::NAN), Err(AudioError::InvalidVolume));
    assert_eq!(motor.settings(), Some((1.0, 1.0)));
    motor.set_mix(0.5, 2.0)?;
    period(&capture);
    period(&capture);
    motor.set_position(-Vec3::X)?;
    tick(&mut audio)?;
    period(&capture);
    period(&capture);
    assert!(motor.stop());
    period(&capture);
    let next = bucket.play_loop(0)?;
    assert!(!motor.stop());
    assert_eq!(motor.set_mix(0.0, 1.0), Err(AudioError::Finished));
    assert_eq!(next.settings(), Some((1.0, 1.0)));
    tick(&mut audio)?;
    period(&capture);
    drop(audio);
    let frames = capture.samples().as_chunks::<2>().0;
    assert!(frames[..140].iter().all(|p| *p == [0, 0]));
    assert_eq!(frames[140], [0, 12_000]);
    assert_eq!(frames[480], [0, -10_000]);
    assert!(frames[140..1440]
        .windows(2)
        .all(|w| w[0][1].abs_diff(w[1][1]) <= 600));
    let crossings = |p: &[[i16; 2]], side: usize| {
        p.windows(2)
            .filter(|w| w[0][side] <= 0 && w[1][side] > 0)
            .count()
    };
    assert_eq!(crossings(&frames[960..1440], 1), 10);
    assert_eq!(crossings(&frames[1920..2400], 0), 10);
    assert!(frames[1920..2400]
        .iter()
        .all(|p| p[0].unsigned_abs() <= 6000 && p[1].unsigned_abs() <= 1));
    assert!(frames[2640..2880].iter().all(|p| *p == [0, 0]));
    assert_eq!(frames[2880], [12_000, 12_000]);
    Ok(())
}

#[test]
fn a_bad_frame_keeps_the_play_for_retry_and_a_delayed_shot_finishes_once() -> Test {
    let (device, capture) = FakeDevice::new(480, 480 * 3);
    capture.hold();
    let mut audio = start_audio(device, vec![clip(vec![12_000])], &[("fx", Bus::World)])?;
    let shot = audio
        .bucket("fx")
        .ok_or("missing fx")?
        .play_at(0, Vec3::X * 3.43)?;
    let mut bad = frame();
    bad.listener.position.x = f32::NAN;
    audio.update(bad)?;
    until(|| audio.stats().rejected == 1);
    assert_eq!(shot.state(), PlaybackState::Queued);
    tick(&mut audio)?;
    period(&capture);
    assert_eq!(shot.state(), PlaybackState::Playing);
    tick(&mut audio)?;
    period(&capture);
    assert_eq!(shot.state(), PlaybackState::Finished);
    tick(&mut audio)?;
    period(&capture);
    drop(audio);
    assert!(capture.samples()[961] > 3000);
    assert_eq!(capture.samples().iter().filter(|x| **x != 0).count(), 1);
    Ok(())
}

#[test]
fn a_rejected_batch_can_be_cancelled_without_another_tick() -> Test {
    let (device, capture) = FakeDevice::new(480, 480);
    capture.hold();
    let mut audio = start_audio(device, vec![clip(vec![10])], &[("ui", Bus::Ui)])?;
    let ui = audio.bucket("ui").ok_or("missing UI")?;
    let handles = (0..32).map(|_| ui.play(0)).collect::<Result<Vec<_>, _>>()?;
    let mut bad = frame();
    bad.listener.facing.x = f32::NAN;
    audio.update(bad)?;
    until(|| audio.stats().rejected == 1);
    for handle in handles {
        assert!(handle.stop());
        assert_eq!(handle.state(), PlaybackState::Finished);
    }
    assert!(ui.play(0).is_ok());
    Ok(())
}

#[test]
fn a_play_cannot_attach_to_a_previous_listener_tick() -> Test {
    let (device, capture) = FakeDevice::new(480, 480);
    capture.hold();
    let mut audio = start_audio(device, vec![clip(vec![8000])], &[("fx", Bus::World)])?;
    audio.update(frame())?;
    let hit = audio
        .bucket("fx")
        .ok_or("missing fx")?
        .play_at(0, Vec3::X)?;
    until(|| audio.stats().published == 1);
    let mut moved = frame();
    moved.listener.position = Vec3::X * 2.0;
    audio.update(moved)?;
    until(|| audio.stats().published == 2);
    period(&capture);
    assert_eq!(hit.state(), PlaybackState::Finished);
    drop(audio);
    assert_eq!(&capture.samples()[280..282], &[8000, 0]);
    Ok(())
}

#[test]
fn a_simulation_tick_carries_the_same_water_column_and_reset_cancels_old_sounds() -> Test {
    use genos_physics::{
        water::{RiverPoint, Water},
        WidePos,
    };
    use std::sync::Arc;

    let mut water = Water::new();
    let origin = WidePos::new(50_000.0, 20.0, 90.0);
    let station = |x| RiverPoint {
        center: WidePos::new(x, 21.0, 90.0),
        width: 12.0,
        depth: 5.0,
        speed: 2.0,
    };
    water.add_river(vec![station(49_990.0), station(50_010.0)])?;
    let water = Arc::new(water);
    let (device, capture) = FakeDevice::new(480, 480 * 3);
    capture.hold();
    let mut audio = start_audio(device, vec![clip(vec![8000])], &[("water", Bus::World)])?;
    let bucket = audio.bucket("water").ok_or("missing bucket")?;
    audio.master().set(0.5)?;
    audio.begin_tick(3, 15)?;
    let propeller = bucket.play_loop_at(0, Vec3::X)?;
    audio.update(frame().with_water(Arc::clone(&water), origin, 0.25))?;
    until(|| audio.stats().published == 1);
    let stamp = audio.last_tick().ok_or("missing tick")?;
    assert_eq!((stamp.generation, stamp.tick), (3, 15));
    let sample = stamp.listener_water.ok_or("missing water column")?;
    assert_eq!(Some(sample), water.sample(origin, 0.25));
    assert!((sample.velocity.x - 2.0).abs() < 0.01);
    assert!((sample.immersion - 1.0).abs() < 0.01);
    assert_eq!(audio.update(frame()), Err(AudioError::StaleTick));
    period(&capture);
    assert!(propeller.is_playing());
    let pending = bucket.play(0)?;
    audio.begin_tick(4, 0)?;
    assert_eq!(audio.begin_tick(3, 99), Err(AudioError::StaleTick));
    assert!(audio.last_tick().is_none());
    assert_eq!(pending.state(), PlaybackState::Finished);
    assert_eq!(propeller.state(), PlaybackState::Stopping);
    tick(&mut audio)?;
    period(&capture);
    assert_eq!(propeller.state(), PlaybackState::Finished);
    audio.begin_tick(4, 1)?;
    let splash = bucket.play(0)?;
    tick(&mut audio)?;
    period(&capture);
    assert_eq!(splash.state(), PlaybackState::Finished);
    drop(audio);
    assert_eq!(capture.samples()[65], 4000);
    assert!(capture.samples()[1440..1920].iter().all(|s| *s == 0));
    assert_eq!(capture.samples()[1920], 4000);
    Ok(())
}

#[test]
fn a_busy_game_tick_defers_each_splash_once_without_reissuing_plays() -> Test {
    let (device, capture) = FakeDevice::new(480, 960);
    capture.hold();
    let mut audio = start_audio(
        device,
        vec![clip(vec![100]), clip(vec![1250])],
        &[("water", Bus::World)],
    )?;
    let bucket = audio.bucket("water").ok_or("missing water")?;
    let loops = (0..30)
        .map(|_| bucket.play_loop_at(0, Vec3::X))
        .collect::<Result<Vec<_>, _>>()?;
    for n in 1..=3 {
        audio.begin_tick(1, n)?;
        tick(&mut audio)?;
    }
    audio.begin_tick(1, 4)?;
    let first = bucket.play(1)?;
    let second = bucket.play(1)?;
    assert_eq!(audio.update(frame()), Err(AudioError::Busy));
    assert_eq!(first.state(), PlaybackState::Queued);
    assert_eq!(second.state(), PlaybackState::Queued);
    period(&capture);
    assert!(loops.iter().all(genos_audio::VoiceHandle::is_playing));
    audio.begin_tick(1, 5)?;
    tick(&mut audio)?;
    period(&capture);
    assert_eq!(first.state(), PlaybackState::Finished);
    assert_eq!(second.state(), PlaybackState::Finished);
    assert_eq!(audio.stats().audio.audio_command_drop, 0);
    drop(audio);
    let mut left = capture
        .samples()
        .as_chunks::<2>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, p)| p[0] != 0);
    assert_eq!(left.next().map(|(n, p)| (n, p[0])), Some((480, 2500)));
    assert!(left.next().is_none());
    Ok(())
}
