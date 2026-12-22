#![cfg_attr(
    test,
    expect(clippy::panic, reason = "a test aborts when the stream fails to start")
)]

//! Held device, command ring, and the quantum callback.

use std::time::{Duration, Instant};

use genos_audio::{
    allocating_mix_entries, mix, start_with, Barrier, Bus, Command, FakeDevice, Listener, Source,
    Vec3,
};
use genos_load::{hex, sha256, Pcm};

const TAPE: &[u8] = include_bytes!("golden/tape.pcm");

static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock_test() -> std::sync::MutexGuard<'static, ()> {
    match TEST_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[test]
fn the_callback_writes_the_mix_and_does_not_call_mix() {
    let _guard = lock_test();
    let pcm = tape();
    let (device, capture) = FakeDevice::new(64, 64);
    capture.hold();
    let before = allocating_mix_entries();
    let stream = match start_with(device, vec![pcm.clone()], &[wall()]) {
        Ok(stream) => stream,
        Err(err) => panic!("stream did not start: {err}"),
    };
    assert!(wait_parked(&capture));
    stream.set_listener(listener());
    assert!(stream.push(play_command()));
    capture.release(1);
    assert!(wait_until(&capture, 128));
    assert_eq!(allocating_mix_entries(), before);
    let stats = stream.stats();
    assert_eq!(stats.device_period_frames, 64);
    stream.stop();
    let offline = mix(
        std::slice::from_ref(&scene(&pcm)),
        &listener(),
        &[wall()],
        48_000,
        64,
    );
    assert_eq!(&capture.samples()[..128], &offline[..128]);
    let mut bytes = Vec::with_capacity(offline.len() * 2);
    for sample in &offline {
        bytes.extend(sample.to_le_bytes());
    }
    let expected = include_str!("golden/positional.sha256").trim();
    assert_eq!(hex(&sha256(&bytes)), expected);
}

#[test]
fn a_full_ring_drops_the_newest_command_and_the_listener_still_updates() {
    let _guard = lock_test();
    let pcm = tape();
    let (device, capture) = FakeDevice::new(64, 256);
    capture.hold();
    let stream = match start_with(device, vec![pcm.clone()], &[]) {
        Ok(stream) => stream,
        Err(err) => panic!("stream did not start: {err}"),
    };
    assert!(wait_parked(&capture));
    assert!(stream.push(play_command()));
    let ear = Listener {
        position: Vec3::new(4.0, 1.0, 2.0),
        facing: Vec3::new(1.0, 0.0, 0.0),
        velocity: Vec3::ZERO,
    };
    stream.set_listener(ear);
    let mut dropped = false;
    for _ in 0..400 {
        if !stream.push(Command::Stop { voice: 1 }) {
            dropped = true;
            break;
        }
    }
    assert!(dropped);
    assert!(stream.stats().audio_command_drop >= 1);
    capture.release(1);
    assert!(wait_until(&capture, 128));
    stream.stop();
    let offline = mix(std::slice::from_ref(&scene(&pcm)), &ear, &[], 48_000, 64);
    assert_eq!(&capture.samples()[..128], &offline[..128]);
}

#[test]
fn a_rejected_write_counts_a_device_xrun() {
    let _guard = lock_test();
    let pcm = tape();
    let (mut device, _capture) = FakeDevice::new(32, 32);
    device.fail_next(1);
    let stream = match start_with(device, vec![pcm], &[]) {
        Ok(stream) => stream,
        Err(err) => panic!("stream did not start: {err}"),
    };
    let started = Instant::now();
    while stream.stats().device_xrun == 0 && started.elapsed() < Duration::from_secs(2) {
        std::thread::yield_now();
    }
    let stats = stream.stats();
    stream.stop();
    assert!(stats.device_xrun >= 1);
    assert_eq!(stats.device_period_frames, 32);
}

fn wait_parked(capture: &genos_audio::FakeCapture) -> bool {
    let started = Instant::now();
    while capture.parked() == 0 && started.elapsed() < Duration::from_secs(2) {
        std::thread::yield_now();
    }
    capture.parked() > 0
}

fn wait_until(capture: &genos_audio::FakeCapture, samples: usize) -> bool {
    let started = Instant::now();
    while capture.filled() < samples && started.elapsed() < Duration::from_secs(2) {
        std::thread::yield_now();
    }
    capture.filled() >= samples
}

fn tape() -> Pcm {
    let mut samples = Vec::with_capacity(TAPE.len() / 2);
    for pair in TAPE.as_chunks::<2>().0 {
        samples.push(i16::from_le_bytes(*pair));
    }
    Pcm {
        sample_rate: 48_000,
        channels: 1,
        samples,
    }
}

fn play_command() -> Command {
    Command::Play {
        voice: 0,
        clip: 0,
        positional: true,
        bus: Bus::for_positional(true),
        looping: true,
        gain: 1.0,
        position: Vec3::new(-1.5, 1.2, -4.0),
        velocity: Vec3::new(3.0, 0.0, 12.0),
    }
}

fn scene(pcm: &Pcm) -> Source<'_> {
    Source {
        pcm,
        position: Vec3::new(-1.5, 1.2, -4.0),
        velocity: Vec3::new(3.0, 0.0, 12.0),
        looping: true,
        positional: true,
        bus: Bus::for_positional(true),
        transmission: None,
    }
}

fn listener() -> Listener {
    Listener {
        position: Vec3::new(0.0, 1.7, 0.0),
        facing: Vec3::new(0.0, 0.0, -1.0),
        velocity: Vec3::new(0.0, 0.0, -2.0),
    }
}

fn wall() -> Barrier {
    Barrier {
        min: Vec3::new(-0.8, 0.0, -2.2),
        max: Vec3::new(0.8, 3.0, -2.0),
        absorption: 1.5,
    }
}

#[test]
fn a_delayed_one_shot_survives_period_boundaries_and_obeys_world_gain() -> Result<(), String> {
    use genos_audio::{AcousticScene, BusGain, Surface};
    let _guard = lock_test();
    let pcm = Pcm {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![24_000],
    };
    let (device, capture) = FakeDevice::new(64, 1024);
    capture.hold();
    let stream = start_with(device, vec![pcm], &[])?;
    assert!(wait_parked(&capture));
    let reflector = Surface {
        id: 1,
        barrier: Barrier {
            min: Vec3::new(-2.0, 0.0, -1.0),
            max: Vec3::new(-1.0, 3.0, 1.0),
            absorption: 2.0,
        },
        reflection: 0.5,
        cutoff_hz: 550.0,
        reflection_hz: 0.0,
    };
    let paths = AcousticScene::new(&[reflector])?.trace(Vec3::new(2.0, 1.7, 0.0), &listener())?;
    assert!(stream.push(Command::PlayPropagated {
        voice: 0,
        clip: 0,
        looping: false,
        gain: 0.5,
        paths
    }));
    capture.release(6);
    assert!(wait_until(&capture, 768));
    assert!(stream.push(Command::SetPaths { voice: 0, paths }));
    assert!(stream.push(Command::SetBusGain {
        bus: Bus::World,
        gain: BusGain::new(0.5)
    }));
    capture.release(10);
    assert!(wait_until(&capture, 2048));
    stream.stop();
    let nonzero: Vec<_> = capture
        .samples()
        .iter()
        .enumerate()
        .filter(|(_, sample)| **sample != 0)
        .collect();
    assert_eq!(nonzero, [(561, &6000), (1120, &750)]);
    Ok(())
}

#[test]
fn stereo_peak_limit_controls_the_sum_and_recovers_across_periods() -> Result<(), String> {
    let _guard = lock_test();
    let mut samples = [2_000, -1_000].repeat(4_096);
    samples[126..128].copy_from_slice(&[12_000, -24_000]);
    let pcm = Pcm {
        sample_rate: 48_000,
        channels: 2,
        samples,
    };
    let (device, capture) = FakeDevice::new(64, 4_160);
    capture.hold();
    let stream = start_with(device, vec![pcm], &[])?;
    assert!(wait_parked(&capture));
    stream.set_peak_limit(0.5);
    let voices = [0, 1].map(|voice| Command::Play {
        voice,
        clip: 0,
        bus: Bus::World,
        positional: false,
        looping: true,
        gain: 1.0,
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
    });
    assert!(stream.push_batch(&voices));
    capture.release(64);
    assert!(wait_until(&capture, 8_192));
    stream.set_peak_limit(0.0);
    capture.release(1);
    assert!(wait_until(&capture, 8_320));
    stream.stop();
    let out = capture.samples();
    assert_eq!(&out[124..128], &[4_000, -2_000, 8_192, -16_384]);
    assert!((1_360..1_380).contains(&out[128]));
    assert!((2_000..3_900).contains(&out[3_840]));
    assert_eq!(&out[8_190..8_192], &[4_000, -2_000]);
    assert_eq!(&out[8_318..8_320], &[24_000, i16::MIN]);
    Ok(())
}

#[test]
fn a_rejected_batch_leaves_the_last_slot_free_and_plays_no_layers() -> Result<(), String> {
    let _guard = lock_test();
    let (device, capture) = FakeDevice::new(64, 64);
    capture.hold();
    let stream = start_with(device, vec![tape()], &[])?;
    assert!(wait_parked(&capture));
    for _ in 0..255 {
        assert!(stream.push(Command::Stop { voice: 1 }));
    }
    assert!(!stream.push_batch(&[play_command(), play_command()]));
    assert_eq!(stream.stats().audio_command_drop, 2);
    assert!(stream.push(Command::Stop { voice: 1 }));
    capture.release(1);
    assert!(wait_until(&capture, 128));
    stream.stop();
    assert_eq!(&capture.samples()[..128], &[0; 128]);
    Ok(())
}
