use crate::{controls::wait, RATE};
use genos_audio::{
    dsp::{Compressor, Effects, Mix, Send, MASTER},
    start_with_impulses, Bus, Command, FakeDevice, Vec3,
};
use genos_json::{float, int, object, string, Value};
use genos_load::Pcm;

pub fn run() -> Result<(Vec<i16>, Value), String> {
    let (device, capture) = FakeDevice::new(400, 48000);
    capture.hold();
    let clips = [
        vec![12000],
        (0..24000)
            .map(|i| if i % 120 < 60 { 22000 } else { -22000 })
            .collect(),
    ]
    .map(|samples| Pcm {
        sample_rate: RATE,
        channels: 1,
        samples,
    });
    let mut impulse = vec![[0.; 2]; 48000];
    impulse[0] = [0.5, 0.];
    impulse[300] = [0., -0.25];
    let tails = compare(std::slice::from_ref(&impulse))?;
    let stream = start_with_impulses(device, Vec::from(clips), &[], &[impulse])?;
    let mix = studio_mix();
    stream.set_mix(&mix)?;
    for (voice, clip, group, start_frame) in [(0, 0, 0, 0), (1, 1, 2, 2400), (2, 1, 3, 4800)] {
        if !stream.push_batch(&[
            Command::Play {
                voice,
                clip,
                bus: Bus::World,
                positional: false,
                looping: false,
                gain: 1.,
                position: Vec3::ZERO,
                velocity: Vec3::ZERO,
            },
            Command::Route {
                voice,
                group,
                event: u64::from(voice),
                layer: 0,
                pitch: 1.,
                effects: Effects::default(),
            },
            Command::Spatial {
                voice,
                start_frame,
                headphones: false,
                transmission_hz: 0.,
            },
        ]) {
            return Err("studio commands dropped".into());
        }
    }
    capture.release(30);
    wait(|| capture.filled() >= 24000)?;
    let master = stream.meter(MASTER);
    let group = stream.meter(2);
    capture.release(90);
    wait(|| capture.filled() >= 96000)?;
    let max_us = stream.max_callback_us();
    let stats = stream.stats();
    let clips = stream.meter(MASTER).clips;
    stream.stop();
    let samples = capture.samples();
    let left = samples[2 * (16 + 256)];
    let right = samples[2 * (16 + 256 + 300) + 1];
    if left != 6000
        || right != -3000
        || clips != 0
        || group.reduction_db <= 0.
        || master.reduction_db <= 0.
        || stats.audio_command_drop != 0
    {
        return Err(format!("studio output failed: left={left}, right={right}, clips={clips}, group={group:?}, master={master:?}"));
    }
    let metrics = object([
        ("scene", string("studio")),
        ("one_second_tails", tails),
        ("direct_frame", direct_frame(samples)),
        ("ir_left_272", int(i64::from(left))),
        ("ir_right_573", int(i64::from(right))),
        ("sidechain_db", float(f64::from(group.reduction_db))),
        ("limiter_db", float(f64::from(master.reduction_db))),
        (
            "max_callback_us",
            int(i64::try_from(max_us).unwrap_or(i64::MAX)),
        ),
        ("clips", int(i64::try_from(clips).unwrap_or(-1))),
        (
            "command_drops",
            int(i64::try_from(stats.audio_command_drop).unwrap_or(-1)),
        ),
    ]);
    Ok((samples.to_vec(), metrics))
}

fn studio_mix() -> Mix {
    let mut mix = Mix {
        ceiling: 0.89,
        release_ms: 8.,
        ..Mix::default()
    };
    mix.groups[1].impulse = Some(0);
    mix.groups[0].send = Some(Send {
        target: 1,
        gain: 1.,
        pre: true,
    });
    mix.groups[2].effects = Effects {
        high_hz: 35.,
        low_hz: 8000.,
        eq_hz: 3500.,
        eq_db: -2.,
        transient: 0.3,
        drive: 0.5,
        compressor: Some(Compressor {
            threshold_db: -24.,
            ratio: 4.,
            knee_db: 6.,
            attack_ms: 5.,
            release_ms: 120.,
            makeup_db: 0.,
            sidechain: Some(3),
        }),
    };
    mix
}

fn compare(ir: &[Vec<[f32; 2]>]) -> Result<Value, String> {
    use genos_audio::{apply_reverb, dsp::Convolution, Quality, Reverb, Zone};
    use std::time::Instant;
    let mut returns = Convolution::prepare(ir)?;
    let room = &mut returns[0];
    let mut fallback = Reverb::new();
    let zones = [Zone {
        min: -Vec3::Y,
        max: Vec3::Y,
        tail: 0,
        send: 1.,
    }];
    let mut mono = vec![0.; 48000];
    mono[0] = 1.;
    let mut wet = vec![0.; 96000];
    let mut legacy = wet.clone();
    legacy[..2].fill(1.);
    let start = Instant::now();
    for chunk in legacy.chunks_mut(800) {
        apply_reverb(
            chunk,
            Vec3::ZERO,
            &zones,
            Quality::High,
            Some(&mut fallback),
        );
    }
    let algorithm_us = start.elapsed().as_micros();
    let start = Instant::now();
    for (input, output) in mono.chunks(400).zip(wet.chunks_mut(800)) {
        room.add(input, output);
    }
    let ir_us = start.elapsed().as_micros();
    let onset = |data: &[f32]| {
        int(i64::try_from(
            data.as_chunks::<2>()
                .0
                .iter()
                .skip(1)
                .position(|p| p[0].abs() > 0.00001)
                .map_or(0, |i| i + 1),
        )
        .unwrap_or(-1))
    };
    Ok(object([
        (
            "algorithm_us",
            int(i64::try_from(algorithm_us).unwrap_or(-1)),
        ),
        (
            "algorithm_bytes",
            int(i64::try_from(std::mem::size_of::<Reverb>()).unwrap_or(-1)),
        ),
        ("algorithm_first_wet", onset(&legacy)),
        ("convolution_us", int(i64::try_from(ir_us).unwrap_or(-1))),
        (
            "convolution_bytes",
            int(i64::try_from(room.resident_bytes()).unwrap_or(-1)),
        ),
        ("convolution_first_wet", onset(&wet)),
    ]))
}

fn direct_frame(samples: &[i16]) -> Value {
    let onset = samples.as_chunks::<2>().0.iter().position(|p| p[0] != 0);
    int(onset.and_then(|i| i64::try_from(i).ok()).unwrap_or(-1))
}
