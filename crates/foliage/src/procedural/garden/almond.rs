//! Tropical almond. The leader carries tiers of nearly horizontal limbs.
//! Smaller forked shoots end in rosettes of broad, spoon-shaped leaves.
use super::{leaf, radial, Growth, Mesh, Seed, Vec3, TAU, Y};

const BARK: Vec3 = Vec3::new(0.13, 0.098, 0.071);

pub(super) fn grow(mesh: &mut Mesh, rng: &mut Seed, growth: Growth, level: u8) {
    let phase = rng.next() * TAU;
    let lean = radial(phase) * (0.013 + 0.018 * rng.next());
    let trunk = |h: f32| Y * h + lean * (h * h);
    let sides = [10, 9, 7, 5][usize::from(level)];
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
        mesh.wood(base, elbow, 0.014 - t * 0.007, 0.007, sides.min(8), BARK);
        mesh.wood(elbow, tip, 0.007, 0.002, sides.min(6), BARK);
        let mut forks = Seed(rng.0.wrapping_add(78));
        for j in 0..5u8 {
            let origin = tip.lerp(elbow, f32::from(j) * 0.25);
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
                blade(mesh, bud, dir, size, tint);
            } else {
                leaf(mesh, bud, dir, size * 0.34, tint);
            }
        }
    }
}

// A narrow petiole opens into a rounded outer blade. The raised midrib
// divides the two faces so they catch the light at different angles.
fn blade(mesh: &mut Mesh, base: Vec3, dir: Vec3, size: f32, color: Vec3) {
    let side = dir.cross(Y).normalize() * size;
    let mid = base + dir * 0.64 + Y * (size * 0.11);
    let tip = base + dir - Y * (size * 0.033);
    for sign in [-1., 1.] {
        let inner = base + dir * 0.37 + side * (sign * 0.18);
        let shoulder = base + dir * 0.7 + side * (sign * 0.31);
        let outer = base + dir * 0.91 + side * (sign * 0.20);
        let tone = color * (1. + sign * 0.11);
        mesh.tri([base, inner, mid], tone * 0.77);
        mesh.tri([mid, inner, shoulder], tone);
        mesh.tri([mid, shoulder, outer], tone * 1.08);
        mesh.tri([mid, outer, tip], tone * 1.21);
    }
}
