//! From a state and a time to a value per role and a rigid transform per bone.
//!
//! The state holds the current action and its start tick; everything here is
//! derived from those, so a client draws the same mechanism from the
//! replicated state without its own timeline.

use crate::mechanism::{Mechanism, Motion, Role, RoleRig};
use crate::state::{Action, Bolt, WeaponState};

/// A rigid transform: `p -> rot * p + trans`. `rot` is a unit quaternion `[x, y, z, w]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rigid {
    pub rot: [f64; 4],
    pub trans: [f64; 3],
}

impl Rigid {
    pub const IDENTITY: Rigid = Rigid { rot: [0.0, 0.0, 0.0, 1.0], trans: [0.0; 3] };

    /// Move a point.
    #[must_use]
    pub fn apply(&self, p: [f64; 3]) -> [f64; 3] {
        let r = rotate(self.rot, p);
        [r[0] + self.trans[0], r[1] + self.trans[1], r[2] + self.trans[2]]
    }

    /// Turn a direction (no translation).
    #[must_use]
    pub fn turn(&self, d: [f64; 3]) -> [f64; 3] {
        rotate(self.rot, d)
    }

    /// The dual quaternion `(real, dual)`, `[x, y, z, w]` each, as the skinning shaders take it.
    #[must_use]
    #[expect(clippy::many_single_char_names, reason = "vector and quaternion algebra in its usual letters")]
    pub fn dual_quat(&self) -> [[f64; 4]; 2] {
        let [x, y, z, w] = self.rot;
        let [tx, ty, tz] = self.trans;
        // dual = 0.5 * (t, 0) * rot
        let h = 0.5;
        let d = [h * tx * w + h * ty * z - h * tz * y, h * ty * w + h * tz * x - h * tx * z, h * tz * w + h * tx * y - h * ty * x, -h * (tx * x + ty * y + tz * z)];
        [self.rot, d]
    }
}

#[expect(clippy::many_single_char_names, reason = "vector and quaternion algebra in its usual letters")]
fn rotate(q: [f64; 4], p: [f64; 3]) -> [f64; 3] {
    let [x, y, z, w] = q;
    let c = [y * p[2] - z * p[1] + w * p[0], z * p[0] - x * p[2] + w * p[1], x * p[1] - y * p[0] + w * p[2]];
    [p[0] + 2.0 * (y * c[2] - z * c[1]), p[1] + 2.0 * (z * c[0] - x * c[2]), p[2] + 2.0 * (x * c[1] - y * c[0])]
}

/// The transform of `rig` at `value`, from the modelled rest.
#[must_use]
pub fn rig_transform(rig: &RoleRig, value: f64) -> Rigid {
    let d = value - rig.rest;
    match rig.motion {
        Motion::Slide => Rigid { rot: Rigid::IDENTITY.rot, trans: [rig.axis[0] * d, rig.axis[1] * d, rig.axis[2] * d] },
        Motion::Turn => {
            let half = d.to_radians() * 0.5;
            let s = half.sin();
            let rot = [rig.axis[0] * s, rig.axis[1] * s, rig.axis[2] * s, half.cos()];
            let r = rotate(rot, rig.pivot);
            Rigid { rot, trans: [rig.pivot[0] - r[0], rig.pivot[1] - r[1], rig.pivot[2] - r[2]] }
        }
    }
}

/// The end of the travel away from rest: open, pulled, pressed, out.
#[must_use]
pub fn full(rig: &RoleRig) -> f64 {
    if (rig.rest - rig.travel[0]).abs() <= (rig.rest - rig.travel[1]).abs() {
        rig.travel[1]
    } else {
        rig.travel[0]
    }
}

fn share_to_value(rig: &RoleRig, share: f64) -> f64 {
    rig.rest + (full(rig) - rig.rest) * share
}

fn clamp01(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

fn smooth(x: f64) -> f64 {
    let x = clamp01(x);
    x * x * (3.0 - 2.0 * x)
}

/// The cycled part's share of its full travel through one shot, `u` the
/// share of the cycle time: out fast (ease out), a dwell at the rear, back
/// under the spring (ease in) to `end` (0, or the lock's share).
#[must_use]
pub fn cycle_share(mech: &Mechanism, u: f64, end: f64) -> f64 {
    let c = &mech.cycle;
    if u <= 0.0 {
        0.0
    } else if u < c.back {
        let x = u / c.back;
        1.0 - (1.0 - x) * (1.0 - x)
    } else if u < c.dwell {
        1.0
    } else {
        let x = clamp01((u - c.dwell) / (1.0 - c.dwell));
        1.0 + (end - 1.0) * x * x
    }
}

/// The share a hand pulls the charging handle or slide through a rack.
fn pull_share(u: f64) -> f64 {
    if u < 0.55 {
        smooth(u / 0.55)
    } else if u < 0.65 {
        1.0
    } else {
        let x = clamp01((u - 0.65) / 0.12);
        1.0 - x * x
    }
}

/// The value of every rigged role at `now` seconds. `overrides` set a role's
/// own value (a slider), before followers take theirs.
#[must_use]
pub fn role_values(mech: &Mechanism, state: &WeaponState, now: f64, overrides: &[(Role, f64)]) -> Vec<(Role, f64)> {
    values(mech, state, now, overrides, true)
}

/// As [`role_values`], without holding each value inside its travel: the
/// travel gate reads these.
#[must_use]
pub fn role_values_unclamped(mech: &Mechanism, state: &WeaponState, now: f64, overrides: &[(Role, f64)]) -> Vec<(Role, f64)> {
    values(mech, state, now, overrides, false)
}

fn hold_in(rig: &RoleRig, value: f64, clamp: bool) -> f64 {
    if clamp {
        value.clamp(rig.travel[0], rig.travel[1])
    } else {
        value
    }
}

fn values(mech: &Mechanism, state: &WeaponState, now: f64, overrides: &[(Role, f64)], clamp: bool) -> Vec<(Role, f64)> {
    let locked = state.bolt == Bolt::LockedBack;
    let cyc = mech.rig(mech.cycles);
    let lock_share = cyc.map_or(0.0, |r| {
        let span = full(r) - r.rest;
        if span.abs() > 1e-12 { (mech.lock_value - r.rest) / span } else { 0.0 }
    });
    let action = state.current.and_then(|c| {
        let seconds = c.action.seconds(mech);
        let u = (now - f64::from(c.start) / f64::from(mech.tick_hz)) / seconds;
        (0.0..1.0).contains(&u).then_some((c, u))
    });
    let mut values: Vec<(Role, f64)> = mech
        .roles
        .iter()
        .map(|rig| {
            let role = rig.role;
            let steady = if (role == Role::Magazine && state.mag.is_none()) || (role == Role::BoltCatch && locked) || (role == Role::EjectionPortCover && state.port_open) {
                1.0
            } else if role == mech.cycles && locked {
                lock_share
            } else {
                0.0
            };
            let mut share = steady;
            if let Some((c, u)) = action {
                let hold = if c.from_locked { lock_share } else { 0.0 };
                let end = if c.to_locked { lock_share } else { 0.0 };
                share = match c.action {
                    Action::Fire if role == mech.cycles => cycle_share(mech, u, end),
                    Action::Fire | Action::DryFire if role == Role::Trigger => {
                        if u < 0.8 { 1.0 } else { 1.0 - (u - 0.8) / 0.2 }
                    }
                    Action::Fire if role == Role::Hammer => {
                        let back = mech.cycle.back;
                        if u < 0.08 { u / 0.08 } else if u < back { 1.0 - (u - 0.08) / (back - 0.08) } else { 0.0 }
                    }
                    Action::DryFire if role == Role::Hammer => clamp01(u / 0.3),
                    Action::Rack if role == mech.pulls && role == mech.cycles => pull_share(u).max(if u < 0.65 { hold } else { end }),
                    Action::Rack if role == mech.pulls => pull_share(u),
                    Action::Rack if role == mech.cycles => {
                        if u < 0.65 { hold } else { end }
                    }
                    Action::Rack if role == Role::BoltCatch => f64::from(u8::from(if u < 0.65 { c.from_locked } else { c.to_locked })),
                    Action::MagOut if role == Role::MagRelease => {
                        if u < 0.35 { 1.0 } else { 1.0 - clamp01((u - 0.35) / 0.1) }
                    }
                    Action::MagOut if role == Role::Magazine => {
                        let x = clamp01((u - 0.15) / 0.85);
                        x * x
                    }
                    Action::MagIn if role == Role::Magazine => 1.0 - smooth(u / 0.85),
                    Action::BoltCatchRelease if role == Role::BoltCatch => 1.0 - clamp01(u / 0.25),
                    Action::BoltCatchRelease if role == mech.cycles => {
                        let x = clamp01((u - 0.3) / 0.25);
                        hold * (1.0 - x * x)
                    }
                    Action::Fire | Action::DryFire | Action::Rack | Action::MagOut | Action::MagIn | Action::BoltCatchRelease => share,
                };
            }
            let mut value = share_to_value(rig, share);
            if rig.role == Role::Selector {
                value = mech.detents.get(usize::from(state.selector)).map_or(rig.rest, |d| d.value);
            }
            if let Some((_, v)) = overrides.iter().find(|(r, _)| *r == rig.role) {
                value = *v;
            }
            (rig.role, hold_in(rig, value, clamp))
        })
        .collect();
    // Followers, in data order: a follower of a follower comes after its leader.
    for rig in &mech.roles {
        let Some(f) = &rig.follows else { continue };
        let leader = values.iter().find(|(r, _)| *r == f.role).map_or(0.0, |(_, v)| *v);
        let led = f.eval(leader);
        if let Some(entry) = values.iter_mut().find(|(r, _)| *r == rig.role) {
            let away = full(rig) >= rig.rest;
            let moved = if away { entry.1.max(led) } else { entry.1.min(led) };
            entry.1 = hold_in(rig, moved, clamp);
        }
    }
    values
}

/// Each rigged bone's transform for `values`.
#[must_use]
pub fn bone_transforms(mech: &Mechanism, values: &[(Role, f64)]) -> Vec<(String, Rigid)> {
    mech.roles
        .iter()
        .map(|rig| {
            let v = values.iter().find(|(r, _)| *r == rig.role).map_or(rig.rest, |(_, v)| *v);
            (rig.bone.clone(), rig_transform(rig, v))
        })
        .collect()
}
