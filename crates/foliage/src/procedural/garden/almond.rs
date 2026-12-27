//! Tropical almond. The leader carries tiers of nearly horizontal limbs.
//! Smaller forked shoots end in rosettes of broad, spoon-shaped leaves.
use super::{leaf, radial, Growth, Mesh, Seed, Vec3, TAU, Y};

const BARK: Vec3 = Vec3::new(0.13, 0.098, 0.071);

pub(super) fn grow(mesh: &mut Mesh, rng: &mut Seed, growth: Growth, level: u8) {
    let phase = rng.next() * TAU;
    let lean = radial(phase) * (0.013 + 0.018 * rng.next());
    let trunk = |h: f32| Y * h + lean * (h * h);
    let sides = [10, 9, 7, 5][usize::from(level)];
    if level == 0 {
        // Smaller rings near the ground keep bark relief at eye level.
        let heights = [
            0., 0.032, 0.07, 0.12, 0.17, 0.22, 0.27, 0.32, 0.39, 0.47, 0.56, 0.66, 0.77, 0.89,
        ];
        let radius = |h: f32| 0.004 + 0.022 * (1. - h / 0.89) + 0.008 * (1. - h).powi(17);
        for pair in heights.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            mesh.bark(trunk(a), trunk(b), radius(a), radius(b), BARK);
        }
    } else {
        for i in 0..4u8 {
            let t = f32::from(i) * 0.25;
            let radius = |v: f32| 0.005 + 0.021 * (1. - v) + 0.007 * (1. - v).powi(9);
            mesh.wood(
                trunk(t * 0.89),
                trunk((t + 0.25) * 0.89),
                radius(t),
                radius(t + 0.25),
                sides,
                BARK,
            );
        }
    }
    if level < 2 {
        for i in 0..7u8 {
            let angle = phase + 2.4 * f32::from(i);
            let root = radial(angle) * (0.09 + 0.026 * angle.cos());
            let knee = radial(angle + 0.18) * 0.035 + Y * 0.024;
            mesh.wood(trunk(0.12), knee, 0.009, 0.015, 6, BARK);
            mesh.wood(knee, root, 0.015, 0.002, 6, BARK);
        }
    }
    let tiers = growth.branches.div_ceil(5).max(2);
    for i in 0..growth.branches {
        let t = f32::from(i / 5) / f32::from(tiers - 1);
        let angle = phase + f32::from(i % 5) * TAU / 5. + t * 2.1 + rng.next() * 0.4;
        let base = trunk(0.31 + t * 0.46 + 0.031 * rng.next());
        let reach = (0.43 - 0.23 * t * t) * (0.87 + rng.next() * 0.26);
        let tip =
            base + radial(angle) * reach + Y * (0.09 + growth.lift * reach + rng.next() * 0.044);
        let elbow =
            base.lerp(tip, 0.44) + radial(angle + 1.57) * (rng.next() - 0.5) * 0.073 + Y * 0.025;
        if level == 0 {
            limb(mesh, base, elbow, tip, 0.014 - t * 0.007, angle);
        } else {
            mesh.wood(base, elbow, 0.014 - t * 0.007, 0.007, sides.min(8), BARK);
            mesh.wood(elbow, tip, 0.007, 0.002, sides.min(6), BARK);
        }
        let mut forks = Seed(rng.0.wrapping_add(78));
        for j in 0..5u8 {
            let origin = if level == 0 {
                limb_center(base, elbow, tip, angle, 1. - f32::from(j) * 0.125)
            } else {
                tip.lerp(elbow, f32::from(j) * 0.25)
            };
            let theta = angle + if j % 2 == 0 { 1.13 } else { -1.13 };
            let end = origin
                + radial(theta) * (0.07 + forks.next() * 0.09)
                + Y * (0.047 + forks.next() * 0.061);
            mesh.wood(origin, end, 0.004, 0.001, 4, BARK);
            spray(
                mesh,
                &mut Seed(forks.0.wrapping_add(231)),
                end,
                theta,
                level,
            );
        }
    }
}

fn spray(mesh: &mut Mesh, rng: &mut Seed, end: Vec3, angle: f32, level: u8) {
    let lod = usize::from(level);
    let length = [0.067, 0.094, 0.132, 0.18][lod];
    for j in 0..[3u8, 2, 1, 1][lod] {
        let theta = angle + f32::from(j) * 2.11 + rng.next() * 0.6;
        let bud = end + radial(theta) * (0.037 + rng.next() * 0.043) + Y * (rng.next() * 0.044);
        mesh.wood(end, bud, 0.002, 0.0008, 3, BARK);
        let mut leaves = Seed(rng.0.wrapping_add(431));
        for k in 0..[8u8, 7, 6, 3][lod] {
            let azimuth = theta + f32::from(k) * 2.4 + leaves.next() * 0.48;
            let rise = leaves.next() * 0.97 - 0.43;
            let size = length * (0.74 + leaves.next() * 0.48);
            let dir = (radial(azimuth) + Y * rise) * size;
            let age = leaves.next();
            let pigment = if age < 0.022 {
                Vec3::new(0.43, 0.102, 0.022)
            } else if age < 0.16 {
                Vec3::new(0.216, 0.347, 0.038)
            } else {
                Vec3::new(0.038, 0.158, 0.026)
            };
            let tint = pigment * (0.53 + 0.56 * bud.y + 0.38 * rise);
            if level == 0 {
                blade(mesh, bud, dir, size, tint, azimuth);
            } else {
                leaf(mesh, bud, dir, size * 0.34, tint);
            }
        }
    }
}

fn limb_center(base: Vec3, elbow: Vec3, tip: Vec3, phase: f32, t: f32) -> Vec3 {
    let side = (tip - base).cross(Y).normalize();
    base.lerp(tip, t)
        + (elbow - base.lerp(tip, 0.44)) * (4. * t * (1. - t))
        + side * ((t * 11. + phase).sin() * 0.004 * t * (1. - t))
}

// A continuous ring sweeps through the collar, elbow and tip.
fn limb(mesh: &mut Mesh, base: Vec3, elbow: Vec3, tip: Vec3, radius: f32, phase: f32) {
    let axis = (tip - base).normalize();
    let side = axis.cross(Y).normalize();
    let up = axis.cross(side);
    let point = |i: u8, j: u8| {
        let t = f32::from(i) / 8.;
        let theta = f32::from(j % 12) * TAU / 12.;
        let center = limb_center(base, elbow, tip, phase, t);
        let r = 0.0015 + (radius - 0.0015) * (1. - t) * (1. + 0.25 * (1. - t).powi(12));
        let a = theta + 0.15 * (phase + 5. * t).cos();
        center + (side * a.cos() + up * a.sin()) * (r * (1. + 0.065 * (a * 5. + t * 8.).sin()))
    };
    for i in 0..8 {
        for j in 0..12 {
            let a = point(i, j);
            let b = point(i, j + 1);
            let c = point(i + 1, j);
            let d = point(i + 1, j + 1);
            let tint =
                BARK * (0.94 + 0.21 * (phase + f32::from(j) * 4.17 + f32::from(i) * 1.9).sin());
            mesh.tri([a, b, c], tint);
            mesh.tri([b, d, c], tint * 0.92);
        }
    }
}

// Curve a spoon-shaped lamina around a pale tapering midrib.
fn blade(mesh: &mut Mesh, base: Vec3, dir: Vec3, size: f32, color: Vec3, phase: f32) {
    let side = dir.cross(Y).normalize() * size;
    let bend = phase.sin() * 0.09;
    let spine =
        |t: f32| base + dir * t + side * (bend * t * t) + Y * (size * t * (0.41 - 0.51 * t));
    let edge = |t: f32, w: f32, sign: f32| {
        spine(t)
            + side * (sign * w)
            + Y * (size * w * (0.21 + sign * 0.24 * (phase + t * 3.).sin()))
    };
    let stations = [
        (0.12, 0.012),
        (0.41, 0.196),
        (0.69, 0.295),
        (0.86, 0.244),
        (0.96, 0.124),
    ];
    let vein = color * 1.35 + Vec3::new(0.08, 0.07, 0.018);
    for sign in [-1., 1.] {
        let mut mid = base;
        let mut rim = base;
        let mut rib = base;
        let tri = |mesh: &mut Mesh, a, b, c, tint| {
            mesh.tri(if sign > 0. { [a, b, c] } else { [a, c, b] }, tint);
        };
        for (i, (t, w)) in stations.into_iter().enumerate() {
            let m = spine(t);
            let r = edge(t, w, sign);
            let v = if i == 0 {
                r
            } else if i == 1 {
                edge(t, 0.009, sign)
            } else {
                m
            };
            let tone = color * (0.78 + 0.39 * t + sign * 0.055);
            if i <= 2 {
                if i < 2 {
                    tri(mesh, mid, v, m, vein);
                }
                if i > 0 {
                    tri(mesh, mid, rib, v, vein);
                }
            }
            if i > 0 {
                tri(mesh, rib, r, v, tone);
            }
            if i > 1 {
                tri(mesh, rib, rim, r, tone * 0.94);
            }
            mid = m;
            rib = v;
            rim = r;
        }
        tri(mesh, mid, rim, spine(1.), color * 1.19);
    }
}
