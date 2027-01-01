use crate::output::number;
use genos_audio::voice::VoiceMix;
use genos_json::{array, int, object, Value};

pub fn run() -> (Vec<i16>, Value) {
    let mut mix = VoiceMix::default();
    let mut pcm = Vec::new();
    let mut peaks = Vec::new();
    for packet in 0..33 {
        for (speaker, period) in [(1, 40_u16), (2, 20)] {
            if (speaker == 1 && packet < 20) || (speaker == 2 && (10..30).contains(&packet)) {
                let mut frame = [0.; 320];
                for (value, i) in frame.iter_mut().zip(0_u16..) {
                    *value = (std::f32::consts::TAU * f32::from(i % period) / f32::from(period))
                        .sin()
                        * 0.15;
                }
                mix.push(speaker, frame);
            }
        }
        let stereo = mix.render();
        let peak = stereo.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        peaks.push(int(i64::from(peak)));
        pcm.extend(stereo);
    }
    let metrics = object([
        ("stereo_frames", number(pcm.len() / 2)),
        ("peaks_per_20ms", array(peaks)),
    ]);
    (pcm, metrics)
}
