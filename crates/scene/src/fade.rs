//! How an animator weight (a layer, a stance, an IK chain) moves to its target.
//!
//! `linear` steps the weight at a fixed rate: a full blend takes the blend
//! time, and the weight's speed jumps when the target changes. `smooth` eases
//! in and out: each move to a new target is a cubic from the weight and its
//! speed now to the target at rest, over the blend time times the distance.
//! The speed is continuous, also when the target changes mid-blend (the
//! segment then also has room to stop: half the blend time times the speed), so a
//! layer that enters on a parameter step does not kick the bones it moves.

use genos_json::Value;

/// The weight curve between targets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ease {
    #[default]
    Linear,
    Smooth,
}

/// The `ease` field of a layer, stance or IK chain: `"linear"` (the default) or `"smooth"`.
///
/// # Errors
///
/// Any other value.
pub fn ease_from(value: Option<&Value>, what: &str) -> Result<Ease, String> {
    match value.map(|v| v.as_str()) {
        None | Some(Some("linear")) => Ok(Ease::Linear),
        Some(Some("smooth")) => Ok(Ease::Smooth),
        Some(_) => Err(format!("{what}: ease is \"linear\" or \"smooth\"")),
    }
}

/// One weight on its way to a target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade {
    value: f32,
    /// Weight per second now.
    speed: f32,
    /// The smooth segment: start weight, end weight, start slope (weight per
    /// segment), length in seconds and the share done.
    from: f32,
    to: f32,
    slope: f32,
    length: f32,
    done: f32,
}

impl Fade {
    #[must_use]
    pub fn new(value: f32) -> Self {
        Self { value, speed: 0.0, from: value, to: value, slope: 0.0, length: 0.0, done: 1.0 }
    }

    #[must_use]
    pub fn value(&self) -> f32 {
        self.value
    }

    /// Advance `step` seconds toward `target`; `blend_in` is the time from 0
    /// to 1 when the target is higher, `blend_out` when it is lower.
    pub fn step(&mut self, target: f32, blend_in: f32, blend_out: f32, step: f32, ease: Ease) -> f32 {
        let time = if target > self.value { blend_in } else { blend_out };
        match ease {
            Ease::Linear => {
                let before = self.value;
                self.value = if time <= 0.0 { target } else if target > self.value { (self.value + step / time).min(target) } else { (self.value - step / time).max(target) };
                self.speed = if step > 0.0 { (self.value - before) / step } else { 0.0 };
            }
            Ease::Smooth => {
                if (target - self.to).abs() > 1e-6 {
                    // Room to stop first: a weight moving away from the new target turns back no harder than a full blend starts.
                    let length = time * ((target - self.value).abs() + self.speed.abs() * time * 0.5);
                    if length <= 0.0 {
                        *self = Self::new(target);
                        return target;
                    }
                    *self = Self { from: self.value, to: target, slope: self.speed * length, length, done: 0.0, ..*self };
                }
                if self.done < 1.0 && self.length > 0.0 {
                    self.done = (self.done + step / self.length).min(1.0);
                    let (value, rate) = hermite(self.from, self.slope, self.to, self.done);
                    self.value = value.clamp(0.0, 1.0);
                    self.speed = rate / self.length;
                } else {
                    self.value = self.to;
                    self.speed = 0.0;
                }
            }
        }
        self.value
    }
}

/// The cubic from `a` with slope `m` to `b` with slope 0 at share `t`, and its derivative by `t`.
fn hermite(a: f32, m: f32, b: f32, t: f32) -> (f32, f32) {
    let (t2, t3) = (t * t, t * t * t);
    let value = (2.0 * t3 - 3.0 * t2 + 1.0) * a + (t3 - 2.0 * t2 + t) * m + (-2.0 * t3 + 3.0 * t2) * b;
    let rate = (6.0 * t2 - 6.0 * t) * a + (3.0 * t2 - 4.0 * t + 1.0) * m + (-6.0 * t2 + 6.0 * t) * b;
    (value, rate)
}

#[cfg(test)]
mod tests {
    use super::{Ease, Fade};

    fn run(fade: &mut Fade, target: f32, ticks: u32) -> Vec<f32> {
        (0..ticks).map(|_| fade.step(target, 0.25, 0.25, 1.0 / 60.0, Ease::Smooth)).collect()
    }

    #[test]
    fn a_smooth_fade_reaches_its_target_in_the_blend_time_and_starts_and_ends_at_rest() {
        let mut fade = Fade::new(0.0);
        let w = run(&mut fade, 1.0, 15);
        assert!((w[14] - 1.0).abs() < 1e-5, "{w:?}");
        // A linear fade moves 1/15 on its first tick; the smooth one starts slower and stops slower.
        assert!(w[0] < 0.02 && 1.0 - w[13] < 0.02, "{w:?}");
    }

    #[test]
    fn a_smooth_fade_keeps_its_speed_when_the_target_turns_back_mid_blend() {
        let mut fade = Fade::new(0.0);
        let mut w = run(&mut fade, 1.0, 7);
        w.extend(run(&mut fade, 0.0, 30));
        let speeds: Vec<f32> = w.windows(2).map(|p| p[1] - p[0]).collect();
        let kick = speeds.windows(2).map(|s| (s[1] - s[0]).abs()).fold(0.0_f32, f32::max);
        // A linear fade turns back by 2/15 a tick; a restart from rest would drop the whole speed (about 0.1) in one tick.
        assert!(kick < 0.05, "speed change {kick} a tick: {w:?}");
        assert!(w.last().copied().unwrap_or(1.0).abs() < 1e-5, "{w:?}");
    }
}
