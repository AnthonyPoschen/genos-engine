//! Broadleaf crowns share the same hierarchy of limbs, shoots and leafy twigs.
//! A shrub sends its limbs directly from the root collar.
use super::{Mesh, Seed, Vec3};
use std::f32::consts::TAU;

fn radial(angle: f32) -> Vec3 {
    Vec3::new(angle.cos(), 0., angle.sin())
}

// Two folded halves share an arched midrib. The tip hangs below the blade.
fn leaf(mesh: &mut Mesh, base: Vec3, angle: f32, length: f32, pigment: Vec3, rng: &mut Seed) {
    let up = Vec3::Y * length;
    let axis = radial(angle) * length + up * (rng.next() * 1.2 - 0.45);
    let side = axis.cross(Vec3::Y) * (0.225 + 0.14 * rng.next()) + up * ((rng.next() - 0.5) * 0.3);
    let droop = 0.08 + 0.24 * rng.next();
    let stem = |t: f32| base + axis * t + up * (t * (0.47 * (1. - t) - droop * t));
    let shape = if rng.next() > 0.48 { 0.68 } else { 1.2 };
    let mid = stem(0.48) + up * 0.012;
    let gold = pigment * 1.45;
    mesh.tri([base, mid - side * 0.037, mid + side * 0.037], gold);
    mesh.tri(
        [mid - side * 0.037, mid + side * 0.037, stem(1.)],
        gold * 1.14,
    );
    for sign in [-1., 1.] {
        let edge = |t: f32| {
            let width = (4. * t * (1. - t)).powf(shape);
            stem(t) + (side * (sign * (1.23 - 0.49 * t)) - up * 0.075) * width
        };
        let color = pigment * (1. + sign * 0.075);
        let shoulder = edge(0.24);
        let middle = edge(0.51);
        let outer = edge(0.77);
        let vein = stem(0.48);
        mesh.tri([base, shoulder, vein], color * 0.73);
        mesh.tri([vein, shoulder, middle], color * 0.92);
        mesh.tri([vein, middle, outer], color * 1.08);
        mesh.tri([vein, outer, stem(1.)], color * 1.15);
    }
}

struct Crown {
    shrub: bool,
    bark: Vec3,
    foliage: Vec3,
    phase: f32,
}

impl Crown {
    fn shoot(&self, mesh: &mut Mesh, rng: &mut Seed, start: Vec3, angle: f32) {
        let scale = if self.shrub { 2.3 } else { 1. };
        let tip = start
            + (radial(angle) * (0.044 + 0.053 * rng.next())
                + Vec3::Y * (0.018 + rng.next() * 0.047))
                * scale;
        mesh.wood(start, tip, 0.0024 * scale, 0.0009 * scale, 4, self.bark);
        let count = 4u8;
        for i in 0..count {
            let t = f32::from(i + 1) / f32::from(count);
            let bud = start.lerp(tip, t);
            let sign = if i % 2 == 0 { 1. } else { -1. };
            let turn = angle + sign * (0.49 + rng.next() * 1.23);
            let end = bud
                + (radial(turn) * (0.035 + 0.042 * rng.next())
                    + Vec3::Y * (rng.next() * 0.095 - 0.027))
                    * scale;
            mesh.wood(bud, end, 0.001 * scale, 0.0003 * scale, 3, self.bark);
            let leaves = if self.shrub { 11u8 } else { 13 };
            let sun = (0.34 + bud.y * 0.81) * (0.78 + rng.next() * 0.4);
            for j in 0..leaves {
                let along = f32::from(j + 1) / f32::from(leaves);
                let base = bud.lerp(end, along);
                let yaw = turn + f32::from(j) * 2.4 + rng.next() * 0.55;
                let length = (0.024 + 0.018 * rng.next()) * scale * (1.08 - along * 0.21);
                let pigment = self.foliage * (sun * (0.5 + along * 0.52 + rng.next() * 0.43));
                leaf(mesh, base, yaw, length, pigment, rng);
            }
        }
    }

    fn limb(&self, mesh: &mut Mesh, rng: &mut Seed, base: Vec3, tier: f32, angle: f32) {
        let (spread, rise, width, shoots) = if self.shrub {
            (0.37 * (1. - tier * 0.78), 0.28 + 0.5 * tier, 0.015, 3u8)
        } else {
            (
                0.203 * (1. - tier.powi(3) * 0.92),
                0.195 - 0.124 * tier,
                0.008 - 0.005 * tier,
                6,
            )
        };
        let reach = spread * (0.77 + 0.43 * rng.next());
        let lift = rise * (0.78 + 0.33 * rng.next());
        let elbow = base + radial(angle) * (reach * 0.43) + Vec3::Y * (lift * 0.29);
        let tip = base + radial(angle + (rng.next() - 0.5) * 0.53) * reach + Vec3::Y * lift;
        mesh.wood(base, elbow, width, width * 0.66, 6, self.bark);
        mesh.wood(elbow, tip, width * 0.68, width * 0.21, 5, self.bark);
        for j in 0..shoots {
            let t = f32::from(j + 1) / f32::from(shoots);
            let turn = angle + f32::from(j) * 2.4 + rng.next() * 0.74;
            self.shoot(mesh, rng, elbow.lerp(tip, t), turn);
        }
    }
}

pub(super) fn deciduous(mesh: &mut Mesh, seed: u32, shrub: bool) {
    let mut rng = Seed(seed);
    let crown = Crown {
        shrub,
        bark: Vec3::new(0.093, 0.064, 0.039) * (0.66 + 0.61 * rng.next()),
        foliage: Vec3::new(
            0.044 + 0.048 * rng.next(),
            0.129 + 0.062 * rng.next(),
            0.022 + 0.024 * rng.next(),
        ),
        phase: rng.next() * TAU,
    };
    let limbs = if shrub { 10u8 } else { 18 };
    let mut trunk = Vec3::Y * -0.018;
    let mut radius = 0.023;
    for i in 0..limbs {
        let tier = f32::from(i) / f32::from(limbs - 1);
        let angle = crown.phase + f32::from(i) * 2.4 + rng.next() * 0.44;
        if !shrub {
            let top = Vec3::Y * (0.205 + 0.626 * tier)
                + radial(crown.phase + 2.2 * tier) * (0.004 + 0.027 * tier)
                + radial(angle) * 0.003;
            let taper = 0.014 * (1. - tier) + 0.003;
            mesh.wood(trunk, top, radius, taper, 10, crown.bark);
            trunk = top;
            radius = taper;
        }
        crown.limb(mesh, &mut rng, trunk, tier, angle);
    }
}
