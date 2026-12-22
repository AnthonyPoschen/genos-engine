use super::Effects;

#[derive(Default, Clone, Copy)]
pub(super) struct Chain {
    hp: [f32; 2],
    lp: [f32; 2],
    z1: [f32; 2],
    z2: [f32; 2],
    slow: f32,
    fast: f32,
    reduction: f32,
    previous: Option<Effects>,
}
fn db(d: f32) -> f32 {
    10f32.powf(d / 20.)
}
fn coefficient(hz: f32) -> f32 {
    1. - (-std::f32::consts::TAU * hz / 48000.).exp()
}

impl Chain {
    pub fn bypassed(&self) -> bool {
        self.previous.unwrap_or_default().bypassed()
    }
    pub(super) fn run(
        &mut self,
        fx: Effects,
        buf: &mut [f32],
        side: Option<&[f32]>,
        envelope: &mut [f32],
        follow: bool,
    ) -> f32 {
        let prev = self.previous.replace(fx).unwrap_or(fx);
        if prev.bypassed() && fx.bypassed() {
            return 0.;
        }
        let mut high = coefficient(prev.high_hz);
        let mut low = if prev.low_hz == 0. {
            1.
        } else {
            coefficient(prev.low_hz)
        };
        let n = f32::from(u16::try_from(buf.len() / 2).unwrap_or(u16::MAX).max(1));
        let dh = (coefficient(fx.high_hz) - high) / n;
        let dl = ((if fx.low_hz == 0. {
            1.
        } else {
            coefficient(fx.low_hz)
        }) - low)
            / n;
        let (sin, cos) = (std::f32::consts::TAU * fx.eq_hz / 48000.).sin_cos();
        let a = db(fx.eq_db / 2.);
        let alpha = sin * 0.5;
        let norm = 1. / (1. + alpha / a);
        let (b0, b1, b2, a2) = (
            (1. + alpha * a) * norm,
            -2. * cos * norm,
            (1. - alpha * a) * norm,
            (1. - alpha / a) * norm,
        );
        let (attack, release) = fx.compressor.map_or((0., 0.), |c| {
            (
                1. - (-1. / (48. * c.attack_ms)).exp(),
                1. - (-1. / (48. * c.release_ms)).exp(),
            )
        });
        let mut max_red = 0f32;
        for (i, pair) in buf.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            high += dh;
            low += dl;
            for (ch, x) in pair.iter_mut().enumerate() {
                if fx.high_hz > 0. || prev.high_hz > 0. {
                    self.hp[ch] += high * (*x - self.hp[ch]);
                    *x -= self.hp[ch];
                }
                if fx.low_hz > 0. || prev.low_hz > 0. {
                    self.lp[ch] += low * (*x - self.lp[ch]);
                    *x = self.lp[ch];
                }
                if fx.eq_db != 0. {
                    let y = b0 * *x + self.z1[ch];
                    self.z1[ch] = b1 * (*x - y) + self.z2[ch];
                    self.z2[ch] = b2 * *x - a2 * y;
                    *x = y;
                }
            }
            let peak = pair[0].abs().max(pair[1].abs());
            let mut gain = 1.;
            if fx.transient != 0. {
                self.fast += 0.02 * (peak - self.fast);
                self.slow += 0.0006 * (peak - self.slow);
                gain += fx.transient * (self.fast - self.slow).max(0.) / (self.fast + 1.);
            }
            if let Some(c) = fx.compressor {
                if follow {
                    gain *= envelope[i];
                } else {
                    let key = side.map_or(peak, |s| s[i * 2].abs().max(s[i * 2 + 1].abs()));
                    let delta = 20. * (key.max(0.001) / 32767.).log10() - c.threshold_db;
                    let over = if delta.abs() < 0.5 * c.knee_db {
                        (delta + c.knee_db * 0.5).powi(2) / (2. * c.knee_db)
                    } else {
                        delta.max(0.)
                    };
                    let target = over * (1. - 1. / c.ratio);
                    self.reduction += (target - self.reduction)
                        * if target > self.reduction {
                            attack
                        } else {
                            release
                        };
                    max_red = max_red.max(self.reduction);
                    envelope[i] = db(c.makeup_db - self.reduction);
                    gain *= envelope[i];
                }
            }
            for x in pair {
                *x *= gain;
                if fx.drive > 0. {
                    *x = (*x * fx.drive / 32767.).tanh() * 32767. / fx.drive;
                }
            }
        }
        max_red
    }
}
