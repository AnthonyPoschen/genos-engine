//! Owned-body prediction: step on local input now, and when the server's
//! snapped pose for tick `T` differs from the prediction at `T` (bit for bit),
//! restore the server pose and replay the inputs after `T`.

use crate::body::step;
use crate::{InputFrame, NetBody, PREDICT_HISTORY};

#[derive(Clone, Copy, Debug)]
struct Slot {
    tick: u32,
    input: InputFrame,
    body: NetBody,
}

/// What one reconcile did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reconcile {
    /// The prediction at `T` had the server's bits.
    pub matched: bool,
    /// Distance from the prediction at `T` to the server pose, in mm.
    pub error_mm: f64,
    /// Ticks replayed after the restore.
    pub replayed: u32,
    /// The tick was not in the ring (too old or never predicted).
    pub missing: bool,
}

/// The owned body's prediction ring (`PREDICT_HISTORY` ticks).
#[derive(Clone, Debug)]
pub struct Prediction {
    ring: Vec<Option<Slot>>,
    body: NetBody,
    tick: u32,
    replay: bool,
}

impl Prediction {
    /// Start from the server's `body` at `tick`.
    #[must_use]
    pub fn new(tick: u32, body: NetBody) -> Self {
        Self {
            ring: vec![None; PREDICT_HISTORY],
            body,
            tick,
            replay: true,
        }
    }

    /// Turn the restore and replay off. Only the debug binary's knock-out
    /// check uses it, to prove the tests see the difference.
    pub fn set_replay(&mut self, on: bool) {
        self.replay = on;
    }

    fn slot_of(tick: u32) -> usize {
        usize::try_from(tick).unwrap_or(0) % PREDICT_HISTORY
    }

    /// Step the body under `input` (for tick `input.tick`) and store it.
    pub fn step(&mut self, input: InputFrame) -> NetBody {
        self.body = step(&self.body, &input);
        self.tick = input.tick;
        if let Some(slot) = self.ring.get_mut(Self::slot_of(input.tick)) {
            *slot = Some(Slot {
                tick: input.tick,
                input,
                body: self.body,
            });
        }
        self.body
    }

    /// The predicted body now.
    #[must_use]
    pub const fn body(&self) -> NetBody {
        self.body
    }

    /// The newest predicted tick.
    #[must_use]
    pub const fn tick(&self) -> u32 {
        self.tick
    }

    /// The predicted body at `tick`, if the ring still holds it.
    #[must_use]
    pub fn at(&self, tick: u32) -> Option<NetBody> {
        self.ring
            .get(Self::slot_of(tick))
            .copied()
            .flatten()
            .filter(|s| s.tick == tick)
            .map(|s| s.body)
    }

    /// Compare the server pose at `tick` with the prediction; on a mismatch
    /// restore it and replay the stored inputs after `tick`.
    pub fn reconcile(&mut self, tick: u32, server: NetBody) -> Reconcile {
        if tick.wrapping_sub(self.tick) < 0x8000_0000 && tick != self.tick {
            // The server is ahead of the prediction: nothing to compare.
            return Reconcile {
                missing: true,
                ..Reconcile::default()
            };
        }
        let Some(predicted) = self.at(tick) else {
            return Reconcile {
                missing: true,
                ..Reconcile::default()
            };
        };
        let error_mm = predicted.pos.distance_mm(server.pos);
        if predicted == server {
            return Reconcile {
                matched: true,
                error_mm,
                ..Reconcile::default()
            };
        }
        if !self.replay {
            return Reconcile {
                error_mm,
                ..Reconcile::default()
            };
        }
        let mut body = server;
        if let Some(slot) = self.ring.get_mut(Self::slot_of(tick)) {
            if let Some(s) = slot.as_mut() {
                s.body = server;
            }
        }
        let mut replayed = 0;
        let mut t = tick.wrapping_add(1);
        while t.wrapping_sub(self.tick.wrapping_add(1)) >= 0x8000_0000 {
            let at = Self::slot_of(t);
            let Some(Some(s)) = self.ring.get(at).copied() else {
                break;
            };
            if s.tick != t {
                break;
            }
            body = step(&body, &s.input);
            if let Some(Some(stored)) = self.ring.get_mut(at) {
                stored.body = body;
            }
            replayed += 1;
            t = t.wrapping_add(1);
        }
        self.body = body;
        Reconcile {
            matched: false,
            error_mm,
            replayed,
            missing: false,
        }
    }
}
