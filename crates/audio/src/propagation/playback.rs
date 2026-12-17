use genos_load::Pcm;
use genos_math::f32_from_f64;

use super::{Arrival, Paths, Vec3, MAX_ECHOES, MAX_PATHS, POLES};
use crate::mix::{f64_from_usize, read_pair};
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
        if rate == 0 || pcm.sample_rate == 0 || !matches!(pcm.channels, 1 | 2) {
            return false;
        }
        let frames = pcm.samples.len() / usize::from(pcm.channels);
        if frames == 0 {
            return false;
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
            gain,
            rate,
            frame: self.frame,
            step: f64::from(pcm.sample_rate) / f64::from(rate),
            slew: 1.0 - crate::poly::exp_f(-1_000.0 / f32_from_f64(f64::from(rate))),
        };
        for slot in &mut self.taps {
            if let Some(tap) = slot {
                if !tap.render(acc, &input) {
                    *slot = None;
                }
            }
        }
        self.emitted |= !looping && acc.len() >= 2;
        self.frame += f64_from_usize(acc.len() / 2);
        self.taps.iter().any(Option::is_some)
    }
}

struct Input<'a> {
    source: Source<'a>,
    frames: usize,
    gain: f32,
    rate: u32,
    frame: f64,
    step: f64,
    slew: f32,
}

#[derive(Clone, Copy)]
struct Tap {
    path: Arrival,
    delay: Option<f64>,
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
            left: 0.0,
            right: 0.0,
            poles: [0.0; POLES + 1],
            history: [0.0; POLES + 1],
            retiring: false,
        }
    }

    fn render(&mut self, acc: &mut [f32], input: &Input<'_>) -> bool {
        let target_delay = (f64::from(self.path.seconds) * f64::from(input.rate)).round();
        let gain = if self.retiring { 0.0 } else { self.path.gain };
        let left = self.path.pan.0 * gain;
        let right = self.path.pan.1 * gain;
        let poles = self.path.poles(input.rate);
        if self.delay.is_none() {
            self.poles = poles;
            if input.frame == 0.0 {
                self.left = left;
                self.right = right;
            }
        }
        let delay = self.delay.get_or_insert(target_delay);
        let mut frame = input.frame;
        let end = f64_from_usize(input.frames);
        for pair in acc.as_chunks_mut::<2>().0 {
            let shift = (target_delay - *delay) * f64::from(input.slew) * 0.0625;
            *delay += shift.clamp(-0.5, 0.5);
            self.left += input.slew * (left - self.left);
            self.right += input.slew * (right - self.right);
            if self.retiring && self.left.abs() + self.right.abs() < 1.0e-7 {
                return false;
            }
            let cursor = (frame - *delay) * input.step;
            frame += 1.0;
            if cursor < 0.0 {
                self.poles = poles;
                continue;
            }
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
            pair[0] += sample * self.left * input.gain;
            pair[1] += sample * self.right * input.gain;
        }
        true
    }
}
