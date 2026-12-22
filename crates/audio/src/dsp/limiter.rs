/// Four phases of a Blackman-windowed sinc reconstruct intersample peaks.
/// The oldest contributing frame is still in the delay when the gain falls.
pub(super) struct Limiter {
    weights: [[f32; 16]; 3],
    delay: [[f32; 2]; 17],
    gain: f32,
    audition: [[f32; 2]; 17],
}
impl Default for Limiter {
    fn default() -> Self {
        let mut weights = [[0.; 16]; 3];
        for (phase, taps) in (1u16..).zip(&mut weights) {
            for (i, w) in (0u16..).zip(taps.iter_mut()) {
                let x = std::f32::consts::PI * (f32::from(i) - 7. - 0.25 * f32::from(phase));
                *w = x.sin() / x * (0.42 + 0.5 * (x / 8.).cos() + 0.08 * (x / 4.).cos());
            }
            let scale = taps.iter().sum::<f32>();
            for w in taps {
                *w /= scale;
            }
        }
        Self {
            weights,
            delay: [[0.; 2]; 17],
            gain: 1.,
            audition: [[0.; 2]; 17],
        }
    }
}
impl Limiter {
    pub(super) fn clear_audition(&mut self) {
        self.audition.fill([0.; 2]);
    }
    pub(super) fn run(&mut self, data: &mut [f32], ceiling: f32, monitor: &mut [f32]) -> f32 {
        if ceiling == 0. {
            return 0.;
        }
        let mut minimum = 1f32;
        let mut monitor = monitor.as_chunks_mut::<2>().0.iter_mut();
        for pair in data.as_chunks_mut::<2>().0 {
            self.delay.rotate_left(1);
            self.delay[16] = *pair;
            let mut peak = pair[0].abs().max(pair[1].abs());
            for taps in &self.weights {
                let mut v = [0.; 2];
                for (x, w) in self.delay[1..].iter().zip(taps) {
                    v[0] += x[0] * w;
                    v[1] += x[1] * w;
                }
                peak = peak.max(v[0].abs()).max(v[1].abs());
            }
            let bound = ceiling * 32767. * 0.985 / peak.max(0.001);
            self.gain = (self.gain + (1. - self.gain) / 3840.).min(bound);
            minimum = minimum.min(self.gain);
            *pair = self.delay[0].map(|x| x * self.gain);
            if let Some(selected) = monitor.next() {
                self.audition.rotate_left(1);
                self.audition[16] = *selected;
                *selected = self.audition[0].map(|x| x * self.gain);
            }
        }
        -20. * minimum.log10()
    }
}
