use genos_audio::{AcousticScene, Barrier, Listener, Paths, Propagation, Surface, Vec3};
use genos_load::Pcm;

const RATE: u32 = 48_000;

fn listener() -> Listener {
    Listener {
        position: Vec3::ZERO,
        facing: -Vec3::Z,
        velocity: Vec3::ZERO,
    }
}

fn wall(id: u32, x: f32) -> Surface {
    Surface {
        id,
        barrier: Barrier {
            min: Vec3::new(x, -4.0, -4.0),
            max: Vec3::new(x + x.signum(), 4.0, 4.0),
            absorption: 0.0,
        },
        cutoff_hz: 0.0,
        reflection: 0.75,
        reflection_hz: 0.0,
    }
}

fn render(paths: &Paths, samples: Vec<i16>, looping: bool, frames: usize) -> Vec<f32> {
    let mut state = Propagation::new(paths);
    let mut out = vec![0.0; frames * 2];
    let pcm = Pcm {
        sample_rate: RATE,
        channels: 1,
        samples,
    };
    for quantum in out.chunks_mut(960) {
        if !state.mix_into(quantum, &pcm, looping, 1.0, RATE) {
            break;
        }
    }
    out
}

#[test]
fn one_impulse_reaches_the_listener_then_returns_from_each_wall_twice() -> Result<(), &'static str>
{
    let walls = [wall(1, -10.0), wall(2, 10.0)];
    let paths = AcousticScene::new(&walls)?.trace(Vec3::X * 2.0, &listener())?;
    let out = render(&paths, vec![24_000], false, 6400);
    let hits: Vec<_> = out
        .as_chunks::<2>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, s)| s[0].abs() + s[1].abs() > 0.01)
        .collect();
    // Path lengths in meters are 2, 18, 22, 38 and 42.
    assert_eq!(
        hits.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
        [280, 2519, 3079, 5318, 5878]
    );
    for ((_, sample), (channel, level)) in hits.iter().zip([
        (1, 12_000.0),
        (1, 1000.0),
        (0, 818.18),
        (0, 355.26),
        (1, 321.43),
    ]) {
        assert!(
            (sample[channel] - level).abs() < 0.1,
            "{sample:?} expected {level} on {channel}"
        );
        assert!(sample[1 - channel].abs() < 0.01);
    }
    Ok(())
}

#[test]
fn a_short_wall_muffles_the_direct_signal_but_an_echo_can_clear_it() -> Result<(), &'static str> {
    let mut screen = wall(1, 1.5);
    screen.barrier.min.z = -0.25;
    screen.barrier.max.z = 0.25;
    screen.barrier.absorption = std::f32::consts::LN_2;
    screen.cutoff_hz = 500.0;
    let mut rear = wall(2, 10.0);
    rear.barrier.min = Vec3::new(-1.0, -1.0, -4.0);
    rear.barrier.max = Vec3::new(5.0, 1.0, -3.0);
    let trace =
        |surfaces: &[Surface]| AcousticScene::new(surfaces)?.trace(Vec3::X * 4.0, &listener());
    let paths = trace(&[screen, rear])?;
    let filtered = render(&paths, vec![16_000], false, 2000);
    let direct: f32 = filtered[..2000]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|s| s[1])
        .sum();
    assert!((direct - 2000.0).abs() < 0.1);
    assert!(filtered[1121] > 100.0 && filtered[1121] < 150.0);
    assert!(filtered[2018] > 500.0 && filtered[2019] > 1000.0);
    screen.barrier.min.z = -5.0;
    let covered = render(&trace(&[screen, rear])?, vec![16_000], false, 2000);
    assert!(covered[2019] > 0.0 && covered[2019] < 50.0);
    rear.barrier.max.x = 1.0;
    assert_eq!(trace(&[screen, rear])?.arrivals().len(), 1);
    Ok(())
}

#[test]
fn every_wall_attenuates_and_the_four_lowest_poles_filter_the_clip() -> Result<(), &'static str> {
    let mut walls = [
        wall(1, 1.0),
        wall(2, 3.0),
        wall(3, 5.0),
        wall(4, 7.0),
        wall(5, 9.0),
    ];
    for (w, hz) in walls
        .iter_mut()
        .zip([5000.0, 1000.0, 4000.0, 2000.0, 3000.0])
    {
        w.cutoff_hz = hz;
        w.barrier.absorption = std::f32::consts::LN_2;
    }
    let paths = AcousticScene::new(&walls)?.trace(Vec3::X * 10.5, &listener())?;
    assert_eq!(
        paths.arrivals()[0].cutoffs_hz,
        [1000.0, 2000.0, 3000.0, 4000.0]
    );
    let low = render(&paths, vec![16_800], true, 2100);
    let high = render(&paths, vec![16_800, -16_800], true, 2100);
    assert!(low[..2938].iter().all(|x| *x == 0.0));
    assert!((low[4199] - 50.0).abs() < 0.1);
    assert!(high[4199].abs() < 0.1);
    Ok(())
}

#[test]
fn a_pose_update_cannot_replay_an_impulse_while_an_echo_is_in_flight() -> Result<(), &'static str> {
    let walls = [wall(1, -10.0)];
    let scene = AcousticScene::new(&walls)?;
    let mut voice = Propagation::new(&scene.trace(Vec3::X, &listener())?);
    let pcm = Pcm {
        sample_rate: RATE,
        channels: 1,
        samples: vec![10_000],
    };
    let mut out = vec![0.0; 7200];
    assert!(voice.mix_into(&mut out[..960], &pcm, false, 1.0, RATE));
    voice.update(&scene.trace(Vec3::X * 4.0, &listener())?);
    voice.update(&AcousticScene::new(&[])?.trace(Vec3::X * 4.0, &listener())?);
    voice.mix_into(&mut out[960..], &pcm, false, 1.0, RATE);
    let hits: Vec<_> = out
        .as_chunks::<2>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, pair)| pair[0].abs() + pair[1].abs() > 0.01)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(hits, [140, 2939]);
    Ok(())
}

#[test]
fn a_reflection_only_touches_the_surface() -> Result<(), &'static str> {
    let mut panel = wall(5, 41.0);
    panel.cutoff_hz = 600.0;
    let paths = AcousticScene::new(&[panel])?.trace(Vec3::ZERO, &listener())?;
    let echo = &paths.arrivals()[1];
    assert_eq!(echo.crossings, 0);
    assert!((echo.gain_at(8000.0, RATE) - 0.75 / 82.0).abs() < 1.0e-6);
    Ok(())
}

#[test]
fn a_wall_closed_during_flight_filters_the_first_arriving_sample() -> Result<(), &'static str> {
    let source = Vec3::X * 34.3;
    let mut voice = Propagation::new(&AcousticScene::new(&[])?.trace(source, &listener())?);
    let pcm = Pcm {
        sample_rate: RATE,
        channels: 1,
        samples: vec![24_000],
    };
    let mut out = vec![0.0; 10000];
    voice.mix_into(&mut out[..960], &pcm, false, 1.0, RATE);
    let mut door = wall(3, 5.0);
    door.cutoff_hz = 500.0;
    voice.update(&AcousticScene::new(&[door])?.trace(source, &listener())?);
    voice.mix_into(&mut out[960..], &pcm, false, 1.0, RATE);
    assert!(out[..9600].iter().all(|s| *s == 0.0));
    assert!(
        (43.0..45.0).contains(&out[9601]),
        "first sample {}",
        out[9601]
    );
    Ok(())
}
