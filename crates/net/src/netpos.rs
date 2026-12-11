//! Lossless replicated poses: `NetPos` on a 2^-16 m grid, `NetVel` on a
//! 2^-16 m/s grid, and `QuatQ`, the smallest-three rotation.
//!
//! The server snaps a body to these grids at the end of every tick. The snapped
//! value is the body's state, so the client and the server hold the same bits.

use std::f64::consts::SQRT_2;

use genos_ecs::{push_bytes, take, Component, DecodeError};

use crate::bits::{BitReader, BitWriter};

/// Grid steps per metre: 2^16. One step is 15.3 µm.
pub const GRID_PER_M: f64 = 65_536.0;

/// A world cell is `2^CELL_SHIFT` grid steps on X and Z: 2^24 steps, 256 m.
pub const CELL_SHIFT: u32 = 24;

const CELL_MASK: i64 = (1 << CELL_SHIFT) - 1;

/// Convert an `i64` to the nearest `f64`. Exact when `|v| < 2^53`.
#[must_use]
pub fn i64_to_f64(v: i64) -> f64 {
    let hi = i32::try_from(v >> 32).unwrap_or(if v < 0 { i32::MIN } else { i32::MAX });
    let lo = u32::try_from(v & 0xffff_ffff).unwrap_or(0);
    f64::from(hi) * 4_294_967_296.0 + f64::from(lo)
}

/// Truncate a finite `f64` toward zero to an `i64`. Saturates; NaN is 0.
#[must_use]
pub fn f64_to_i64(x: f64) -> i64 {
    if x.is_nan() {
        return 0;
    }
    let bits = x.to_bits();
    let negative = bits >> 63 == 1;
    let biased = i32::try_from((bits >> 52) & 0x7ff).unwrap_or(0);
    if biased == 0 {
        return 0;
    }
    let exp = biased - 1075;
    let mantissa = (bits & ((1u64 << 52) - 1)) | (1u64 << 52);
    let magnitude = if exp > 10 {
        return if negative { i64::MIN } else { i64::MAX };
    } else if exp >= 0 {
        mantissa << exp
    } else if exp <= -53 {
        0
    } else {
        mantissa >> exp.unsigned_abs()
    };
    let magnitude = i64::try_from(magnitude).unwrap_or(i64::MAX);
    if negative {
        -magnitude
    } else {
        magnitude
    }
}

fn snap_axis(metres: f64) -> i64 {
    f64_to_i64((metres * GRID_PER_M).round())
}

/// A replicated position in units of 2^-16 m. The `f64` form is the same
/// number, so the conversion is lossless both ways below 2^37 m.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct NetPos {
    /// X in grid steps.
    pub x: i64,
    /// Y (up) in grid steps.
    pub y: i64,
    /// Z in grid steps.
    pub z: i64,
}

impl NetPos {
    /// Snap a position in metres to the grid, round to nearest.
    #[must_use]
    pub fn snap(p: [f64; 3]) -> Self {
        Self {
            x: snap_axis(p[0]),
            y: snap_axis(p[1]),
            z: snap_axis(p[2]),
        }
    }

    /// The position in metres. Exact.
    #[must_use]
    pub fn to_f64(self) -> [f64; 3] {
        [
            i64_to_f64(self.x) / GRID_PER_M,
            i64_to_f64(self.y) / GRID_PER_M,
            i64_to_f64(self.z) / GRID_PER_M,
        ]
    }

    /// World cell index on X and Z (256 m cells).
    #[must_use]
    pub const fn cell(self) -> [i64; 2] {
        [self.x >> CELL_SHIFT, self.z >> CELL_SHIFT]
    }

    /// Write the full form: cell `2 x i16`, offset `2 x u24`, Y `i32`, 112 bits.
    /// Returns `false` when the position is outside that range.
    pub fn write_full(self, w: &mut BitWriter) -> bool {
        let [cx, cz] = self.cell();
        let fits =
            i16::try_from(cx).is_ok() && i16::try_from(cz).is_ok() && i32::try_from(self.y).is_ok();
        if !fits {
            return false;
        }
        w.signed(cx, 16);
        w.write(crate::bits::i64_bits(self.x & CELL_MASK), CELL_SHIFT);
        w.signed(cz, 16);
        w.write(crate::bits::i64_bits(self.z & CELL_MASK), CELL_SHIFT);
        w.signed(self.y, 32);
        true
    }

    /// Read the full form.
    ///
    /// # Errors
    ///
    /// The bytes end early.
    pub fn read_full(r: &mut BitReader<'_>) -> Result<Self, String> {
        let cx = r.signed(16)?;
        let ox = crate::bits::u64_bits(r.read(CELL_SHIFT)?);
        let cz = r.signed(16)?;
        let oz = crate::bits::u64_bits(r.read(CELL_SHIFT)?);
        let y = r.signed(32)?;
        Ok(Self {
            x: (cx << CELL_SHIFT) | ox,
            y,
            z: (cz << CELL_SHIFT) | oz,
        })
    }

    /// Distance to `other` in millimetres.
    #[must_use]
    pub fn distance_mm(self, other: Self) -> f64 {
        let a = self.to_f64();
        let b = other.to_f64();
        let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() * 1000.0
    }
}

/// A replicated velocity in units of 2^-16 m/s, plus or minus 32 768 m/s.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct NetVel {
    /// X in grid steps per second.
    pub x: i32,
    /// Y in grid steps per second.
    pub y: i32,
    /// Z in grid steps per second.
    pub z: i32,
}

fn snap_vel(v: f64) -> i32 {
    let n = f64_to_i64((v * GRID_PER_M).round());
    i32::try_from(n).unwrap_or(if n < 0 { i32::MIN } else { i32::MAX })
}

impl NetVel {
    /// Snap a velocity in m/s to the grid.
    #[must_use]
    pub fn snap(v: [f64; 3]) -> Self {
        Self {
            x: snap_vel(v[0]),
            y: snap_vel(v[1]),
            z: snap_vel(v[2]),
        }
    }

    /// The velocity in m/s. Exact.
    #[must_use]
    pub fn to_f64(self) -> [f64; 3] {
        [
            f64::from(self.x) / GRID_PER_M,
            f64::from(self.y) / GRID_PER_M,
            f64::from(self.z) / GRID_PER_M,
        ]
    }
}

/// Smallest-three rotation: the index of the largest component (made
/// positive) and the other three in `i16` units of `1 / (32 767 x sqrt 2)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct QuatQ {
    /// Index of the dropped component: 0 x, 1 y, 2 z, 3 w.
    pub largest: u8,
    /// The kept components, in x, y, z, w order without `largest`.
    pub rest: [i16; 3],
}

impl Default for QuatQ {
    fn default() -> Self {
        Self::IDENTITY
    }
}

const QSCALE: f64 = 32_767.0;

impl QuatQ {
    /// No rotation.
    pub const IDENTITY: Self = Self {
        largest: 3,
        rest: [0, 0, 0],
    };

    /// Snap a quaternion `[x, y, z, w]`.
    #[must_use]
    pub fn snap(q: [f64; 4]) -> Self {
        let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
        if !len.is_finite() || len == 0.0 {
            return Self::IDENTITY;
        }
        let mut largest = 0usize;
        for (i, v) in q.iter().enumerate() {
            if v.abs() > q.get(largest).copied().unwrap_or(0.0).abs() {
                largest = i;
            }
        }
        let sign = if q.get(largest).copied().unwrap_or(1.0) < 0.0 {
            -1.0
        } else {
            1.0
        };
        let mut rest = [0i16; 3];
        let kept = q.iter().enumerate().filter(|(i, _)| *i != largest);
        for (slot, (_, v)) in rest.iter_mut().zip(kept) {
            let n = f64_to_i64((v / len * sign * SQRT_2 * QSCALE).round());
            *slot = i16::try_from(n.clamp(-32_767, 32_767)).unwrap_or(0);
        }
        Self {
            largest: u8::try_from(largest).unwrap_or(3),
            rest,
        }
    }

    /// A turn of `yaw` radians about +Y.
    #[must_use]
    pub fn from_yaw(yaw: f64) -> Self {
        let h = yaw * 0.5;
        Self::snap([0.0, h.sin(), 0.0, h.cos()])
    }

    /// The quaternion `[x, y, z, w]`. The largest component is rebuilt with
    /// `sqrt`, which IEEE 754 rounds the same on every platform.
    #[must_use]
    pub fn to_f64(self) -> [f64; 4] {
        let kept = self.rest.map(|v| f64::from(v) / QSCALE / SQRT_2);
        let sum = kept[0] * kept[0] + kept[1] * kept[1] + kept[2] * kept[2];
        let big = (1.0 - sum).max(0.0).sqrt();
        let mut out = [0.0; 4];
        let mut next = kept.iter();
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = if i == usize::from(self.largest) {
                big
            } else {
                next.next().copied().unwrap_or(0.0)
            };
        }
        out
    }
}

/// The replicated state of one body: position, rotation, velocity, and 32
/// bits of game state (aim, buttons, animation).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct NetBody {
    /// Snapped position.
    pub pos: NetPos,
    /// Snapped rotation.
    pub rot: QuatQ,
    /// Snapped velocity.
    pub vel: NetVel,
    /// Game state bits.
    pub state: u32,
}

impl Component for NetBody {
    fn component_name() -> &'static str {
        "net_body"
    }

    fn encode(&self, out: &mut Vec<u8>) {
        for v in [self.pos.x, self.pos.y, self.pos.z] {
            push_bytes(out, &v.to_le_bytes());
        }
        out.push(self.rot.largest);
        for v in self.rot.rest {
            push_bytes(out, &v.to_le_bytes());
        }
        for v in [self.vel.x, self.vel.y, self.vel.z] {
            push_bytes(out, &v.to_le_bytes());
        }
        push_bytes(out, &self.state.to_le_bytes());
    }

    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut input = bytes;
        let mut i64s = [0i64; 3];
        for slot in &mut i64s {
            let b: [u8; 8] = take(&mut input, 8)?
                .try_into()
                .map_err(|_| DecodeError::Truncated)?;
            *slot = i64::from_le_bytes(b);
        }
        let largest = *take(&mut input, 1)?.first().ok_or(DecodeError::Truncated)?;
        let mut rest = [0i16; 3];
        for slot in &mut rest {
            let b: [u8; 2] = take(&mut input, 2)?
                .try_into()
                .map_err(|_| DecodeError::Truncated)?;
            *slot = i16::from_le_bytes(b);
        }
        let mut vel = [0i32; 3];
        for slot in &mut vel {
            let b: [u8; 4] = take(&mut input, 4)?
                .try_into()
                .map_err(|_| DecodeError::Truncated)?;
            *slot = i32::from_le_bytes(b);
        }
        let b: [u8; 4] = take(&mut input, 4)?
            .try_into()
            .map_err(|_| DecodeError::Truncated)?;
        if !input.is_empty() {
            return Err(DecodeError::Trailing);
        }
        Ok(Self {
            pos: NetPos {
                x: i64s[0],
                y: i64s[1],
                z: i64s[2],
            },
            rot: QuatQ { largest, rest },
            vel: NetVel {
                x: vel[0],
                y: vel[1],
                z: vel[2],
            },
            state: u32::from_le_bytes(b),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapped_position_round_trips_exactly() {
        let p = NetPos::snap([12_345.678_9, -17.25, 4_000_000.123_456]);
        let back = NetPos::snap(p.to_f64());
        assert_eq!(p, back);
        let mut w = BitWriter::new();
        assert!(p.write_full(&mut w));
        assert_eq!(w.len_bits(), 112);
        let bytes = w.finish();
        let read = NetPos::read_full(&mut BitReader::new(&bytes)).unwrap();
        assert_eq!(read, p);
        let neg = NetPos::snap([-0.5, 0.0, -300.0]);
        let mut w = BitWriter::new();
        assert!(neg.write_full(&mut w));
        let bytes = w.finish();
        assert_eq!(NetPos::read_full(&mut BitReader::new(&bytes)).unwrap(), neg);
    }

    #[test]
    fn f64_to_i64_truncates_like_a_cast() {
        for v in [0.0_f64, 1.0, -1.0, 2.5, -2.5, 4.0e15, -9.0e15, 0.25] {
            let want = v.trunc();
            assert_eq!(i64_to_f64(f64_to_i64(v)), want, "{v}");
        }
    }

    #[test]
    fn a_rotation_snaps_to_the_same_bits_twice() {
        let q = QuatQ::from_yaw(1.234);
        let again = QuatQ::snap(q.to_f64());
        assert_eq!(q, again);
        let body = NetBody {
            rot: q,
            ..NetBody::default()
        };
        assert_eq!(NetBody::decode(&body.to_bytes()).unwrap(), body);
    }
}
