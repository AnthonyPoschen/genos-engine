//! Listener-relative headphone transfer and bounded, single-edge propagation.
use crate::{Listener, Vec3};

/// Audio frame offset for a one-shot path, before device latency.
#[must_use]
pub fn travel_frames(seconds: f32) -> u64 {
    u64::try_from(genos_math::floor_i32(f64::from(seconds) * 48000. + 0.5)).unwrap_or_default()
}

fn delay(frames: f32) -> usize {
    usize::try_from(genos_math::floor_i32(f64::from(frames))).unwrap_or_default()
}

/// Cutoff at the listener. Geometric spreading and broadband loss belong to
/// the path gain. These authored coefficients only affect high frequencies.
#[derive(Clone, Copy, Debug)]
pub enum Material {
    Timber,
    Glass,
    Masonry,
    Metal,
    Terrain,
}

#[derive(Clone, Copy, Debug)]
pub struct Transmission {
    depth: f32,
}

impl Transmission {
    #[must_use]
    pub fn air(metres: f32) -> Self {
        Self {
            depth: metres.max(0.) / 350.,
        }
    }
    pub fn cross(&mut self, material: Material, thickness_m: f32) {
        let density = match material {
            Material::Timber => 4.,
            Material::Glass => 8.,
            Material::Masonry => 6.,
            Material::Metal => 14.,
            Material::Terrain => 1.5,
        };
        self.depth += (thickness_m.max(0.) * density).sqrt();
    }
    #[must_use]
    pub fn cutoff_hz(self) -> f32 {
        (21000. / (1. + self.depth).powi(2)).max(250.)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Bend {
    pub point: Vec3,
    pub metres: f32,
    pub gain: f32,
    pub cutoff_hz: f32,
}

/// Test up to 16 candidate openings, corners or ridge points against the
/// current geometry. No clear pair of rays leaves direct transmission intact.
pub fn shortest_bend(
    source: Vec3,
    ear: Vec3,
    candidates: impl IntoIterator<Item = Vec3>,
    mut clear: impl FnMut(Vec3, Vec3) -> bool,
) -> Option<Bend> {
    let direct = (source - ear).length();
    let mut best: Option<Bend> = None;
    for point in candidates.into_iter().take(16) {
        let metres = (source - point).length() + (ear - point).length();
        if !metres.is_finite()
            || best.is_some_and(|path| path.metres <= metres)
            || !clear(source, point)
            || !clear(point, ear)
        {
            continue;
        }
        let extra = (metres - direct).max(0.);
        best = Some(Bend {
            point,
            metres,
            gain: 0.72 / (1. + extra).sqrt(),
            cutoff_hz: 12500. / (1. + extra).sqrt(),
        });
    }
    best
}

/// Analytic head model. No HRIR dataset is required. Delay, head shadow
/// and pinna notch are independent of pitch and distance attenuation.
#[derive(Clone, Copy)]
pub struct EarFilter {
    history: [f32; 64],
    index: usize,
    smooth: [f32; 2],
    alpha: [f32; 2],
    side: f32,
    started: bool,
}

impl Default for EarFilter {
    fn default() -> Self {
        Self {
            history: [0.; 64],
            index: 0,
            smooth: [0.; 2],
            alpha: [0.; 2],
            side: 0.,
            started: false,
        }
    }
}

impl EarFilter {
    pub fn process(
        &mut self,
        stereo: &mut [f32],
        listener: &Listener,
        position: Vec3,
        rate: u32,
        headphones: bool,
        transmission_hz: f32,
    ) {
        if rate == 0 || (!headphones && transmission_hz <= 0.) {
            return;
        }
        let rate = genos_math::f32_from_f64(f64::from(rate));
        let dir = (position - listener.position).normalize();
        let facing = listener.facing.normalize();
        let side = dir.dot(facing.cross(Vec3::Y)).clamp(-1., 1.);
        let rear = (-dir.dot(facing)).max(0.);
        let pinna = delay((5. - 2. * dir.y + 2. * rear).round());
        let target = [-1., 1.].map(|ear: f32| {
            let shadow = if headphones {
                20000. / (1. + 5. * (-side * ear).max(0.) + 1.6 * rear)
            } else {
                f32::MAX
            };
            let cutoff = if transmission_hz > 0. {
                transmission_hz.min(shadow)
            } else {
                shadow
            };
            1. - (-std::f32::consts::TAU * cutoff / rate).exp()
        });
        if !self.started {
            self.alpha = target;
            self.side = side;
            self.started = true;
        }
        let slew = (1. / (0.003 * rate)).min(1.);
        for pair in stereo.as_chunks_mut::<2>().0 {
            self.side += slew * (side - self.side);
            if headphones {
                // Recover mono from the equal-power speaker pan.
                self.history[self.index] = pair[0].hypot(pair[1]).copysign(pair[0] + pair[1]);
            }
            for (i, sample) in pair.iter_mut().enumerate() {
                if headphones {
                    let ipsi = if i == 0 { -self.side } else { self.side };
                    let lag = (0.00063 * rate * (-ipsi).max(0.)).min(31.);
                    let at = (self.index + 64 - delay(lag)) % 64;
                    let tap = |j: usize| {
                        self.history[j]
                            + lag.fract() * (self.history[(j + 63) % 64] - self.history[j])
                    };
                    *sample =
                        (tap(at) - 0.18 * tap((at + 64 - pinna) % 64)) * (0.5 + 0.32 * ipsi).sqrt();
                }
                self.alpha[i] += slew * (target[i] - self.alpha[i]);
                self.smooth[i] += self.alpha[i] * (*sample - self.smooth[i]);
                *sample = self.smooth[i];
            }
            self.index = (self.index + 1) % 64;
        }
    }
}
