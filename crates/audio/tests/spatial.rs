use std::sync::{mpsc::TrySendError, Arc};
use std::time::{Duration, Instant};

use genos_audio::{
    calling_thread, start_spatial, Bus, Command, FakeDevice, Listener, SpatialFrame, SpatialStream,
    Vec3,
};
use genos_load::Pcm;
use genos_physics::{water::Water, WidePos};

fn wait(done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(3), "audio stalled");
        std::thread::yield_now();
    }
}

fn clip() -> Pcm {
    Pcm {
        channels: 1,
        sample_rate: 48_000,
        samples: vec![30_000],
    }
}

fn frame(position: Vec3, commands: Vec<Command>) -> SpatialFrame {
    SpatialFrame::new(
        Listener {
            position,
            facing: -Vec3::Z,
            velocity: Vec3::ZERO,
        },
        [],
        commands,
    )
}

fn play(position: Vec3, looping: bool) -> Command {
    Command::Play {
        voice: 0,
        clip: 0,
        bus: Bus::World,
        positional: true,
        looping,
        gain: 1.0,
        position,
        velocity: Vec3::ZERO,
    }
}

fn publish(stream: &mut SpatialStream, input: SpatialFrame) {
    let prior = stream.stats().published;
    assert!(stream.try_submit(input).is_ok());
    wait(|| stream.stats().published == prior + 1);
}

#[test]
fn two_workers_deliver_underwater_impulse_and_echo_without_a_second_frame() -> Result<(), String> {
    let mut water = Water::new();
    water.add_ocean(0.0, 40.0, vec![])?;
    let (device, capture) = FakeDevice::new(120, 960);
    capture.hold();
    let mut stream = start_spatial(device, vec![clip()])?;
    let ear = Vec3::Y * -7.4;
    let input = frame(ear, vec![play(ear + Vec3::X * 14.8, false)]).with_water(
        Arc::new(water),
        WidePos::ZERO,
        1.5,
    );
    publish(&mut stream, input);
    capture.release(8);
    wait(|| capture.filled() == 1920);
    let stats = stream.stats();
    assert_ne!(stats.worker_thread, calling_thread());
    assert_ne!(capture.worker(), calling_thread());
    assert_ne!(capture.worker(), stats.worker_thread);
    assert_eq!(stats.audio.audio_command_drop, 0);
    stream.stop();

    let samples = capture.samples();
    assert!(samples[..961].iter().all(|s| *s == 0));
    assert_eq!(samples[961], 2027);
    assert!(samples[962..1359].iter().all(|s| *s == 0));
    assert!(samples[1359] < -700);
    Ok(())
}

#[test]
fn a_rejected_batch_cannot_stop_a_loop_or_prevent_a_listener_update() -> Result<(), String> {
    let (device, capture) = FakeDevice::new(480, 4800);
    capture.hold();
    let mut stream = start_spatial(device, vec![clip()])?;
    publish(&mut stream, frame(Vec3::ZERO, vec![play(Vec3::X, true)]));
    capture.release(1);
    wait(|| capture.filled() == 960);
    let invalid = frame(
        Vec3::ZERO,
        vec![Command::Stop { voice: 0 }, Command::Stop { voice: 32 }],
    );
    assert!(stream.try_submit(invalid).is_ok());
    wait(|| stream.stats().rejected == 1);
    publish(&mut stream, frame(Vec3::X * 2.0, vec![]));
    capture.release(4);
    wait(|| capture.filled() == 4800);
    publish(
        &mut stream,
        frame(
            Vec3::X * 2.0,
            vec![Command::SetPose {
                voice: 0,
                position: Vec3::X * 3.0,
                velocity: Vec3::ZERO,
            }],
        ),
    );
    capture.release(4);
    wait(|| capture.filled() == 8640);
    publish(
        &mut stream,
        frame(Vec3::ZERO, vec![Command::Stop { voice: 0 }]),
    );
    capture.release(1);
    wait(|| capture.filled() == 9600);
    stream.stop();
    let samples = capture.samples();
    assert_eq!(&samples[958..960], &[0, 30_000]);
    assert_eq!(&samples[4798..4800], &[30_000, 0]);
    assert_eq!(&samples[8638..8640], &[0, 30_000]);
    assert!(samples[8640..].iter().all(|s| *s == 0));
    Ok(())
}

#[test]
fn a_stopped_device_returns_the_unsubmitted_event_for_retry() -> Result<(), String> {
    let (device, capture) = FakeDevice::new(480, 960);
    capture.hold();
    let mut stream = start_spatial(device, vec![clip()])?;
    for _ in 0..3 {
        publish(
            &mut stream,
            frame(Vec3::ZERO, vec![Command::Stop { voice: 0 }; 32]),
        );
    }
    let result = stream.try_submit(frame(Vec3::ZERO, vec![play(Vec3::X, false)]));
    let Err(TrySendError::Full(input)) = result else {
        return Err("expected busy stream".into());
    };
    assert_eq!(stream.stats().busy, 1);
    capture.release(1);
    wait(|| capture.filled() == 960);
    publish(&mut stream, input);
    capture.release(1);
    wait(|| capture.filled() == 1920);
    assert_eq!(stream.stats().audio.audio_command_drop, 0);
    stream.stop();
    let mut hits = capture
        .samples()
        .iter()
        .enumerate()
        .filter(|(_, s)| **s != 0);
    assert_eq!(hits.next(), Some((960 + 281, &30_000)));
    assert_eq!(hits.next(), None);
    Ok(())
}
