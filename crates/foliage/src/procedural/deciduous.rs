//! Broadleaf crowns share the same hierarchy of limbs, shoots and leafy twigs.
//! A shrub sends its limbs directly from the root collar.
use super::{Branches, Detail, Growth, Mesh, Seed, Variation, Vec3};
use std::f32::consts::TAU;

fn radial(angle: f32) -> Vec3 {
    Vec3::new(angle.cos(), 0., angle.sin())
}

// Two folded halves share an arched midrib. The tip hangs below the blade.
fn leaf(
    mesh: &mut Mesh,
    base: Vec3,
    angle: f32,
    length: f32,
    pigment: Vec3,
    rng: &mut Seed,
    economy: bool,
) {
    let up = Vec3::Y * length;
    let axis = radial(angle) * length + up * (rng.next() * 1.2 - 0.45);
    let side = axis.cross(Vec3::Y) * (0.225 + 0.14 * rng.next()) + up * ((rng.next() - 0.5) * 0.3);
    let droop = 0.08 + 0.24 * rng.next();
    let stem = |t: f32| base + axis * t + up * (t * (0.47 * (1. - t) - droop * t));
    let shape = if rng.next() > 0.48 { 0.68 } else { 1.2 };

    let mid = stem(0.48) + up * 0.012;
    if economy {
        let half = side * 1.28;
        mesh.tri([base, mid - half, mid + half], pigment * 0.85);
        mesh.tri([mid - half, mid + half, stem(1.)], pigment * 1.07);
        return;
    }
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

fn cluster(mesh: &mut Mesh, center: Vec3, angle: f32, radius: f32, color: Vec3, faces: u8) {
    for i in 0..faces {
        let direction = radial(angle + f32::from(i) * 2.4);
        let across = direction.cross(Vec3::Y);
        let sign = if i % 2 == 0 { 1. } else { -1. };
        let stem = center - direction * (radius * 0.26);
        let side = (across + Vec3::Y * (0.48 * sign)) * radius;
        let tip = center + (direction * 1.12 + Vec3::Y * sign) * radius;
        mesh.tri([stem - side, stem + side, tip], color * (1. + sign * 0.14));
    }
}

fn tuft(mesh: &mut Mesh, center: Vec3, angle: f32, scale: f32, color: Vec3) {
    for i in 0..3u8 {
        let direction = radial(angle + f32::from(i) * 2.4);
        let axis = (direction + Vec3::Y * (0.62 - f32::from(i) * 0.57)) * (0.043 * scale);
        let side = (direction.cross(Vec3::Y) + Vec3::Y * 0.53) * (0.018 * scale);
        let start = center - axis * 0.72;
        let wing = side * 0.99;
        mesh.tri(
            [start - wing, start + wing, center + axis],
            color * (0.76 + f32::from(i) * 0.22),
        );
    }
}

#[derive(Clone, Copy)]
struct Limb {
    base: Vec3,
    elbow: Vec3,
    tip: Vec3,
    angle: f32,
    width: f32,
    taper: f32,
    shoots: Seed,
}
impl Limb {
    fn alternative(self) -> Self {
        let change = Variation::new(self.shoots);
        let move_point = |point: Vec3| {
            let d = change.rotate(point - self.base);
            self.base + Vec3::new(d.x * change.reach, d.y * change.rise, d.z * change.reach)
        };
        Self {
            angle: self.angle + change.yaw,
            elbow: move_point(self.elbow),
            tip: move_point(self.tip),
            shoots: change.shoots,
            ..self
        }
    }
}

pub(super) struct Crown {
    limbs: Vec<Limb>,
    growth: Growth,
    shrub: bool,
    bark: Vec3,
    foliage: Vec3,
}

impl Crown {
    fn shoot(&self, mesh: &mut Mesh, rng: &mut Seed, start: Vec3, angle: f32, level: Detail) {
        let scale = if self.shrub { 2.3 } else { 1. };
        let tip = start
            + (radial(angle) * (0.044 + 0.053 * rng.next())
                + Vec3::Y * (0.018 + rng.next() * 0.047))
                * scale;
        if level == Detail::Source {
            mesh.wood(start, tip, 0.0024 * scale, 0.0009 * scale, 4, self.bark);
        }
        if level == Detail::Middle {
            let center = start.lerp(tip, 0.81) + Vec3::Y * (0.012 * scale);
            cluster(
                mesh,
                center,
                angle,
                if self.shrub { 0.107 } else { 0.050 },
                self.foliage * (0.34 + center.y * 0.81),
                3,
            );
        }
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
            if level == Detail::Source {
                mesh.wood(bud, end, 0.001 * scale, 0.0003 * scale, 3, self.bark);
            }
            let leaves = if self.shrub { 11u8 } else { 13 };
            let sun = (0.34 + bud.y * 0.81) * (0.78 + rng.next() * 0.4);
            if level == Detail::Near {
                tuft(
                    mesh,
                    bud.lerp(end, 0.56),
                    turn,
                    if self.shrub { 2.10 } else { 0.96 },
                    self.foliage * sun,
                );
            }
            if level != Detail::Source && level != Detail::Economy {
                rng.reserve(usize::from(leaves) * 8);
                continue;
            }
            for j in 0..leaves {
                let along = f32::from(j + 1) / f32::from(leaves);
                let base = bud.lerp(end, along);
                let yaw = turn + f32::from(j) * 2.4 + rng.next() * 0.55;
                let length = (0.024 + 0.018 * rng.next()) * scale * (1.08 - along * 0.21);
                let pigment = self.foliage * (sun * (0.5 + along * 0.52 + rng.next() * 0.43));
                leaf(
                    mesh,
                    base,
                    yaw,
                    length,
                    pigment,
                    rng,
                    level == Detail::Economy,
                );
            }
        }
    }

    fn limb(&self, mesh: &mut Mesh, limb: &Limb, level: Detail) {
        let Limb {
            base,
            elbow,
            tip,
            width,
            angle,
            mut shoots,
            ..
        } = *limb;
        match level {
            Detail::Source | Detail::Near | Detail::Economy => {
                let (lower, upper) = if level == Detail::Source {
                    (6, 5)
                } else {
                    (3, 3)
                };
                mesh.wood(base, elbow, width, width * 0.66, lower, self.bark);
                mesh.wood(elbow, tip, width * 0.68, width * 0.21, upper, self.bark);
            }
            Detail::Middle => {
                let side = radial(angle).cross(Vec3::Y) * width;
                mesh.tri([base - side, base + side, tip], self.bark);
                mesh.tri(
                    [base - Vec3::Y * width, base + Vec3::Y * width, tip],
                    self.bark,
                );
            }
            Detail::Far => {
                let (radius, offset, faces) = if self.shrub {
                    (0.222, 0.132, 2)
                } else {
                    (0.117, 0.022, 2)
                };
                let center =
                    elbow.lerp(tip, if self.shrub { 0.7 } else { 0.92 }) + Vec3::Y * offset;
                cluster(
                    mesh,
                    center,
                    angle,
                    radius,
                    self.foliage * (0.34 + center.y * 0.81),
                    faces,
                );
                return;
            }
        }
        let count = if self.shrub { 3u8 } else { 6 };
        for j in 0..count {
            let t = f32::from(j + 1) / f32::from(count);
            let turn = angle + f32::from(j) * 2.4 + shoots.next() * 0.74;
            self.shoot(mesh, &mut shoots, elbow.lerp(tip, t), turn, level);
        }
    }
}

pub(super) fn grow(seed: u32, shrub: bool, growth: Growth) -> Crown {
    let mut rng = Seed(seed);
    let mut crown = Crown {
        growth,
        limbs: Vec::with_capacity(usize::from(growth.branches)),
        shrub,
        bark: Vec3::new(0.093, 0.064, 0.039) * (0.66 + 0.61 * rng.next()),
        foliage: Vec3::new(
            0.044 + 0.048 * rng.next(),
            0.129 + 0.062 * rng.next(),
            0.022 + 0.024 * rng.next(),
        ),
    };
    let phase = rng.next() * TAU;
    for i in 0..growth.branches {
        let tier = f32::from(i) / f32::from(growth.branches - 1);
        let angle = phase + f32::from(i) * 2.4 + rng.next() * 0.44;
        let base = if shrub {
            Vec3::Y * -0.018
        } else {
            growth.stem(
                Vec3::Y * (0.205 + 0.626 * tier)
                    + radial(phase + 2.2 * tier) * (0.004 + 0.027 * tier)
                    + radial(angle) * 0.003,
            )
        };
        let taper = 0.014 * (1. - tier) + 0.003;
        let (spread, rise, width, shoots) = if shrub {
            (0.37 * (1. - tier * 0.78), 0.28 + 0.5 * tier, 0.015, 3usize)
        } else {
            (
                0.203 * (1. - tier.powi(3) * 0.92),
                0.195 - 0.124 * tier,
                0.008 - 0.005 * tier,
                6,
            )
        };
        let reach = spread * (0.77 + 0.43 * rng.next()) * growth.spread;
        let lift = rise * (0.78 + 0.33 * rng.next()) + reach * growth.lift;
        let elbow = base + radial(angle) * (reach * 0.43) + Vec3::Y * (lift * 0.29);
        let tip = base + radial(angle + (rng.next() - 0.5) * 0.53) * reach + Vec3::Y * lift;
        let (elbow, tip) = if shrub {
            (growth.stem(elbow), growth.stem(tip))
        } else {
            (elbow, tip)
        };
        // Each shoot uses three parameters and four buds. Each bud
        // reserves four parameters, plus eight per individual leaf.
        let leaves = if shrub { 11 } else { 13 };
        let shoots = rng.reserve(shoots * (3 + 4 * (4 + leaves * 8)));
        crown.limbs.push(Limb {
            base,
            elbow,
            tip,
            angle,
            width,
            taper,
            shoots,
        });
    }
    crown
}

impl Crown {
    pub(super) fn branch_count(&self) -> usize {
        self.limbs.len()
    }

    pub(super) fn emit(&self, parts: &mut Branches, level: Detail) {
        let mut trunk = Vec3::Y * -0.018;
        let mut radius = 0.023;
        for (index, limb) in self.limbs.iter().enumerate() {
            if !self.shrub {
                let mesh = &mut parts.common;
                if matches!(level, Detail::Source | Detail::Near | Detail::Economy) {
                    mesh.wood(
                        trunk,
                        limb.base,
                        radius,
                        limb.taper,
                        if level == Detail::Source { 10 } else { 5 },
                        self.bark,
                    );
                } else if index == 0 {
                    mesh.wood(
                        trunk,
                        self.growth.stem(Vec3::Y * 0.84),
                        radius,
                        0.003,
                        3,
                        self.bark,
                    );
                }
                trunk = limb.base;
                radius = limb.taper;
            }
            parts.limb(index, |mesh, alternate| {
                if alternate {
                    self.limb(mesh, &limb.alternative(), level);
                } else {
                    self.limb(mesh, limb, level);
                }
            });
        }
    }
}
