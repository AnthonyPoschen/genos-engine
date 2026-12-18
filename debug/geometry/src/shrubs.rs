use genos_math::Vec3;
use std::f32::consts::TAU;

pub(super) fn bush(root: Vec3, height: f32, seed: u32, emit: &mut impl FnMut([Vec3; 3], [f32; 3])) {
    let mut state = seed.wrapping_mul(0x9e37_79b9);
    let mut fraction = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [_, _, lo, hi] = state.to_le_bytes();
        f32::from(u16::from_le_bytes([lo, hi])) / f32::from(u16::MAX)
    };
    let mut angle = TAU * fraction();
    let olive = 0.42 + 0.32 * fraction();
    let up = Vec3::Y * height;
    for tier in 0..8_u8 {
        angle += 2.4 + 0.4 * (fraction() - 0.5);
        let (sin, cos) = angle.sin_cos();
        let out = Vec3::new(cos, 0., sin) * height;
        let side = Vec3::Y.cross(out);
        let level = f32::from(tier) / 7.;
        let rise = 0.35 + 0.4 * level + 0.09 * fraction();
        let reach = (0.45 - 0.36 * level) + 0.06 * fraction();
        let crown = root + up * rise + out * reach;

        let foot = root + out * 0.035;
        let front = foot + out * 0.016;
        let left = foot - out * 0.008 + side * 0.014;
        let right = foot - out * 0.008 - side * 0.014;
        for [start, end] in [[front, left], [left, right], [right, front]] {
            emit([start, end, crown], [0.105, 0.062, 0.026]);
        }

        for leaf in 0..7_u8 {
            let t = f32::from(leaf) / 6.;
            let base = foot.lerp(crown, 0.38 + 0.62 * t);
            let spread = (1. - t) * (1.65 + 0.6 * fraction());
            let yaw = if leaf % 2 == 0 { spread } else { -spread };
            let (s, c) = yaw.sin_cos();
            let blade = out * c + side * s;
            let width = (side * c - out * s) * (0.06 + 0.04 * fraction());
            let tip = base
                + blade * (0.21 + 0.08 * fraction())
                + up * (0.15 * t + 0.12 * (fraction() - 0.5) * (1. - t));
            let middle = base.lerp(tip, 0.44) + up * 0.045;
            let green = 0.085 + 0.065 * t + 0.055 * fraction();
            let color = [green * olive, green, green * 0.23];
            emit([base, tip, middle + width], color);
            emit([tip, base, middle - width], color);
        }
    }
}
