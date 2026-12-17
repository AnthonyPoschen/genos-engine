use std::time::Instant;

use genos_audio::{quantize_into, AcousticScene, Medium, Paths, Propagation};
use genos_json::{float, object};
use genos_load::Pcm;
use genos_math::f32_from_f64;

use crate::{boat::Boat, elapsed, output, Capture, RATE};

const TICKS: usize = 360;
const FRAMES: usize = 800;

fn sounds() -> [Pcm; 2] {
    let mut engine = Vec::new();
    let mut propeller = Vec::new();
    let mut seed = 191_u32;
    let mut noise = 0.0;
    for i in 0..RATE {
        let t = f64::from(i) * std::f64::consts::TAU / f64::from(RATE);
        let shaft = 29.0 * t + 0.25 * (2.0 * t).sin();
        let firing = 3.0 * shaft + 0.1 * shaft.sin();
        let stroke = firing.sin()
            + 0.53 * (2.0 * firing).sin()
            + 0.26 * (5.0 * firing).sin()
            + 0.1 * (12.0 * firing).sin();
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        noise = 0.8 * noise + 0.2 * (f64::from(seed) / f64::from(u32::MAX) - 0.5);
        let blade = 2.0 * shaft;
        let wash = blade.sin() + 0.38 * (blade * 2.0).cos() + noise * (3.0 + 2.0 * blade.cos());
        engine.push(f32_from_f64(8500.0 * (stroke + noise)));
        propeller.push(f32_from_f64(10500.0 * wash));
    }
    [engine, propeller].map(|samples| {
        let mut pcm = Pcm {
            sample_rate: RATE,
            channels: 1,
            samples: vec![0; samples.len()],
        };
        quantize_into(&samples, &mut pcm.samples);
        pcm
    })
}

pub fn capture(name: &str, view: &str) -> Result<Capture, String> {
    let mut boat = Boat::new(name)?;
    let clips = sounds();
    let mut voices = [None, None];
    let mut capture = Capture::new(TICKS * FRAMES);
    let mut submerged = 0;
    for (tick, buffer) in capture
        .samples
        .as_chunks_mut::<{ 2 * FRAMES }>()
        .0
        .iter_mut()
        .enumerate()
    {
        let listener = boat.listener(view)?;
        let [engine, propeller] = boat.sources();
        let start = Instant::now();
        let surfaces = boat.surfaces();
        let scene = AcousticScene::new(&surfaces)?.with_world(boat.world());
        let paths = [
            scene.trace(engine, &listener)?,
            scene.trace(propeller, &listener)?,
        ];
        capture.trace_us.push(elapsed(start));
        if paths[0].listener_medium == Medium::Water {
            submerged += 1;
        }
        if matches!(tick, 0 | 60 | 90 | 120 | 168 | 180 | 240 | 270 | 300 | 359) {
            capture.snapshots.push(object([
                ("tick", output::number(tick)),
                ("seconds", float(boat.world().water_seconds)),
                ("engine_x", float(f64::from(engine.x))),
                ("listener_y", float(f64::from(listener.position.y))),
                (
                    "immersion",
                    float(
                        scene
                            .water_sample(listener.position)
                            .map_or(0.0, |s| f64::from(s.immersion)),
                    ),
                ),
                ("engine", output::snapshot(&paths[0])),
                ("propeller", output::snapshot(&paths[1])),
            ]));
        }
        let start = Instant::now();
        for ((voice, clip), path) in voices.iter_mut().zip(&clips).zip(&paths) {
            mix(voice, clip, path, buffer);
        }
        capture.mix_us.push(elapsed(start));
        boat.tick();
    }
    if view == "dip" && !(170..=190).contains(&submerged) {
        return Err(format!(
            "listener submerged for {submerged} of {TICKS} ticks"
        ));
    }
    for (i, pair) in capture
        .samples
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .enumerate()
    {
        let edge = i.min(TICKS * FRAMES - i - 1).min(2400);
        let fade = f32::from(u16::try_from(edge).unwrap_or(0)) / 2400.0;
        pair[0] *= fade;
        pair[1] *= fade;
    }
    Ok(capture)
}

fn mix(slot: &mut Option<Propagation>, clip: &Pcm, paths: &Paths, buffer: &mut [f32]) {
    let voice = slot.get_or_insert_with(|| Propagation::new(paths));
    voice.update(paths);
    voice.mix_into(buffer, clip, true, 2.0, RATE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use genos_audio::{Face, Route};
    use genos_json::Value;

    #[test]
    fn a_boat_passes_under_the_road_and_the_listener_hears_the_deck_and_hull() -> Result<(), String>
    {
        let mut boat = Boat::new("river")?;
        let initial = boat.sources()[0];
        assert!(initial.x < -6.0);
        for _ in 0..168 {
            boat.tick();
        }
        let [engine, propeller] = boat.sources();
        assert!(engine.x.abs() < 0.2 && engine.y < 9.0);
        let surfaces = boat.surfaces();
        let scene = AcousticScene::new(&surfaces)?.with_world(boat.world());
        let dip = boat.listener("dip")?;
        let paths = scene.trace(engine, &dip)?;
        assert_eq!(paths.source_medium, Medium::Air);
        assert_eq!(paths.listener_medium, Medium::Water);
        let direct = &paths.arrivals()[0];
        assert_eq!(direct.crossings, 1);
        let echo = paths
            .arrivals()
            .iter()
            .find(|p| {
                p.route
                    == Route::Bounce(Face {
                        surface: 9,
                        side: 2,
                    })
            })
            .ok_or("no return from the road underside")?;
        assert!(echo.seconds > direct.seconds && echo.direction.y > 0.95);
        let screw = scene.trace(propeller, &dip)?;
        assert_eq!(screw.source_medium, Medium::Water);
        assert!(screw.arrivals()[0].gain_at(1000.0, RATE) > direct.gain_at(1000.0, RATE) * 10.0);
        let on_deck = scene.trace(engine, &boat.listener("deck")?)?;
        assert_eq!(on_deck.arrivals()[0].crossings, 1);
        assert!(on_deck.arrivals().iter().any(|p| p.route
            == Route::Bounce(Face {
                surface: 10,
                side: 3
            })));
        for _ in 168..360 {
            boat.tick();
        }
        assert!(boat.sources()[0].x > 6.0);
        Ok(())
    }

    #[test]
    fn a_dive_replays_the_same_unclipped_stereo_passage() -> Result<(), String> {
        let (samples, metrics) = capture("ocean", "dip")?.finish("ocean-dip");
        assert_eq!(metrics.get("clipped").and_then(Value::as_i64), Some(0));
        let energy = |frames: &[i16]| {
            frames
                .as_chunks::<2>()
                .0
                .iter()
                .fold([0_i64; 2], |[l, r], s| {
                    [l + i64::from(s[0]).abs(), r + i64::from(s[1]).abs()]
                })
        };
        let first = energy(&samples[..96_000]);
        let last = energy(&samples[samples.len() - 96_000..]);
        assert!(first[0] > 2 * first[1] && last[1] > 2 * last[0]);
        let (_, replay) = capture("ocean", "dip")?.finish("ocean-dip");
        assert_eq!(
            metrics.get("sha256").and_then(Value::as_str),
            replay.get("sha256").and_then(Value::as_str)
        );
        Ok(())
    }
}
