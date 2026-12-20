//! Buses. Unity gains match the pre-bus mix. A silent music bus leaves the world source.

#![cfg_attr(
    test,
    expect(clippy::panic, reason = "a test aborts when the stream fails to start")
)]

use std::sync::Mutex;
use std::time::{Duration, Instant};

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn lock_test() -> std::sync::MutexGuard<'static, ()> {
    match TEST_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

use genos_audio::{
    allocating_mix_entries, apply_reverb, mix, mix_bus_into, mix_buses, start_with, Barrier, Bus,
    BusGain, BusGains, Command, FakeDevice, Listener, NullDevice, Quality, Reverb, Source, Vec3,
    Zone,
};
use genos_load::{hex, sha256, Pcm};

const TAPE: &[u8] = include_bytes!("golden/tape.pcm");

#[test]
fn analytic_levels_follow_the_bus_gains() {
    let _guard = lock_test();
    let world_pcm = constant(2_000);
    let music_pcm = constant(1_000);
    let click_pcm = constant(4_000);
    let world = steady(&world_pcm, Bus::World);
    let music = steady(&music_pcm, Bus::Music);
    let click = steady(&click_pcm, Bus::Ui);
    let ear = ear();
    let sources = [world, music, click];

    let silent_music = mix_buses(
        &sources,
        &ear,
        &[],
        48_000,
        16,
        BusGains::UNITY.set(Bus::Music, BusGain::SILENT),
    );
    assert!(
        silent_music.iter().all(|sample| *sample == 6_000),
        "music silence leaves world 2000 plus ui 4000"
    );

    let half_music = mix_buses(
        &sources,
        &ear,
        &[],
        48_000,
        16,
        BusGains::UNITY.set(Bus::Music, BusGain::new(0.5)),
    );
    assert!(
        half_music.iter().all(|sample| *sample == 6_500),
        "half music is 500 on top of 6000"
    );

    let silent_world = mix_buses(
        &sources,
        &ear,
        &[],
        48_000,
        16,
        BusGains::UNITY.set(Bus::World, BusGain::SILENT),
    );
    assert!(silent_world.iter().all(|sample| *sample == 5_000));

    let unity = mix_buses(&sources, &ear, &[], 48_000, 16, BusGains::UNITY);
    let plain = mix(&sources, &ear, &[], 48_000, 16);
    assert_eq!(unity, plain);
    assert!(unity.iter().all(|sample| *sample == 7_000));
}

#[test]
fn music_silence_leaves_the_positional_source_and_matches_the_stored_hash() {
    let _guard = lock_test();
    let pcm = tape();
    let music = Pcm {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![8_000; 128],
    };
    let world = scene(&pcm);
    let song = Source {
        pcm: &music,
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
        looping: true,
        positional: false,
        bus: Bus::Music,
        transmission: None,
    };
    let silent = BusGains::UNITY.set(Bus::Music, BusGain::SILENT);
    let mixed = mix_buses(&[world, song], &listener(), &[wall()], 48_000, 64, silent);
    let positional = mix(
        std::slice::from_ref(&scene(&pcm)),
        &listener(),
        &[wall()],
        48_000,
        64,
    );
    assert_eq!(mixed, positional);
    let mixed_digest = digest(&mixed);
    assert_eq!(
        mixed_digest,
        include_str!("golden/positional.sha256").trim()
    );
    assert_eq!(
        mixed_digest,
        include_str!("golden/music_silent.sha256").trim()
    );
    let audible = mix_buses(
        &[scene(&pcm), song],
        &listener(),
        &[wall()],
        48_000,
        64,
        BusGains::UNITY,
    );
    assert_ne!(mixed_digest, digest(&audible));
}

#[test]
fn ui_stays_out_of_the_world_tail() {
    let _guard = lock_test();
    let square = Pcm {
        sample_rate: 48_000,
        channels: 1,
        samples: (0..256)
            .map(|index| if index % 16 < 8 { 12_000 } else { -12_000 })
            .collect(),
    };
    let click = Pcm {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![1_000; 256],
    };
    let world = Source {
        pcm: &square,
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
        looping: true,
        positional: false,
        bus: Bus::World,
        transmission: None,
    };
    let ui = Source {
        pcm: &click,
        position: Vec3::new(4.0, 0.0, 4.0),
        velocity: Vec3::new(0.0, 0.0, 30.0),
        looping: true,
        positional: false,
        bus: Bus::Ui,
        transmission: None,
    };
    let sources = [world, ui];
    let ear = ear();
    let mut world_bus = vec![0.0f32; 128];
    let mut ui_bus = vec![0.0f32; 128];
    mix_bus_into(
        &mut world_bus,
        &sources,
        &ear,
        &[],
        48_000,
        Bus::World,
        BusGain::UNITY,
    );
    mix_bus_into(
        &mut ui_bus,
        &sources,
        &ear,
        &[],
        48_000,
        Bus::Ui,
        BusGain::UNITY,
    );
    assert!(ui_bus
        .iter()
        .all(|sample| sample.to_bits() == 1_000.0f32.to_bits()));
    for (index, sample) in world_bus.iter().enumerate() {
        let frame = index / 2;
        let expected: f32 = if frame % 16 < 8 { 12_000.0 } else { -12_000.0 };
        assert_eq!(sample.to_bits(), expected.to_bits());
    }
    adding_ui_after_the_tail(&world_bus, &ui_bus, ear.position);
}

fn adding_ui_after_the_tail(world_bus: &[f32], ui_bus: &[f32], listener: Vec3) {
    let zone = Zone {
        min: Vec3::new(-2.0, 0.0, -2.0),
        max: Vec3::new(2.0, 3.0, 2.0),
        send: 1.0,
        tail: 0,
    };
    let mut wet = world_bus.to_vec();
    let mut state = Reverb::new();
    apply_reverb(
        &mut wet,
        listener,
        std::slice::from_ref(&zone),
        Quality::Medium,
        Some(&mut state),
    );
    assert_ne!(wet, world_bus);

    let mut master = wet.clone();
    for (slot, dry) in master.iter_mut().zip(ui_bus.iter()) {
        *slot += *dry;
    }
    for index in 0..master.len() {
        let remainder = master[index] - wet[index];
        let error = (remainder - ui_bus[index]).abs();
        assert!(
            error < 0.02,
            "the dry click moved by {error} after the world tail"
        );
    }

    let mut through_the_tail = world_bus.to_vec();
    for (slot, dry) in through_the_tail.iter_mut().zip(ui_bus.iter()) {
        *slot += *dry;
    }
    let mut soaked = Reverb::new();
    apply_reverb(
        &mut through_the_tail,
        listener,
        std::slice::from_ref(&zone),
        Quality::Medium,
        Some(&mut soaked),
    );
    assert_ne!(through_the_tail, master);
}

#[test]
fn a_headless_callback_writes_the_silent_music_mix() {
    let _guard = lock_test();
    let pcm = tape();
    let music = Pcm {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![8_000; 128],
    };
    let (device, capture) = FakeDevice::new(64, 64);
    capture.hold();
    let before = allocating_mix_entries();
    let stream = match start_with(device, vec![pcm.clone(), music.clone()], &[wall()]) {
        Ok(stream) => stream,
        Err(err) => panic!("stream did not start: {err}"),
    };
    assert!(wait_parked(&capture));
    stream.set_listener(listener());
    assert!(stream.push(Command::Play {
        voice: 0,
        clip: 0,
        bus: Bus::World,
        positional: true,
        looping: true,
        gain: 1.0,
        position: Vec3::new(-1.5, 1.2, -4.0),
        velocity: Vec3::new(3.0, 0.0, 12.0),
    }));
    assert!(stream.push(Command::Play {
        voice: 1,
        clip: 1,
        bus: Bus::Music,
        positional: false,
        looping: true,
        gain: 1.0,
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
    }));
    assert!(stream.push(Command::SetBusGain {
        bus: Bus::Music,
        gain: BusGain::SILENT,
    }));
    capture.release(1);
    assert!(wait_filled(&capture, 128));
    assert_eq!(allocating_mix_entries(), before);
    let stats = stream.stats();
    assert_eq!(stats.music_gain.to_bits(), 0);
    assert_eq!(stats.world_gain.to_bits(), 1.0f32.to_bits());
    stream.stop();
    let offline = silent_tape(&pcm, &music);
    assert_eq!(capture.samples(), offline.as_slice());
}

#[test]
fn a_null_device_publishes_the_bus_gain_without_opening_alsa() {
    let _guard = lock_test();
    let pcm = Pcm {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![1_000; 32],
    };
    let stream = match start_with(NullDevice, vec![pcm], &[]) {
        Ok(stream) => stream,
        Err(err) => panic!("null device did not start: {err}"),
    };
    assert!(stream.push(Command::SetBusGain {
        bus: Bus::Music,
        gain: BusGain::new(f32::NAN),
    }));
    let started = Instant::now();
    let mut stats = stream.stats();
    // The gain is stored before the period counter, so a gain of zero is not
    // yet a written period.
    while (stats.music_gain.to_bits() != 0 || stats.periods_written < 1)
        && started.elapsed() < Duration::from_secs(2)
    {
        std::thread::yield_now();
        stats = stream.stats();
    }
    assert_eq!(
        stats.music_gain.to_bits(),
        0,
        "non-finite music gain stays silent"
    );
    assert!(
        stats.periods_written >= 1,
        "the null device wrote a period"
    );
    assert_eq!(stats.world_gain.to_bits(), 1.0f32.to_bits());
    stream.stop();
}

fn silent_tape(pcm: &Pcm, music: &Pcm) -> Vec<i16> {
    let song = Source {
        pcm: music,
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
        looping: true,
        positional: false,
        bus: Bus::Music,
        transmission: None,
    };
    mix_buses(
        &[scene(pcm), song],
        &listener(),
        &[wall()],
        48_000,
        64,
        BusGains::UNITY.set(Bus::Music, BusGain::SILENT),
    )
}

fn constant(value: i16) -> Pcm {
    Pcm {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![value; 64],
    }
}

fn steady(pcm: &Pcm, bus: Bus) -> Source<'_> {
    Source {
        pcm,
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
        looping: true,
        positional: false,
        bus,
        transmission: None,
    }
}

fn digest(samples: &[i16]) -> String {
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        bytes.extend(sample.to_le_bytes());
    }
    hex(&sha256(&bytes))
}

fn scene(pcm: &Pcm) -> Source<'_> {
    Source {
        pcm,
        position: Vec3::new(-1.5, 1.2, -4.0),
        velocity: Vec3::new(3.0, 0.0, 12.0),
        looping: true,
        positional: true,
        bus: Bus::World,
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

fn ear() -> Listener {
    Listener {
        position: Vec3::new(0.0, 1.0, 0.0),
        facing: Vec3::new(0.0, 0.0, -1.0),
        velocity: Vec3::ZERO,
    }
}

fn wall() -> Barrier {
    Barrier {
        min: Vec3::new(-0.8, 0.0, -2.2),
        max: Vec3::new(0.8, 3.0, -2.0),
        absorption: 1.5,
    }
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

fn wait_parked(capture: &genos_audio::FakeCapture) -> bool {
    let started = Instant::now();
    while capture.parked() == 0 && started.elapsed() < Duration::from_secs(2) {
        std::thread::yield_now();
    }
    capture.parked() > 0
}

fn wait_filled(capture: &genos_audio::FakeCapture, samples: usize) -> bool {
    let started = Instant::now();
    while capture.filled() < samples && started.elapsed() < Duration::from_secs(2) {
        std::thread::yield_now();
    }
    capture.filled() >= samples
}

#[test]
fn listener_muffle_removes_high_notes_and_bypass_restores_the_mix() {
    let _guard = lock_test();
    let clip = Pcm {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![8_000, -8_000],
    };
    let (device, capture) = FakeDevice::new(64, 192);
    capture.hold();
    let stream = match start_with(device, vec![clip], &[]) {
        Ok(stream) => stream,
        Err(err) => panic!("stream did not start: {err}"),
    };
    assert!(wait_parked(&capture));
    assert!(stream.push(Command::Play {
        voice: 0,
        clip: 0,
        bus: Bus::World,
        positional: false,
        looping: true,
        gain: 1.0,
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
    }));
    for (samples, amount) in [(128, 0.0), (256, 1.0), (384, 0.0)] {
        stream.set_muffle(amount);
        capture.release(1);
        assert!(wait_filled(&capture, samples));
    }
    stream.stop();
    let samples = capture.samples();
    let energy = |block: &[i16]| block.iter().map(|x| i64::from(*x).pow(2)).sum::<i64>();
    let clear = energy(&samples[..128]);
    assert!(clear > 0);
    assert!(energy(&samples[128..256]) * 2 < clear);
    assert_eq!(&samples[256..], &samples[..128]);
}
