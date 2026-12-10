//! The replicated form of the weapon state, and client-side prediction with
//! reconciliation.
//!
//! The server owns the state. A client applies its own inputs at once
//! (predicted fire), keeps them until the server confirms a tick, then puts
//! the server's state back and applies the inputs after that tick again.

use crate::hands::{self, HandKind, HandSet};
use crate::mechanism::Mechanism;
use crate::state::{Action, Bolt, Chamber, Current, Event, HandAction, Outcome, WeaponState};

/// Bytes in one encoded state.
pub const STATE_BYTES: usize = 23;

fn chamber_byte(c: Chamber) -> u8 {
    match c {
        Chamber::Empty => 0,
        Chamber::Loaded => 1,
        Chamber::Spent => 2,
    }
}

fn chamber_of(b: u8) -> Result<Chamber, String> {
    match b {
        0 => Ok(Chamber::Empty),
        1 => Ok(Chamber::Loaded),
        2 => Ok(Chamber::Spent),
        _ => Err(format!("chamber byte {b}")),
    }
}

const ACTIONS: [Action; 6] = [Action::Fire, Action::DryFire, Action::Rack, Action::MagOut, Action::MagIn, Action::BoltCatchRelease];

/// The state as bytes: the magazine, chamber, bolt, selector, flags, the
/// current action and its start tick, the shot count, and the hand action
/// (kind, start tick, flags).
#[must_use]
pub fn encode(s: &WeaponState) -> [u8; STATE_BYTES] {
    let mut out = [0u8; STATE_BYTES];
    out[0..2].copy_from_slice(&s.mag.unwrap_or(u16::MAX).to_le_bytes());
    out[2] = chamber_byte(s.chamber);
    out[3] = u8::from(s.bolt == Bolt::LockedBack);
    out[4] = s.selector;
    out[5] = u8::from(s.port_open) | (u8::from(s.trigger_reset) << 1);
    match s.current {
        None => out[6] = u8::MAX,
        Some(c) => {
            out[6] = ACTIONS.iter().position(|a| *a == c.action).and_then(|i| u8::try_from(i).ok()).unwrap_or(u8::MAX);
            out[7..11].copy_from_slice(&c.start.to_le_bytes());
            out[11] = u8::from(c.from_locked) | (u8::from(c.to_locked) << 1);
            out[12] = chamber_byte(c.ejected);
        }
    }
    out[13..17].copy_from_slice(&s.shots.to_le_bytes());
    match s.hand {
        None => out[17] = u8::MAX,
        Some(h) => {
            out[17] = HandKind::ALL.iter().position(|k| *k == h.kind).and_then(|i| u8::try_from(i).ok()).unwrap_or(u8::MAX);
            out[18..22].copy_from_slice(&h.start.to_le_bytes());
            out[22] = u8::from(h.had_mag) | (u8::from(h.then_rack) << 1);
        }
    }
    out
}

/// The state from its bytes.
///
/// # Errors
/// A byte is out of range.
pub fn decode(b: &[u8; STATE_BYTES]) -> Result<WeaponState, String> {
    let mag = u16::from_le_bytes([b[0], b[1]]);
    let current = if b[6] == u8::MAX {
        None
    } else {
        let action = *ACTIONS.get(usize::from(b[6])).ok_or_else(|| format!("action byte {}", b[6]))?;
        Some(Current {
            action,
            start: u32::from_le_bytes([b[7], b[8], b[9], b[10]]),
            from_locked: b[11] & 1 != 0,
            to_locked: b[11] & 2 != 0,
            ejected: chamber_of(b[12])?,
        })
    };
    Ok(WeaponState {
        mag: (mag != u16::MAX).then_some(mag),
        chamber: chamber_of(b[2])?,
        bolt: if b[3] == 0 { Bolt::Forward } else { Bolt::LockedBack },
        selector: b[4],
        port_open: b[5] & 1 != 0,
        trigger_reset: b[5] & 2 != 0,
        current,
        shots: u32::from_le_bytes([b[13], b[14], b[15], b[16]]),
        hand: if b[17] == u8::MAX {
            None
        } else {
            Some(HandAction {
                kind: *HandKind::ALL.get(usize::from(b[17])).ok_or_else(|| format!("hand byte {}", b[17]))?,
                start: u32::from_le_bytes([b[18], b[19], b[20], b[21]]),
                had_mag: b[22] & 1 != 0,
                then_rack: b[22] & 2 != 0,
            })
        },
    })
}

/// FNV-1a over the encoded state: equal hashes mean equal states.
#[must_use]
pub fn hash(s: &WeaponState) -> u64 {
    encode(s).iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

/// A client's predicted weapon.
#[derive(Clone, Debug)]
pub struct Predictor {
    pub confirmed: WeaponState,
    pub confirmed_tick: u32,
    /// Inputs after the confirmed tick, oldest first.
    pub pending: Vec<(u32, Event)>,
    pub predicted: WeaponState,
    /// The last tick the prediction stepped to.
    pub now: u32,
}

impl Predictor {
    #[must_use]
    pub fn new(state: WeaponState, tick: u32) -> Self {
        Predictor { confirmed: state, confirmed_tick: tick, pending: Vec::new(), predicted: state, now: tick }
    }

    /// Apply a local input at `tick` now (before that tick's markers), and
    /// keep it for reconciliation.
    pub fn input(&mut self, mech: &Mechanism, tick: u32, event: Event) -> Outcome {
        self.pending.push((tick, event));
        self.predicted.apply(mech, event, tick)
    }

    /// Step the prediction to `tick`: the hand action's events at its
    /// clip's markers ([`hands::advance`]).
    pub fn advance(&mut self, mech: &Mechanism, set: &HandSet, tick: u32) -> Vec<(u32, Event, Outcome)> {
        let out = hands::advance(&mut self.predicted, mech, set, self.now, tick);
        self.now = self.now.max(tick);
        out
    }

    /// The server's state after `tick` arrived: start from it and step to
    /// the prediction's tick again with the inputs after it
    /// ([`hands::run`]). Returns true when the prediction was wrong.
    pub fn reconcile(&mut self, mech: &Mechanism, set: &HandSet, server: WeaponState, tick: u32) -> bool {
        let before = self.predicted;
        self.confirmed = server;
        self.confirmed_tick = tick;
        self.pending.retain(|(t, _)| *t > tick);
        let mut s = server;
        let to = self.pending.iter().map(|(t, _)| *t).fold(self.now.max(tick), u32::max);
        hands::run(&mut s, mech, set, tick, to, &self.pending);
        self.predicted = s;
        before != s
    }
}
