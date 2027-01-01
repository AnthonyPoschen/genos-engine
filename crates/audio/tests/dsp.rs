use genos_audio::{
    dsp::{Compressor, Effects, Filter, Mix, Monitor, Send, MASTER},
    start_with_impulses, Bus, Command, FakeCapture, FakeDevice, Stream, Vec3,
};
use genos_load::Pcm;
use std::time::{Duration, Instant};

fn fixture(values: &[i16], impulses: &[Vec<[f32; 2]>]) -> Result<(Stream, FakeCapture), String> {
    let (device, capture) = FakeDevice::new(400, 4000);
    capture.hold();
    let stream = start_with_impulses(
        device,
        values
            .iter()
            .map(|v| Pcm {
                channels: 1,
                sample_rate: 48000,
                samples: vec![*v; 4000],
            })
            .collect(),
        &[],
        impulses,
    )?;
    Ok((stream, capture))
}
fn block(c: &FakeCapture) {
    let goal = c.filled() + 800;
    let now = Instant::now();
    c.release(1);
    while c.filled() < goal && now.elapsed() < Duration::from_secs(2) {
        std::thread::yield_now();
    }
    assert_eq!(c.filled(), goal);
}
fn play(stream: &Stream, voice: u8, clip: u16, group: u8) {
    assert!(stream.push_batch(&[
        Command::Play {
            voice,
            clip,
            bus: Bus::World,
            positional: false,
            looping: false,
            gain: 1.,
            position: Vec3::ZERO,
            velocity: Vec3::ZERO
        },
        Command::Route {
            voice,
            group,
            event: 100 + u64::from(voice),
            layer: voice,
            pitch: 1.,
            effects: Effects::default()
        }
    ]));
}

#[test]
fn rejected_feedback_keeps_pre_fader_signal_and_stereo_impulse() -> Result<(), String> {
    let mut ir = vec![[0.; 2]; 301];
    ir[0] = [1., 0.];
    ir[300] = [0., -0.5];
    let (stream, c) = fixture(&[12000], &[ir])?;
    let mut settings = Mix::default();
    settings.groups[2].gain = 0.;
    settings.groups[2].send = Some(Send {
        target: 1,
        gain: 0.5,
        pre: true,
    });
    settings.groups[1].impulse = Some(0);
    stream.set_mix(&settings)?;
    settings.groups[1].send = Some(Send {
        target: 2,
        gain: 0.5,
        pre: false,
    });
    assert!(stream.set_mix(&settings).is_err());
    play(&stream, 0, 0, 2);
    block(&c);
    block(&c);
    stream.stop();
    let pcm = c.samples();
    assert!(pcm[..512].iter().all(|x| *x == 0));
    assert_eq!(&pcm[512..514], &[6000, 0]);
    assert_eq!(&pcm[1110..1114], &[6000, 0, 6000, -3000]);
    Ok(())
}

#[test]
fn solo_keeps_the_other_group_driving_compression() -> Result<(), String> {
    let (stream, c) = fixture(&[12000, 22000], &[])?;
    let mut mix = Mix::default();
    mix.groups[1].effects.compressor = Some(Compressor {
        threshold_db: -24.,
        ratio: 10.,
        attack_ms: 0.1,
        release_ms: 2.,
        makeup_db: 0.,
        knee_db: 3.,
        sidechain: Some(2),
    });
    stream.set_mix(&mix)?;
    play(&stream, 0, 0, 1);
    play(&stream, 1, 1, 2);
    assert!(stream.monitor(Monitor::Solo(Filter::Event(100))));
    block(&c);
    assert!(stream.meter(1).reduction_db > 14.);
    assert_eq!(stream.meter(MASTER).active, 2);
    assert!(stream.monitor(Monitor::All));
    block(&c);
    assert!(stream.push(Command::Stop { voice: 1 }));
    block(&c);
    block(&c);
    stream.stop();
    let data = c.samples();
    assert!((900..2000).contains(&data[798]));
    assert_eq!(data[1598] - data[798], 22000);
    assert!(data[3198] > 11900);
    Ok(())
}

#[test]
fn replacement_starts_immediately_as_previous_voice_fades_for_eight_ms() -> Result<(), String> {
    let (stream, c) = fixture(&[12000, 2000], &[])?;
    stream.set_mix(&Mix {
        release_ms: 8.,
        ..Mix::default()
    })?;
    play(&stream, 0, 0, 0);
    block(&c);
    play(&stream, 0, 1, 1);
    block(&c);
    stream.stop();
    let data = c.samples();
    assert_eq!(data[798], 12000);
    assert_eq!(data[800], 14000);
    assert_eq!(data[800 + 384], 8000);
    assert_eq!(data[800 + 768], 2000);
    assert!(data[800..1600]
        .as_chunks::<2>()
        .0
        .windows(2)
        .all(|p| (0..=32).contains(&(p[0][0] - p[1][0]))));
    Ok(())
}

#[test]
fn intersample_limiter_bounds_a_quarter_rate_tone_at_the_delay_boundary() -> Result<(), String> {
    let (device, c) = FakeDevice::new(400, 400);
    c.hold();
    let stream = start_with_impulses(
        device,
        vec![Pcm {
            channels: 1,
            sample_rate: 48000,
            samples: vec![20000, 20000, -20000, -20000],
        }],
        &[],
        &[],
    )?;
    stream.set_mix(&Mix {
        ceiling: 0.75,
        ..Mix::default()
    })?;
    assert!(stream.push(Command::Play {
        voice: 0,
        clip: 0,
        bus: Bus::World,
        positional: false,
        looping: true,
        gain: 1.,
        position: Vec3::ZERO,
        velocity: Vec3::ZERO
    }));
    block(&c);
    stream.stop();
    let pcm = c.samples();
    assert!(pcm[..32].iter().all(|x| *x == 0));
    assert!(pcm[32] > 14000);
    let reconstructed = f32::from(pcm[792]) * std::f32::consts::SQRT_2;
    assert!((23000.0..24576.).contains(&reconstructed));
    Ok(())
}

#[test]
fn flat_eq_preserves_the_original_accumulation_order() -> Result<(), String> {
    let (stream, c) = fixture(&[20000, 1, -20000], &[])?;
    let mut mix = Mix::default();
    mix.groups[1].effects.eq_hz = 3500.;
    stream.set_mix(&mix)?;
    // Adding the quiet voice between opposite signals rounds it to the
    // half-sample boundary. Summing by group first loses that rounding.
    play(&stream, 0, 0, 0);
    assert!(stream.push_batch(&[
        Command::Play {
            voice: 1,
            clip: 1,
            bus: Bus::World,
            positional: false,
            looping: false,
            gain: 0.4999,
            position: Vec3::ZERO,
            velocity: Vec3::ZERO
        },
        Command::Route {
            voice: 1,
            group: 1,
            event: 2,
            layer: 0,
            pitch: 1.,
            effects: Effects::default()
        }
    ]));
    play(&stream, 2, 2, 0);
    block(&c);
    stream.stop();
    assert_eq!(c.samples()[0], 1);
    Ok(())
}

#[test]
fn monitoring_keeps_both_master_detectors_keyed_by_the_full_wet_mix() -> Result<(), String> {
    for true_peak in [false, true] {
        let mut full = Vec::new();
        for mode in [
            Monitor::All,
            Monitor::Solo(Filter::Group(1)),
            Monitor::Mute(Filter::Group(2)),
        ] {
            let (stream, c) = fixture(&[6000, 24000], &[vec![[1., 1.]]])?;
            let mut mix = Mix::default();
            if true_peak {
                mix.ceiling = 0.5;
            } else {
                stream.set_peak_limit(0.5);
            }
            mix.groups[2].impulse = Some(0);
            stream.set_mix(&mix)?;
            play(&stream, 0, 0, 1);
            play(&stream, 1, 1, 2);
            assert!(stream.monitor(mode));
            block(&c);
            assert!(stream.meter(MASTER).reduction_db > 5.);
            assert!(stream.monitor(Monitor::All));
            block(&c);
            stream.stop();
            let pcm = c.samples();
            assert_eq!(pcm[100], 6000);
            if matches!(mode, Monitor::All) {
                full.extend_from_slice(pcm);
            } else {
                // Once the return arrives, the isolated 6k signal is exactly
                // one fifth of the 30k input to the linked detector.
                for (audition, sum) in pcm[600..800].iter().zip(&full[600..800]) {
                    assert!((5 * i32::from(*audition) - i32::from(*sum)).abs() <= 3);
                }
                assert_eq!(&pcm[800..], &full[800..]);
            }
            assert!((16000..16400).contains(&pcm[1598]));
        }
    }
    Ok(())
}
