//! Interpolation of bodies the client does not own: draw each one between the
//! two snapshots that bracket `now - interp_ticks`.

use std::collections::VecDeque;

use crate::snapshot::View;
use crate::{NetBody, NetId};

/// One sampled remote body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// Drawn position in metres.
    pub pos: [f64; 3],
    /// The render tick lies on a snapshot: this is that snapshot's body.
    pub exact: Option<NetBody>,
    /// No snapshot after the render tick holds the body: the last one is held.
    pub held: bool,
    /// Ticks between the two snapshots used.
    pub span: u32,
}

/// The render tick for a client at `now` (whole ticks plus `alpha`).
#[must_use]
pub fn render_tick(now: u32, alpha: f64, interp_ticks: u32) -> f64 {
    f64::from(now) + alpha - f64::from(interp_ticks)
}

/// Sample `id` at render tick `t` from `frames` (oldest first).
#[must_use]
pub fn sample(frames: &VecDeque<(u32, View)>, id: NetId, t: f64) -> Option<Sample> {
    let mut before: Option<(u32, NetBody)> = None;
    let mut after: Option<(u32, NetBody)> = None;
    for (tick, view) in frames {
        let Some(entry) = view.get(&id) else {
            continue;
        };
        let at = f64::from(*tick);
        if at <= t {
            before = Some((*tick, entry.body));
        } else if after.is_none() {
            after = Some((*tick, entry.body));
        }
    }
    match (before, after) {
        (Some((tick0, body0)), _) if (f64::from(tick0) - t).abs() < 1e-9 => Some(Sample {
            pos: body0.pos.to_f64(),
            exact: Some(body0),
            held: false,
            span: 0,
        }),
        (Some((tick0, body0)), Some((tick1, body1))) => {
            let blend = (t - f64::from(tick0)) / f64::from(tick1 - tick0);
            let (from, to) = (body0.pos.to_f64(), body1.pos.to_f64());
            Some(Sample {
                pos: [
                    from[0] + (to[0] - from[0]) * blend,
                    from[1] + (to[1] - from[1]) * blend,
                    from[2] + (to[2] - from[2]) * blend,
                ],
                exact: None,
                held: false,
                span: tick1 - tick0,
            })
        }
        (Some((_, only)), None) | (None, Some((_, only))) => Some(Sample {
            pos: only.pos.to_f64(),
            exact: None,
            held: true,
            span: 0,
        }),
        (None, None) => None,
    }
}
