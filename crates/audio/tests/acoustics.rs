use genos_audio::{
    acoustics::{shortest_bend, travel_frames, EarFilter, Material, Transmission},
    start_with, Bus, Command, FakeDevice, Listener, Vec3,
};
use genos_load::Pcm;
use std::time::{Duration, Instant};

#[test]
fn clock_preserves_direct_and_reflected_travel_in_one_batch() -> Result<(), String> {
    let (device, capture) = FakeDevice::new(400, 4000);
    capture.hold();
    let stream = start_with(
        device,
        vec![Pcm {
            sample_rate: 48000,
            channels: 1,
            samples: vec![12000],
        }],
        &[],
    )?;
    let trigger = |voice, frame| {
        stream.push_batch(&[
            Command::Play {
                voice,
                clip: 0,
                bus: Bus::World,
                positional: false,
                looping: false,
                gain: 1.,
                position: Vec3::ZERO,
                velocity: Vec3::ZERO,
            },
            Command::Spatial {
                voice,
                start_frame: frame,
                headphones: false,
                transmission_hz: 0.,
            },
        ])
    };
    let wait = |frames: usize| {
        let start = Instant::now();
        while capture.filled() < 2 * frames && start.elapsed() < Duration::from_secs(2) {
            std::thread::yield_now();
        }
        assert_eq!(capture.filled(), 2 * frames);
    };
    assert!(trigger(1, travel_frames(12. / 343.)));
    assert!(trigger(2, travel_frames(23.3 / 343.)));
    capture.release(9);
    wait(3600);
    assert!(trigger(3, 2000));
    capture.release(1);
    wait(4000);
    assert_eq!(stream.late_commands(), 1);
    stream.stop();
    let peaks: Vec<_> = capture
        .samples()
        .as_chunks::<2>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, lr)| lr[0] > 100)
        .map(|(frame, _)| frame)
        .collect();
    assert_eq!(peaks, [1679, 3261, 3600]);
    Ok(())
}

#[test]
fn head_turn_swaps_far_ear_delay_and_pinna_response_changes_with_height() {
    let render = |facing, position| {
        let mut stereo = [0.; 128];
        stereo[0] = 1.;
        EarFilter::default().process(
            &mut stereo,
            &Listener {
                position: Vec3::ZERO,
                velocity: Vec3::ZERO,
                facing,
            },
            position,
            48000,
            true,
            0.,
        );
        stereo
    };
    let right = render(-Vec3::Z, Vec3::X);
    let left = render(Vec3::Z, Vec3::X);
    assert!(right[1] > 0.7 && right[0] == 0. && right[60] > 0.05);
    assert!(left[0] > 0.7 && left[1] == 0. && left[61] > 0.05);
    assert_ne!(render(Vec3::Z, Vec3::Z), render(Vec3::Z, -Vec3::Z));
    assert_ne!(render(Vec3::Z, Vec3::Y), render(Vec3::Z, -Vec3::Y));
}

#[test]
fn surfaces_accumulate_and_openings_are_rechecked() {
    let mut path = Transmission::air(500.);
    assert!(path.cutoff_hz() < Transmission::air(50.).cutoff_hz());
    for material in [
        Material::Timber,
        Material::Glass,
        Material::Metal,
        Material::Masonry,
        Material::Terrain,
    ] {
        let mut thin = Transmission::air(500.);
        thin.cross(material, 0.02);
        let mut thick = Transmission::air(500.);
        thick.cross(material, 0.2);
        assert!(thick.cutoff_hz() < thin.cutoff_hz());
        let previous = path.cutoff_hz();
        path.cross(material, 0.02);
        assert!(path.cutoff_hz() < previous);
    }
    let doorway = |open| {
        shortest_bend(-Vec3::X, Vec3::X, [Vec3::Y, Vec3::ZERO], |a, b| {
            open || a.y > 0. || b.y > 0.
        })
    };
    assert_eq!(doorway(true).map(|p| p.metres), Some(2.));
    assert!(doorway(false).is_some_and(|p| p.metres > 2. && p.gain < 0.7));
    assert!(shortest_bend(-Vec3::X, Vec3::X, [Vec3::Y], |_, _| false).is_none());
}

#[test]
fn a_turn_and_changing_cover_follow_a_sustained_source() {
    let listener = |facing| Listener {
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
        facing,
    };
    let mut ears = EarFilter::default();
    let mut block = vec![1.; 4800];
    for lr in block.as_chunks_mut::<2>().0 {
        lr[0] = 0.;
    }
    let mut turned = block.clone();
    ears.process(&mut block, &listener(-Vec3::Z), Vec3::X, 48000, true, 0.);
    ears.process(&mut turned, &listener(Vec3::Z), Vec3::X, 48000, true, 0.);
    assert!(block[4799] > 2. * block[4798]);
    assert!((block[4799] - turned[1]).abs() < 0.03);
    assert!(turned[4798] > 2. * turned[4799]);
    let mut alternating = vec![1.; 4800];
    for lr in alternating.as_chunks_mut::<4>().0 {
        lr[0] = -1.;
        lr[1] = -1.;
    }
    let mut covered = alternating.clone();
    let mut wall = EarFilter::default();
    wall.process(
        &mut alternating,
        &listener(Vec3::Z),
        Vec3::X,
        48000,
        false,
        21000.,
    );
    wall.process(
        &mut covered,
        &listener(Vec3::Z),
        Vec3::X,
        48000,
        false,
        800.,
    );
    assert!((alternating[0] - covered[0]).abs() < 0.1);
    assert!(covered[4799].abs() < 0.1 * alternating[4799].abs());
}
