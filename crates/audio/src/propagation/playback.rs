use genos_load::Pcm;
use genos_math::f32_from_f64;

use super::{Arrival, Paths, Vec3, MAX_ECHOES, MAX_PATHS, POLES};
use crate::mix::{f64_from_usize, read_pair};
use crate::modulation::{Modulation, PitchHistory, Playhead};
use crate::{Bus, Source};

const SLOTS: usize = MAX_PATHS + MAX_ECHOES;

/// One resident voice. Use the same device rate throughout its lifetime.
#[derive(Clone, Copy)]
pub struct Propagation {
    taps: [Option<Tap>; SLOTS],
    frame: f64,
    emitted: bool,
}

impl Propagation {
    #[must_use]
    pub fn new(paths: &Paths) -> Self {
        let mut voice = Self {
            taps: [None; SLOTS],
            frame: 0.0,
            emitted: false,
        };
        voice.update(paths);
        voice
    }

    /// Loops track moving paths. A one-shot keeps its routes and travel times after emission.
    pub fn update(&mut self, paths: &Paths) {
        for tap in self.taps.iter_mut().flatten() {
            tap.retiring = !self.emitted;
        }
        for path in paths.arrivals() {
            if let Some(tap) = self
                .taps
                .iter_mut()
                .flatten()
                .find(|t| t.path.route == path.route)
            {
                let seconds = tap.path.seconds;
                tap.path = *path;
                if self.emitted {
                    tap.path.seconds = seconds;
                }
                tap.retiring = false;
            }
        }
        if self.emitted {
            return;
        }
        for path in paths.arrivals() {
            if self
                .taps
                .iter()
                .flatten()
                .any(|t| t.path.route == path.route)
            {
                continue;
            }
            let index = self.taps.iter().position(Option::is_none).or_else(|| {
                self.taps
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| {
                        let tap = t.as_ref()?;
                        tap.retiring
                            .then_some((i, tap.left.abs() + tap.right.abs()))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| i)
            });
            if let Some(i) = index {
                self.taps[i] = Some(Tap::new(*path));
            }
        }
    }

    /// Add to interleaved stereo in PCM units. False means all arrivals have ended.
    pub fn mix_into(
        &mut self,
        acc: &mut [f32],
        pcm: &Pcm,
        looping: bool,
        gain: f32,
        rate: u32,
    ) -> bool {
        let mut constant = Modulation::new();
        constant.target(gain, 1.0, rate);
        self.mix_block(acc, pcm, looping, &mut constant, None, rate)
            .0
    }

    pub(crate) fn mix_modulated(
        &mut self,
        acc: &mut [f32],
        pcm: &Pcm,
        looping: bool,
        modulation: &mut Modulation,
        history: &mut PitchHistory,
        rate: u32,
    ) -> (bool, bool) {
        history.record(self.frame, modulation);
        self.mix_block(acc, pcm, looping, modulation, Some(history), rate)
    }

    fn mix_block(
        &mut self,
        acc: &mut [f32],
        pcm: &Pcm,
        looping: bool,
        modulation: &mut Modulation,
        history: Option<&PitchHistory>,
        rate: u32,
    ) -> (bool, bool) {
        if rate == 0 || pcm.sample_rate == 0 || !matches!(pcm.channels, 1 | 2) {
            return (false, false);
        }
        let frames = pcm.samples.len() / usize::from(pcm.channels);
        if frames == 0 {
            return (false, false);
        }
        let source = Source {
            pcm,
            looping,
            positional: true,
            bus: Bus::World,
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            transmission: None,
        };
        let input = Input {
            source,
            frames,
            modulation: *modulation,
            rate,
            frame: self.frame,
            step: f64::from(pcm.sample_rate) / f64::from(rate),
            slew: 1.0 - crate::poly::exp_f(-1_000.0 / f32_from_f64(f64::from(rate))),
        };
        let mut missed = false;
        for slot in &mut self.taps {
            if let Some(tap) = slot {
                if !tap.render(acc, &input, history, &mut missed) {
                    *slot = None;
                }
            }
        }
        if history.is_some() {
            modulation.advance(u32::try_from(acc.len() / 2).unwrap_or(u32::MAX));
        }
        self.emitted |= !looping && acc.len() >= 2;
        self.frame += f64_from_usize(acc.len() / 2);
        (self.taps.iter().any(Option::is_some), missed)
    }
}

struct Input<'a> {
    source: Source<'a>,
    frames: usize,
    modulation: Modulation,
    rate: u32,
    frame: f64,
    step: f64,
    slew: f32,
}

#[derive(Clone, Copy)]
struct Tap {
    path: Arrival,
    delay: Option<f64>,
    last: Playhead,
    left: f32,
    right: f32,
    poles: [f32; POLES + 1],
    history: [f32; POLES + 1],
    retiring: bool,
}

impl Tap {
    fn new(path: Arrival) -> Self {
        Self {
            path,
            delay: None,
            last: Playhead::default(),
            left: 0.0,
            right: 0.0,
            poles: [0.0; POLES + 1],
            history: [0.0; POLES + 1],
            retiring: false,
        }
    }

    fn render(
        &mut self,
        acc: &mut [f32],
        input: &Input<'_>,
        history: Option<&PitchHistory>,
        missed: &mut bool,
    ) -> bool {
        let target_delay = (f64::from(self.path.seconds) * f64::from(input.rate)).round();
        let gain = if self.retiring { 0.0 } else { self.path.gain };
        let left = self.path.pan.0 * gain;
        let right = self.path.pan.1 * gain;
        let poles = self.path.poles(input.rate);
        let mut modulation = input.modulation;
        let (initial_gain, _) = modulation.current();
        if self.delay.is_none() {
            self.poles = poles;
            if input.frame == 0.0 {
                self.left = left;
                self.right = right;
            }
        }
        let delay = self.delay.get_or_insert(target_delay);
        let mut frame = input.frame;
        let mut reader = history.map(|h| h.reader(self.last, frame - *delay - 0.5));
        let end = f64_from_usize(input.frames);
        for pair in acc.as_chunks_mut::<2>().0 {
            let shift = (target_delay - *delay) * f64::from(input.slew) * 0.0625;
            *delay += shift.clamp(-0.5, 0.5);
            self.left += input.slew * (left - self.left);
            self.right += input.slew * (right - self.right);
            if self.retiring && self.left.abs() + self.right.abs() < 1.0e-7 {
                return false;
            }
            let volume = if reader.is_some() {
                modulation.next().0
            } else {
                initial_gain
            };
            let age = frame - *delay;
            frame += 1.0;
            if age < 0.0 {
                self.poles = poles;
                continue;
            }
            let cursor = match &mut reader {
                Some(timeline) => timeline.position(age, &mut self.last, missed),
                None => age,
            } * input.step;
            let mut sample = if !input.source.looping && cursor >= end {
                if self.history.iter().all(|x| x.abs() < 1.0e-5) {
                    return false;
                }
                0.0
            } else {
                read_pair(&input.source, cursor, input.frames).0
            };
            for ((pole, state), target) in self.poles.iter_mut().zip(&mut self.history).zip(poles) {
                *pole += input.slew * (target - *pole);
                sample += *pole * (*state - sample);
                *state = sample;
            }
            pair[0] += sample * self.left * volume;
            pair[1] += sample * self.right * volume;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Modulation, Pcm, PitchHistory, Propagation, Vec3};
    use crate::{AcousticScene, Barrier, Listener, Surface};

    const RATE: u32 = 48_000;

    fn two_paths(wall: f32) -> Result<Propagation, &'static str> {
        let mirror = Surface {
            id: 1,
            barrier: Barrier {
                min: Vec3::new(-wall - 0.25, -1.0, -1.0),
                max: Vec3::new(-wall, 1.0, 1.0),
                absorption: 0.0,
            },
            cutoff_hz: 0.0,
            reflection_hz: 0.0,
            reflection: 1.0,
        };
        let listener = Listener {
            facing: -Vec3::Z,
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
        };
        let paths = AcousticScene::new(&[mirror])?.trace(Vec3::X * 3.43, &listener)?;
        Ok(Propagation::new(&paths))
    }

    #[test]
    fn pitch_change_does_not_retime_an_echo_already_in_flight() -> Result<(), &'static str> {
        let mut pcm = Pcm {
            channels: 1,
            sample_rate: RATE,
            samples: vec![0; 4096],
        };
        pcm.samples[0] = 30_000;
        pcm.samples[240] = 30_000;
        for looping in [false, true] {
            let mut voice = two_paths(3.43)?;
            let mut controls = Modulation::new();
            let mut history = PitchHistory::new();
            let mut out = [[0.0_f32; 2]; 1920];
            for (block, pitch) in out.as_chunks_mut::<960>().0.iter_mut().zip([1.0, 2.0]) {
                controls.target(1.0, pitch, RATE);
                voice.mix_modulated(
                    block.as_flattened_mut(),
                    &pcm,
                    looping,
                    &mut controls,
                    &mut history,
                    RATE,
                );
            }
            let hits: Vec<_> = out
                .iter()
                .enumerate()
                .filter_map(|(i, [l, r])| (l.abs() + r.abs() > 100.0).then_some(i))
                .collect();
            assert_eq!(hits, [480, 720, 1440, 1680]);
        }
        Ok(())
    }

    #[test]
    fn expired_pitch_history_keeps_the_echo_continuous_and_recovers() -> Result<(), &'static str> {
        let pcm = Pcm {
            channels: 1,
            sample_rate: RATE,
            samples: (0..4096_i16).map(|i| 4 * i).collect(),
        };
        let mut voice = two_paths(1.715)?;
        let mut controls = Modulation::new();
        let mut history = PitchHistory::new();
        let mut out = [[0.0_f32; 2]; 1600];
        for (n, block) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let pitch = if n < 250 && n % 2 == 1 { 2.0 } else { 1.0 };
            controls.target(1.0, pitch, RATE);
            let (_, missed) = voice.mix_modulated(
                block.as_flattened_mut(),
                &pcm,
                true,
                &mut controls,
                &mut history,
                RATE,
            );
            if !(960..1500).contains(&(n * 4)) {
                assert!(!missed);
            } else if n * 4 < 1400 {
                assert!(missed);
            }
        }
        // At 6.86 m the left reflection advances by 4 to 8 source units per frame.
        for [a, b] in out[960..].array_windows::<2>() {
            let delta = (b[0] - a[0]) * 6.86;
            assert!((3.99..8.01).contains(&delta), "phase jump {delta}");
        }
        Ok(())
    }

    #[test]
    fn twice_speed_keeps_both_arrival_times_and_fades_both_paths_together(
    ) -> Result<(), &'static str> {
        let pcm = Pcm {
            channels: 1,
            sample_rate: RATE,
            samples: vec![30_000, 0, 0, 0, 0, 0, 0, 0],
        };
        let mut voice = two_paths(1.715)?;
        let mut controls = Modulation::new();
        let mut history = PitchHistory::new();
        controls.target(1.0, 2.0, RATE);
        let mut start = [[0.0; 2]; 960];
        voice.mix_modulated(
            start.as_flattened_mut(),
            &pcm,
            true,
            &mut controls,
            &mut history,
            RATE,
        );
        assert!(start[..480].iter().all(|[_, r]| r.abs() < 0.01));
        assert!(start.iter().all(|[l, _]| l.abs() < 0.01));
        assert!(start[480][1] > 8700.0);
        assert!(start[484][1] > 8700.0);

        let mut fade = [[0.0; 2]; 360];
        for block in fade.as_chunks_mut::<120>().0 {
            controls.target(0.0, 2.0, RATE);
            voice.mix_modulated(
                block.as_flattened_mut(),
                &pcm,
                true,
                &mut controls,
                &mut history,
                RATE,
            );
        }
        assert!(fade[0][0] > 4300.0);
        for channel in [0, 1] {
            assert!((fade[120][channel] / fade[0][channel] - 0.5).abs() < 0.001);
        }
        assert!(fade[240..].iter().flatten().all(|v| v.abs() < 0.01));
        Ok(())
    }
}
