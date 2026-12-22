#![cfg_attr(
    test,
    expect(clippy::panic, reason = "a test aborts when the stream fails to start")
)]
#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when the cook fails")
)]

//! `mix_into` does not allocate. The output buffer is the caller's.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, Ordering};

use genos_audio::{
    calling_thread, mix_bus_into, mix_into, mix_into_buses, start_disk, start_with_impulses,
    Barrier, Bus, BusGain, BusGains, Command, FakeDevice, Listener, Source, Vec3,
};
use genos_load::Pcm;

static ARMED: AtomicBool = AtomicBool::new(false);
static PANICKED: AtomicBool = AtomicBool::new(false);
static WATCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock_test() -> std::sync::MutexGuard<'static, ()> {
    match TEST_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

// SAFETY: methods forward to the system allocator and only record that a call happened.
unsafe impl GlobalAlloc for Guard {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if ARMED.load(Ordering::Relaxed) && calling_thread() == WATCH.load(Ordering::Relaxed) {
            let first = !PANICKED.swap(true, Ordering::Relaxed);
            assert!(!first, "the audio mix allocated");
        }
        // SAFETY: `layout` is the size and alignment the caller requested.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from this allocator and `layout` matches that allocation.
        unsafe { System.dealloc(ptr, layout) }
    }
}

struct Guard;

#[global_allocator]
static GUARD: Guard = Guard;

#[test]
fn mix_into_does_not_allocate() {
    let _guard = lock_test();
    let pcm = Pcm {
        sample_rate: 48_000,
        channels: 1,
        samples: (0..256)
            .map(|index| i16::try_from(index).unwrap_or(0))
            .collect(),
    };
    let source = Source {
        pcm: &pcm,
        position: Vec3::new(-2.0, 1.0, -3.0),
        velocity: Vec3::new(1.0, 0.0, 6.0),
        looping: true,
        positional: true,
        bus: Bus::for_positional(true),
        transmission: None,
    };
    let listener = Listener {
        position: Vec3::new(0.0, 1.7, 0.0),
        facing: Vec3::new(0.0, 0.0, -1.0),
        velocity: Vec3::ZERO,
    };
    let barrier = Barrier {
        min: Vec3::new(-0.5, 0.0, -1.5),
        max: Vec3::new(0.5, 3.0, -1.4),
        absorption: 2.0,
    };
    let mut out = vec![0.0f32; 480 * 2];
    let mut gained = vec![0.0f32; 480 * 2];
    let mut world = vec![0.0f32; 480 * 2];
    PANICKED.store(false, Ordering::SeqCst);
    WATCH.store(calling_thread(), Ordering::SeqCst);
    ARMED.store(true, Ordering::SeqCst);
    mix_into(
        &mut out,
        std::slice::from_ref(&source),
        &listener,
        std::slice::from_ref(&barrier),
        48_000,
    );
    mix_into_buses(
        &mut gained,
        std::slice::from_ref(&source),
        &listener,
        std::slice::from_ref(&barrier),
        48_000,
        BusGains::UNITY,
    );
    mix_bus_into(
        &mut world,
        std::slice::from_ref(&source),
        &listener,
        std::slice::from_ref(&barrier),
        48_000,
        Bus::World,
        BusGain::UNITY,
    );
    ARMED.store(false, Ordering::SeqCst);
    WATCH.store(0, Ordering::SeqCst);
    assert_eq!(out, gained);
    assert_eq!(out, world);
    assert!(out.iter().any(|sample| *sample != 0.0));
}

#[test]
fn the_quantum_callback_does_not_allocate() {
    let _guard = lock_test();
    let pcm = Pcm {
        sample_rate: 48_000,
        channels: 1,
        samples: (0..256)
            .map(|index| i16::try_from(index).unwrap_or(0))
            .collect(),
    };
    let (device, capture) = FakeDevice::new(64, 256);
    capture.hold();
    let stream = match start_with_impulses(device, vec![pcm], &[], &[vec![[0.5, 0.25]; 300]]) {
        Ok(stream) => stream,
        Err(err) => panic!("stream did not start: {err}"),
    };
    let began = std::time::Instant::now();
    while capture.parked() == 0 && began.elapsed() < std::time::Duration::from_secs(2) {
        std::thread::yield_now();
    }
    stream.set_listener(Listener {
        position: Vec3::ZERO,
        facing: Vec3::new(0.0, 0.0, -1.0),
        velocity: Vec3::ZERO,
    });
    assert!(stream.push(Command::Play {
        voice: 0,
        clip: 0,
        positional: true,
        bus: Bus::for_positional(true),
        looping: true,
        gain: 1.0,
        position: Vec3::new(-1.0, 0.0, -2.0),
        velocity: Vec3::ZERO,
    }));
    assert!(stream
        .set_mix(&genos_audio::dsp::Mix {
            ceiling: 0.8,
            ..Default::default()
        })
        .is_ok());
    assert!(stream.push(Command::Reverb {
        voice: 0,
        impulse: 0,
        gain: 0.5
    }));
    assert!(stream.push(Command::SetBusGain {
        bus: Bus::Music,
        gain: BusGain::SILENT,
    }));
    let paths = genos_audio::AcousticScene::new(&[])
        .unwrap()
        .trace(
            Vec3::X * 0.1,
            &Listener {
                position: Vec3::ZERO,
                facing: -Vec3::Z,
                velocity: Vec3::ZERO,
            },
        )
        .unwrap();
    assert!(stream.push(Command::PlayPropagated {
        voice: 1,
        clip: 0,
        looping: true,
        gain: 0.5,
        paths
    }));
    assert!(stream.push(Command::SetPaths { voice: 1, paths }));
    PANICKED.store(false, Ordering::SeqCst);
    assert!(
        capture.worker() != 0,
        "the audio thread has not reached ready"
    );
    WATCH.store(capture.worker(), Ordering::SeqCst);
    ARMED.store(true, Ordering::SeqCst);
    capture.release(4);
    let began = std::time::Instant::now();
    while capture.filled() < 512 && began.elapsed() < std::time::Duration::from_secs(2) {
        std::thread::yield_now();
    }
    ARMED.store(false, Ordering::SeqCst);
    WATCH.store(0, Ordering::SeqCst);
    let wrote = capture.filled() >= 512;
    capture.release(usize::MAX);
    stream.stop();
    assert!(wrote, "the callback did not write a quantum");
}

#[test]
fn a_disk_quantum_does_not_allocate() {
    let _guard = lock_test();
    let mut samples = Vec::with_capacity(140_000);
    for index in 0..140_000u32 {
        let sample = if index % 64 < 32 { 8_000 } else { -8_000 };
        samples.push(sample);
    }
    let pcm = genos_load::Pcm {
        sample_rate: 48_000,
        channels: 1,
        samples,
    };
    let cooked =
        genos_load::parse_cooked(&genos_load::cook_ima(&pcm, 0, 140_000).unwrap()).unwrap();
    let (device, capture) = FakeDevice::new(64, 256);
    capture.hold();
    let stream = match start_disk(device, cooked, &[], true) {
        Ok(stream) => stream,
        Err(err) => panic!("stream did not start: {err}"),
    };
    let began = std::time::Instant::now();
    while capture.parked() == 0 && began.elapsed() < std::time::Duration::from_secs(2) {
        std::thread::yield_now();
    }
    let began = std::time::Instant::now();
    while stream.stats().disk_queued < 128 && began.elapsed() < std::time::Duration::from_secs(2) {
        std::thread::yield_now();
    }
    stream.set_listener(Listener {
        position: Vec3::ZERO,
        facing: Vec3::new(0.0, 0.0, -1.0),
        velocity: Vec3::ZERO,
    });
    assert!(stream.push(Command::Play {
        voice: 0,
        clip: 0,
        positional: false,
        bus: Bus::for_positional(false),
        looping: true,
        gain: 1.0,
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
    }));
    assert!(
        capture.worker() != 0,
        "the audio thread has not reached ready"
    );
    PANICKED.store(false, Ordering::SeqCst);
    WATCH.store(capture.worker(), Ordering::SeqCst);
    ARMED.store(true, Ordering::SeqCst);
    capture.release(1);
    let began = std::time::Instant::now();
    while capture.filled() < 128 && began.elapsed() < std::time::Duration::from_secs(2) {
        std::thread::yield_now();
    }
    ARMED.store(false, Ordering::SeqCst);
    WATCH.store(0, Ordering::SeqCst);
    let wrote = capture.filled() >= 128;
    capture.release(usize::MAX);
    stream.stop();
    assert!(wrote, "the disk callback did not write a quantum");
}

#[test]
fn a_modulated_game_voice_does_not_allocate_in_the_callback(
) -> Result<(), Box<dyn std::error::Error>> {
    let _guard = lock_test();
    let (device, capture) = FakeDevice::new(480, 480 * 3);
    capture.hold();
    let clip = Pcm {
        channels: 1,
        sample_rate: 48_000,
        samples: vec![1000, -1000],
    };
    let mut game = genos_audio::start_audio(device, vec![clip], &[("engines", Bus::World)])?;
    let engine = game
        .bucket("engines")
        .ok_or("missing bucket")?
        .play_loop_at(0, Vec3::X)?;
    let listener = Listener {
        position: Vec3::ZERO,
        facing: -Vec3::Z,
        velocity: Vec3::ZERO,
    };
    game.update(genos_audio::SpatialFrame::new(listener, [], vec![]))?;
    let start = std::time::Instant::now();
    while game.stats().published < 1 || capture.parked() == 0 {
        assert!(start.elapsed() < std::time::Duration::from_secs(3));
        std::thread::yield_now();
    }
    PANICKED.store(false, Ordering::SeqCst);
    WATCH.store(capture.worker(), Ordering::SeqCst);
    for i in 1..=3 {
        if i == 2 {
            engine.set_mix(0.5, 1.3)?;
        }
        if i == 3 {
            assert!(engine.stop());
        }
        ARMED.store(true, Ordering::SeqCst);
        capture.release(1);
        while capture.filled() < i * 960 && start.elapsed() < std::time::Duration::from_secs(3) {
            std::thread::yield_now();
        }
        ARMED.store(false, Ordering::SeqCst);
        assert_eq!(capture.filled(), i * 960);
    }
    WATCH.store(0, Ordering::SeqCst);
    drop(game);
    assert!(!PANICKED.load(Ordering::SeqCst));
    assert_eq!(capture.samples()[281], 1000);
    Ok(())
}
