use crate::{controls::wait, output::number, RATE};
use genos_audio::{quantize_into, start_with, Bus, Command, FakeDevice, Vec3};
use genos_json::{float, int, object, string, Value};
use genos_load::Pcm;

fn burst() -> Pcm {
    let mut samples = vec![0; 28_800];
    for (i, frame) in (0..14_400_u16).zip(samples.as_chunks_mut::<2>().0) {
        let pressure = if i < 480 { 24_000.0 } else { 4_000.0 };
        let phase = std::f32::consts::TAU * f32::from(i % 120) / 120.0;
        let right = phase.sin() * pressure;
        quantize_into(&[right * 0.5, right], frame);
    }
    Pcm {
        sample_rate: RATE,
        channels: 2,
        samples,
    }
}

fn peak(samples: &[i16]) -> Value {
    int(i64::from(
        samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0),
    ))
}

pub fn run() -> Result<(Vec<i16>, Value), String> {
    let (device, capture) = FakeDevice::new(480, 29_280);
    capture.hold();
    let stream = start_with(device, vec![burst()], &[])?;
    let pair = [0, 1].map(|voice| Command::Play {
        voice,
        clip: 0,
        bus: Bus::World,
        positional: false,
        looping: false,
        gain: 1.0,
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
    });
    for _ in 0..255 {
        if !stream.push(Command::Stop { voice: 0 }) {
            return Err("ring filled before the last slot".into());
        }
    }
    let rejected = !stream.push_batch(&pair);
    capture.release(1);
    wait(|| capture.filled() >= 960)?;
    for (index, ceiling) in [0.0, 0.5].into_iter().enumerate() {
        stream.set_peak_limit(ceiling);
        if !stream.push_batch(&pair) {
            return Err("burst did not fit an empty ring".into());
        }
        capture.release(30);
        wait(|| capture.filled() >= 960 + 28_800 * (index + 1))?;
    }
    let stats = stream.stats();
    stream.stop();
    let samples = capture.samples();
    let (probe, bursts) = samples.split_at(960);
    let (dry, limited) = bursts.split_at(28_800);
    let metrics = object([
        ("scene", string("peaks")),
        ("batch_rejected", genos_json::bool(rejected)),
        (
            "command_drops",
            number(usize::try_from(stats.audio_command_drop).unwrap_or(usize::MAX)),
        ),
        ("rejected_peak", peak(probe)),
        ("bypass_peak", peak(dry)),
        (
            "clipped_samples",
            number(
                dry.iter()
                    .filter(|&&s| s == i16::MAX || s == i16::MIN)
                    .count(),
            ),
        ),
        ("ceiling", float(f64::from(stats.peak_limit))),
        ("limited_peak", peak(limited)),
        ("left_at_peak", int(i64::from(limited[60]))),
        ("right_at_peak", int(i64::from(limited[61]))),
        ("tail_at_10_ms", peak(&limited[960..1920])),
        ("tail_at_100_ms", peak(&limited[9600..10560])),
    ]);
    Ok((samples.to_vec(), metrics))
}
