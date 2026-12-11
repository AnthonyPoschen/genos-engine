//! The owned-body step: one tick of a walking body from one `InputFrame`.
//!
//! The server and the predicting client run the same function. It reads only
//! snapped values and snaps its result, so a step from the same body and the
//! same input gives the same bits on both. This is a kinematic stand-in for
//! the physics character contract (physics plan, owned-body prediction); the
//! physics crate's body replaces it when that contract lands.

use std::f64::consts::PI;

use crate::{InputFrame, NetBody, NetPos, NetVel, QuatQ, SIM_HZ};

/// Top speed in m/s (a running soldier).
pub const RUN_SPEED: f64 = 6.0;
/// Horizontal acceleration limit in m/s².
pub const ACCEL: f64 = 40.0;

/// Yaw of an input in radians.
#[must_use]
pub fn yaw_radians(yaw: i16) -> f64 {
    f64::from(yaw) * PI / 32_768.0
}

/// Pack the aim and the buttons into the body's state bits.
#[must_use]
pub fn pack_state(input: &InputFrame) -> u32 {
    let yaw = u32::from(u16::from_ne_bytes(input.yaw.to_ne_bytes()));
    let pitch = u32::from(u16::from_ne_bytes(input.pitch.to_ne_bytes()) >> 8);
    let buttons = u32::from(input.buttons & 0xff);
    yaw | (pitch << 16) | (buttons << 24)
}

/// Advance `body` by one tick under `input`.
#[must_use]
pub fn step(body: &NetBody, input: &InputFrame) -> NetBody {
    let dt = 1.0 / f64::from(SIM_HZ);
    let yaw = yaw_radians(input.yaw);
    let (s, c) = yaw.sin_cos();
    let mx = f64::from(input.move_x) / 127.0;
    let mz = f64::from(input.move_z) / 127.0;
    let len = (mx * mx + mz * mz).sqrt().max(1.0);
    let (mx, mz) = (mx / len, mz / len);
    let want = [(mx * c + mz * s) * RUN_SPEED, (mz * c - mx * s) * RUN_SPEED];
    let v = body.vel.to_f64();
    let mut dv = [want[0] - v[0], want[1] - v[2]];
    let dv_len = (dv[0] * dv[0] + dv[1] * dv[1]).sqrt();
    let limit = ACCEL * dt;
    if dv_len > limit {
        dv = [dv[0] * limit / dv_len, dv[1] * limit / dv_len];
    }
    let vel = NetVel::snap([v[0] + dv[0], 0.0, v[2] + dv[1]]);
    let nv = vel.to_f64();
    let p = body.pos.to_f64();
    NetBody {
        pos: NetPos::snap([p[0] + nv[0] * dt, p[1], p[2] + nv[2] * dt]),
        rot: QuatQ::from_yaw(yaw),
        vel,
        state: pack_state(input),
    }
}
