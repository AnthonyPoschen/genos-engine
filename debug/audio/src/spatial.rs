//! Equal source and level for the stereo and analytic headphone renderers.
use crate::{controls::wait, RATE};
use genos_audio::{start_with, Bus, Command, FakeDevice, Listener, Vec3};
use genos_json::{array, int, object, string, Value};
use genos_load::Pcm;

pub fn run() -> Result<(Vec<i16>, Value), String> {
    let mut bits = 17_u32;
    let samples = (0..9600_u16)
        .map(|i| {
            bits = bits.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let sample = i16::from_le_bytes([bits.to_le_bytes()[3], bits.to_le_bytes()[2]]);
            let amplitude = (9600 - i).min(i.saturating_mul(80));
            i16::try_from((i32::from(sample) * i32::from(amplitude)) / 38000).unwrap_or_default()
        })
        .collect();
    let (device, capture) = FakeDevice::new(400, 12 * RATE);
    capture.hold();
    let stream = start_with(
        device,
        vec![Pcm {
            sample_rate: RATE,
            channels: 1,
            samples,
        }],
        &[],
    )?;
    stream.set_listener(Listener {
        position: Vec3::ZERO,
        facing: -Vec3::Z,
        velocity: Vec3::ZERO,
    });
    let mut keys = Vec::new();
    for (voice, (name, position)) in (0_u8..).zip([
        ("rear", Vec3::Z),
        ("left", -Vec3::X),
        ("above", Vec3::Y),
        ("right", Vec3::X),
        ("front", -Vec3::Z),
        ("below", -Vec3::Y),
        ("right", Vec3::X),
        ("below", -Vec3::Y),
        ("front", -Vec3::Z),
        ("left", -Vec3::X),
        ("above", Vec3::Y),
        ("rear", Vec3::Z),
    ]) {
        let headphones = voice >= 6;
        let start_frame = u64::from(voice) * u64::from(RATE) + 9600;
        if !stream.push_batch(&[
            Command::Play {
                voice,
                clip: 0,
                bus: Bus::World,
                positional: true,
                looping: false,
                gain: 1.,
                position,
                velocity: Vec3::ZERO,
            },
            Command::Spatial {
                voice,
                start_frame,
                headphones,
                transmission_hz: 0.,
            },
        ]) {
            return Err("spatial command rejected".into());
        }
        keys.push(string(name));
    }
    capture.release(1440);
    wait(|| capture.filled() == 1_152_000)?;
    for voice in 0..12 {
        if stream.last_start(voice) != u64::from(voice) * u64::from(RATE) + 9600 {
            return Err("spatial cue missed its sample".into());
        }
    }
    let metrics = object([
        ("scene", string("spatial")),
        ("first_six", string("stereo")),
        ("last_six", string("headphones")),
        (
            "max_callback_us",
            int(i64::try_from(stream.max_callback_us()).unwrap_or(i64::MAX)),
        ),
        ("snapshots", array(keys)),
    ]);
    stream.stop();
    Ok((capture.samples().to_vec(), metrics))
}
