use std::hint::black_box;
use std::time::Instant;

use genos_audio::{
    mix_into, quantize_into, AcousticScene, Bus, Listener, Propagation, Source, Vec3,
};
use genos_json::{int, object, Value};
use genos_load::Pcm;

use crate::{echo_walls, elapsed, summary, RATE};

pub fn run() -> Result<Value, String> {
    let walls = echo_walls();
    let barriers = walls.map(|s| s.barrier);
    let scene = AcousticScene::new(&walls)?;
    let pcm = Pcm {
        sample_rate: RATE,
        channels: 1,
        samples: (0..480_i16).map(|i| 4 * i - 960).collect(),
    };
    let sources: Vec<_> = (0..32_u16)
        .map(|i| Source {
            pcm: &pcm,
            position: Vec3::new(2.5 + f32::from(i) * 0.025, 0.0, -4.0),
            velocity: Vec3::ZERO,
            looping: true,
            positional: true,
            bus: Bus::World,
            transmission: None,
        })
        .collect();
    let listener = Listener {
        position: Vec3::ZERO,
        facing: -Vec3::Z,
        velocity: Vec3::ZERO,
    };
    let mut paths = sources
        .iter()
        .map(|s| scene.trace(s.position, &listener))
        .collect::<Result<Vec<_>, _>>()?;
    if paths.iter().any(|p| p.arrivals().len() != 5) {
        return Err("expected five paths per voice".into());
    }
    let mut voices: Vec<_> = paths.iter().map(Propagation::new).collect();
    let mut acc = [0.0; 960];
    let mut stereo = [0; 960];
    let mut direct = Vec::new();
    let mut build = Vec::new();
    let mut mix = Vec::new();
    for n in 0..140 {
        let start = Instant::now();
        mix_into(&mut acc, black_box(&sources), &listener, &barriers, RATE);
        quantize_into(&acc, &mut stereo);
        let low = elapsed(start);
        if black_box(&stereo).iter().all(|s| *s == 0) {
            return Err("silent baseline".into());
        }
        let start = Instant::now();
        for (s, p) in sources.iter().zip(&mut paths) {
            *p = scene.trace(black_box(s.position), &listener)?;
        }
        let trace = elapsed(start);
        let start = Instant::now();
        acc.fill(0.0);
        for (voice, path) in voices.iter_mut().zip(&paths) {
            voice.update(path);
            voice.mix_into(&mut acc, &pcm, true, 1.0, RATE);
        }
        quantize_into(&acc, &mut stereo);
        let high = elapsed(start);
        if n >= 40 {
            if black_box(&stereo).iter().all(|s| *s == 0) {
                return Err("silent propagation mix".into());
            }
            direct.push(low);
            build.push(trace);
            mix.push(high);
        }
    }
    Ok(object([
        ("voices", int(32)),
        ("paths", int(160)),
        ("frames_per_mix", int(480)),
        ("baseline_mix_us", summary(direct)),
        ("trace_us", summary(build)),
        ("mix_us", summary(mix)),
    ]))
}
