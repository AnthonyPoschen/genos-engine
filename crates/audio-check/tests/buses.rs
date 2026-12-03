//! The second package calls the bus mix. It does not copy it.

use genos_audio::{mix, mix_buses, Bus, BusGain, BusGains, Listener, Source, Vec3};
use genos_load::Pcm;

#[test]
fn music_gain_zero_is_the_world_level_and_half_gain_is_the_sum() {
    let world_pcm = constant(2_000);
    let music_pcm = constant(1_000);
    let world = steady(&world_pcm, Bus::World);
    let music = steady(&music_pcm, Bus::Music);
    let ear = Listener {
        position: Vec3::new(0.0, 1.0, 0.0),
        facing: Vec3::new(0.0, 0.0, -1.0),
        velocity: Vec3::ZERO,
    };
    let sources = [world, music];
    let silent = mix_buses(
        &sources,
        &ear,
        &[],
        48_000,
        8,
        BusGains::UNITY.set(Bus::Music, BusGain::SILENT),
    );
    assert!(silent.iter().all(|sample| *sample == 2_000));
    let half = mix_buses(
        &sources,
        &ear,
        &[],
        48_000,
        8,
        BusGains::UNITY.set(Bus::Music, BusGain::new(0.5)),
    );
    assert!(half.iter().all(|sample| *sample == 2_500));
    let unity = mix_buses(&sources, &ear, &[], 48_000, 8, BusGains::UNITY);
    assert_eq!(unity, mix(&sources, &ear, &[], 48_000, 8));
    assert!(unity.iter().all(|sample| *sample == 3_000));
}

fn constant(value: i16) -> Pcm {
    Pcm {
        sample_rate: 48_000,
        channels: 1,
        samples: vec![value; 32],
    }
}

fn steady(pcm: &Pcm, bus: Bus) -> Source<'_> {
    Source {
        pcm,
        position: Vec3::ZERO,
        velocity: Vec3::ZERO,
        looping: true,
        positional: false,
        bus,
        transmission: None,
    }
}
