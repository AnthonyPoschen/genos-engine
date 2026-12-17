use genos_audio::{
    mix_into, quantize_into, AcousticScene, Barrier, Bus, Listener, Paths, Propagation, Source,
    Vec3,
};
use genos_json::{array, float, int, object, string, Value};
use genos_load::{load_pcm, FileSource, Pcm};
use genos_math::f32_from_f64;
use genos_physics::{water::Water, WidePos};

use crate::output::{number, snapshot};
use crate::{echo_walls, RATE};

pub fn run(path: &str) -> Result<(Vec<i16>, Value), String> {
    let clip = load_pcm(&FileSource::new(path))
        .map_err(|e| format!("Could not load {path} as a 16-bit PCM WAV ({e})"))?;
    compare(&clip)
}

fn compare(clip: &Pcm) -> Result<(Vec<i16>, Value), String> {
    let frames = u64::try_from(clip.samples.len() / usize::from(clip.channels))
        .map_err(|e| e.to_string())?;
    let rate = u64::from(clip.sample_rate);
    if frames == 0 || frames > rate * 10 {
        return Err("Choose a nonempty WAV up to 10 seconds long".into());
    }
    // Round up to a half second and allow another half second for the echoes and a gap.
    let half_seconds = u32::try_from((frames * 2).div_ceil(rate) + 1).map_err(|e| e.to_string())?;
    let slot = usize::try_from(half_seconds * RATE / 2).map_err(|e| e.to_string())?;
    let listener = Listener {
        position: Vec3::ZERO,
        facing: -Vec3::Z,
        velocity: Vec3::ZERO,
    };
    let mut dry = vec![0.0; 2 * slot];
    let source = Source {
        pcm: clip,
        position: -Vec3::Z,
        velocity: Vec3::ZERO,
        looping: false,
        positional: true,
        bus: Bus::World,
        transmission: None,
    };
    mix_into(&mut dry, &[source], &listener, &[], RATE);

    let position = -Vec3::Z * 12.0;
    let direct = AcousticScene::new(&[])?.trace(position, &listener)?;
    let delay = direct.arrivals()[0].frame(RATE);
    let render = |paths: &Paths| {
        let mut samples = vec![0.0; 2 * slot];
        Propagation::new(paths).mix_into(&mut samples, clip, false, 1.0, RATE);
        samples
    };
    let residual = render(&direct)
        .iter()
        .skip(2 * delay)
        .zip(&dry)
        .map(|(wet, reference)| (wet * 12.0 - reference).abs())
        .fold(0.0_f32, f32::max);

    let [left, right, mut wall] = echo_walls();
    let echo = AcousticScene::new(&[left, right])?.trace(position, &listener)?;
    wall.barrier = Barrier {
        min: Vec3::new(-4.0, -4.0, -6.3),
        max: Vec3::new(4.0, 4.0, -6.0),
        absorption: 3.0,
    };
    wall.cutoff_hz = 380.0;
    let blocked = AcousticScene::new(&[wall])?.trace(position, &listener)?;
    let mut ocean = Water::new();
    ocean.add_ocean(0.0, 30.0, vec![])?;
    let diver = Listener {
        position: -Vec3::Y * 3.0,
        ..listener
    };
    let water = AcousticScene::new(&[])?
        .with_water(&ocean, WidePos::ZERO, 0.0)
        .trace(Vec3::new(0.0, 3.0, -108.0_f32.sqrt()), &diver)?;

    let mut passes = [
        ("dry", dry),
        ("echo", render(&echo)),
        ("wall", render(&blocked)),
        ("water", render(&water)),
    ];
    let gains = match_levels(&mut passes)?;
    let mut samples = Vec::with_capacity(8 * slot);
    let mut order = Vec::new();
    for ((index, (name, audio)), gain) in (0_u32..).zip(passes).zip(gains) {
        order.push(object([
            ("name", string(name)),
            ("start_s", float(f64::from(index * half_seconds) * 0.5)),
            ("gain", float(f64::from(gain))),
        ]));
        let start = samples.len();
        samples.resize(start + audio.len(), 0);
        quantize_into(&audio, &mut samples[start..]);
    }
    let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    let report = object([
        ("scene", string("comparison")),
        ("passes", array(order)),
        ("slot_frames", number(slot)),
        ("peak_pcm", int(i64::from(peak))),
        ("direct_delay_frames", number(delay)),
        ("direct_residual_pcm", float(f64::from(residual))),
        (
            "snapshots",
            object([
                ("direct", snapshot(&direct)),
                ("echo", snapshot(&echo)),
                ("wall", snapshot(&blocked)),
                ("water", snapshot(&water)),
            ]),
        ),
    ]);
    Ok((samples, report))
}

fn match_levels(passes: &mut [(&str, Vec<f32>); 4]) -> Result<[f32; 4], String> {
    let mut gains = [0.0; 4];
    let mut peak = 0.0_f32;
    for ((name, audio), gain) in passes.iter().zip(&mut gains) {
        let energy = audio.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>();
        if energy == 0.0 {
            return Err(format!(
                "The {name} pass is silent. Choose a WAV that is audible in mono"
            ));
        }
        *gain = f32_from_f64(1.0 / energy.sqrt());
        let loudest = audio.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
        peak = peak.max(loudest * *gain);
    }
    for ((_, audio), gain) in passes.iter_mut().zip(&mut gains) {
        *gain *= 28_000.0 / peak;
        for s in audio {
            *s *= *gain;
        }
    }
    Ok(gains)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stereo_impulse_survives_the_clear_path_and_levels_match_after_quantization(
    ) -> Result<(), String> {
        let clip = Pcm {
            sample_rate: 24_000,
            channels: 2,
            samples: vec![0, 30_000, 0, 0],
        };
        let (samples, report) = compare(&clip)?;
        assert_eq!(
            report.get("direct_delay_frames").and_then(Value::as_u64),
            Some(1679)
        );
        assert!(report
            .get("direct_residual_pcm")
            .and_then(Value::as_f64)
            .is_some_and(|e| e < 0.01));
        assert!(samples.iter().all(|s| s.unsigned_abs() < 32_767));
        let slots = samples.as_chunks::<96_000>().0;
        let [dry, echo, wall, water] = slots else {
            return Err("expected four one-second passes".into());
        };
        let energy = |slot: &[i16]| slot.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>();
        let target = energy(dry);
        assert!(target > 0.0);
        for (slot, first) in slots.iter().zip([0, 1679, 1679, 1034]) {
            assert!((energy(slot) / target - 1.0).abs() < 0.001);
            assert_eq!(
                slot.as_chunks::<2>().0.iter().position(|s| *s != [0, 0]),
                Some(first)
            );
        }
        assert!(echo
            .as_chunks::<2>()
            .0
            .iter()
            .any(|[l, r]| l.abs_diff(*r) > 500));
        assert!(wall[2 * (1679 + 20)] > water[2 * (1034 + 20)]);
        Ok(())
    }
}
