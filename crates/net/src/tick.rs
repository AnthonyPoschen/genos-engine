//! The fixed simulation tick, driven by real frame `dt`.

use std::time::Duration;

use crate::SIM_HZ;

const NANOS: u128 = 1_000_000_000;

/// Turns real frame time into whole 1/60 s ticks.
///
/// The remainder is kept exactly in `nanoseconds x SIM_HZ`, so ten frames of
/// 25 ms are fifteen ticks with no rounding drift. A long frame runs at most
/// `max_ticks_per_frame` ticks; the rest is dropped and counted in
/// [`TickClock::ticks_behind`].
#[derive(Clone, Debug)]
pub struct TickClock {
    remainder: u128,
    tick: u32,
    max_ticks_per_frame: u32,
    behind: u64,
}

impl TickClock {
    /// A clock at tick 0 that runs at most `max_ticks_per_frame` per frame.
    #[must_use]
    pub const fn new(max_ticks_per_frame: u32) -> Self {
        Self {
            remainder: 0,
            tick: 0,
            max_ticks_per_frame,
            behind: 0,
        }
    }

    /// Add one frame of real time. Returns the ticks to run now.
    pub fn advance(&mut self, dt: Duration) -> u32 {
        self.remainder += dt.as_nanos() * u128::from(SIM_HZ);
        let due = self.remainder / NANOS;
        self.remainder %= NANOS;
        let cap = u128::from(self.max_ticks_per_frame);
        let run = due.min(cap);
        if due > cap {
            self.behind += u64::try_from(due - cap).unwrap_or(u64::MAX);
        }
        let run = u32::try_from(run).unwrap_or(self.max_ticks_per_frame);
        self.tick = self.tick.wrapping_add(run);
        run
    }

    /// Ticks run since the clock started.
    #[must_use]
    pub const fn tick(&self) -> u32 {
        self.tick
    }

    /// Ticks dropped because a frame was longer than the cap allows.
    #[must_use]
    pub const fn ticks_behind(&self) -> u64 {
        self.behind
    }

    /// Fraction of the next tick already elapsed, 0 to 1. Interpolation uses it.
    #[must_use]
    pub fn alpha(&self) -> f64 {
        let part = u64::try_from(self.remainder).unwrap_or(0);
        let whole = 1_000_000_000_u32;
        crate::i64_to_f64(i64::try_from(part).unwrap_or(0)) / f64::from(whole)
    }
}
