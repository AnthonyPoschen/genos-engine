use super::{Branches, Detail, Growth, Mesh, Seed, Variation, Vec3};
use std::f32::consts::TAU;

const BARK: Vec3 = Vec3::new(0.098, 0.054, 0.029);
const NEEDLES: u8 = 28;
const NEEDLE_DRAWS: usize = 28 * 5;

fn radial(angle: f32) -> Vec3 {
    Vec3::new(angle.cos(), 0., angle.sin())
}

// The dark central pairs stand for older growth. Brighter needles project
// past their outline and rise around the twig, especially at the new tip.
fn spray(mesh: &mut Mesh, rng: &mut Seed, root: Vec3, shoot: Vec3, green: Vec3, detail: Detail) {
    let axis = shoot.normalize();
    let across = axis.cross(Vec3::Y).normalize();
    let up = across.cross(axis);
    let tip = root + shoot;
    let spread = 0.010 + 0.011 * rng.next();
    let center = root.lerp(tip, 0.52);
    if detail == Detail::Near {
        let wing = (across + up * 0.44) * (spread * 1.02);
        let start = root.lerp(tip, 0.14);
        mesh.tri(
            [start - wing, start + wing, tip + axis * spread],
            green * 0.82,
        );
    }
    if detail == Detail::Source {
        mesh.wood(root, tip, 0.00085, 0.00035, 3, BARK * 0.65);
        for sign in [-1., 1.] {
            let outer = center + across * (sign * spread * 0.88) - up * 0.003;
            let lifted = center + up * 0.002;
            mesh.tri([root, lifted, outer], green * 0.56);
            mesh.tri([outer, lifted, tip], green * 0.81);
        }
    }
    if detail == Detail::Economy {
        for sign in [-1., 1.] {
            let edge = center + across * (sign * spread * 0.98) - up * 0.003;
            let lifted = center + up * (spread * 0.47);
            mesh.tri([root, lifted, edge], green * 0.65);
            mesh.tri([edge, lifted, tip + axis * spread], green * 0.91);
        }
    }
    if detail != Detail::Source {
        rng.reserve(NEEDLE_DRAWS);
        return;
    }
    for i in 0..NEEDLES {
        let [offset, size, elevation, twist, color] = std::array::from_fn(|_| rng.next());
        let t = (f32::from(i) + offset * 0.85) / 28.;
        let sign = if i % 2 == 0 { 1. } else { -1. };
        let origin = root.lerp(tip, t);
        let length = spread * (0.93 + 0.82 * size);
        let flare = sign * (1. - 0.56 * t);
        let rise = elevation * 1.12 - 0.43;
        let end = origin + (across * flare + axis * (0.28 + t * 0.69) + up * rise) * length;
        let half = (axis + up * (twist - 0.5)) * 0.00185;
        let pigment = green * (0.50 + 0.65 * t + 0.42 * color);
        mesh.tri([origin - half, origin + half, end], pigment);
    }
}

#[derive(Clone, Copy)]
struct Bough {
    base: Vec3,
    out: Vec3,
    reach: f32,
    bend: f32,
    pitch: f32,
    shoots: Seed,
    green: Vec3,
}

impl Bough {
    fn alternative(self) -> Self {
        let change = Variation::new(self.shoots);
        Self {
            out: change.rotate(self.out),
            reach: self.reach * change.reach,
            pitch: self.pitch * change.rise,
            shoots: change.shoots,
            ..self
        }
    }
}

fn bough(mesh: &mut Mesh, limb: Bough, detail: Detail, index: usize) {
    let Bough {
        base,
        out,
        reach,
        bend,
        pitch,
        shoots,
        green,
    } = limb;
    let sideways = out.cross(Vec3::Y);
    let mut rng = shoots;
    let radius = 0.0015 + reach * 0.014;
    if detail == Detail::Far && index.is_multiple_of(2) {
        let end =
            base + (out + sideways * bend + Vec3::Y * pitch) * reach + out * (0.015 + reach * 0.18);
        let width = (0.020 + 0.34 * reach) * 2.05;
        let skirt = base.lerp(end, 0.145) - Vec3::Y * (reach * 0.036);
        mesh.tri(
            [
                skirt - sideways * width - Vec3::Y * (width * 0.46),
                skirt + sideways * width + Vec3::Y * (width * 0.26),
                end,
            ],
            green * 0.87,
        );
    }
    if detail == Detail::Far {
        return;
    }
    let mut prev = base;
    for segment in 0..4u8 {
        let t = f32::from(segment + 1) * 0.25;
        // Older limbs sag under their own weight and turn up at the ends.
        let lift = t * (pitch - 0.54 * (1. - t));
        let point = base + (out * t + sideways * (bend * t * t) + Vec3::Y * lift) * reach;
        if detail == Detail::Source {
            mesh.wood(
                prev,
                point,
                radius * (1.2 - t),
                radius * (0.95 - t * 0.85),
                4,
                BARK * (0.61 + 0.18 * t),
            );
        }
        if detail == Detail::Near || detail == Detail::Economy {
            let rim = Vec3::Y * (radius * (1.2 - t));
            mesh.tri([prev - rim, prev + rim, point], BARK * 0.73);
        }
        for branch in 0..3u8 {
            let fraction = (f32::from(branch) + 0.28 + rng.next() * 0.70) / 3.;
            let along = t - 0.25 * (1. - fraction);
            let side = if (segment + branch) % 2 == 0 { -1. } else { 1. };
            let sweep = side * (1.1 - along * 0.74 + rng.next() * 0.27);
            let drop = pitch * 0.48 + 0.87 * rng.next() - 0.49 + 0.24 * along;
            let shoot_length =
                (0.019 + reach * 0.38) * (1.14 - along * 0.52) * (0.76 + 0.45 * rng.next());
            let shoot =
                (out * (0.46 + 0.34 * along) + sideways * sweep + Vec3::Y * drop) * shoot_length;
            let color = green * (0.58 + 0.56 * along + 0.26 * rng.next());
            let root = prev.lerp(point, fraction);
            if detail == Detail::Middle && branch == segment % 3 {
                let wing = (sideways + Vec3::Y * (side * 0.46)) * (0.016 + reach * 0.13);
                let start = root - out * (reach * 0.21);
                let tip = root + shoot + out * (reach * 0.19);
                mesh.tri([start - wing, start + wing, tip], color * 0.86);
            }
            spray(mesh, &mut rng, root, shoot, color, detail);
        }
        prev = point;
    }
}

pub(super) struct Fir {
    lean: Vec3,
    growth: Growth,
    width: f32,
    tints: Vec<Vec3>,
    boughs: Vec<Bough>,
}

pub(super) fn grow(seed: u32, growth: Growth) -> Fir {
    let mut rng = Seed(seed);
    let lean = radial(rng.next() * TAU) * (0.012 + 0.032 * rng.next());
    let width = 0.012 + 0.006 * rng.next();
    let trunk = |t: f32| growth.stem(Vec3::Y * t + lean * (t * t));
    let tints = (0..22).map(|_| BARK * (0.82 + 0.18 * rng.next())).collect();
    let mut boughs = Vec::with_capacity(usize::from(growth.branches));
    let angle = rng.next() * TAU;
    let skirt = 0.155 + 0.16 * rng.next();
    let spread = 0.202 + 0.062 * rng.next();
    let hue = rng.next();
    let green = Vec3::new(
        0.029 + 0.033 * hue,
        0.095 + 0.048 * hue,
        0.039 + 0.019 * rng.next(),
    );
    for i in 0..growth.branches {
        let height = (f32::from(i) + rng.next() * 0.64) / f32::from(growth.branches);
        let level = skirt + (0.956 - skirt) * height;
        let age = 1. - height;
        let reach = (0.012 + spread * age.powf(0.74)) * (0.66 + 0.41 * rng.next()) * growth.spread;
        let out = radial(angle + f32::from(i) * 2.40 + rng.next() * 0.57);
        let color = green * (0.51 + 0.46 * height + 0.34 * rng.next());
        boughs.push(Bough {
            base: trunk(level),
            out,
            reach,
            green: color,
            bend: rng.next() * 0.32 - 0.16,
            pitch: 0.63 - age * (0.83 + 0.56 * rng.next()) + growth.lift,
            // Four segments, three sprays per segment, six parameters per spray.
            shoots: rng.reserve(4 * 3 * (6 + NEEDLE_DRAWS)),
        });
    }
    Fir {
        lean,
        growth,
        width,
        tints,
        boughs,
    }
}

impl Fir {
    pub(super) fn branch_count(&self) -> usize {
        self.boughs.len()
    }

    pub(super) fn emit(&self, parts: &mut Branches, detail: Detail) {
        let mesh = &mut parts.common;
        let trunk = |t: f32| self.growth.stem(Vec3::Y * t + self.lean * (t * t));
        let width = self.width;
        let girth = |t: f32| width * (1. - 0.95 * t + 0.65 * (1. - t * 15.).max(0.));
        let (stride, sides): (u8, u8) = match detail {
            Detail::Source => (1, 12),
            Detail::Near | Detail::Economy => (2, 7),
            Detail::Middle => (4, 5),
            Detail::Far => (22, 3),
        };
        let mut bottom = -0.034;
        for i in 0..22u8 {
            let tint = self.tints[usize::from(i)];
            if i != 0 && !(i + 1).is_multiple_of(stride) && i != 21 {
                continue;
            }
            let top = f32::from(i + 1) / 22.;
            mesh.wood(
                trunk(bottom),
                trunk(top),
                girth(bottom),
                girth(top),
                sides,
                tint,
            );
            bottom = top;
        }
        for (index, limb) in self.boughs.iter().enumerate() {
            parts.limb(index, |mesh, alternate| {
                let branch = if alternate { limb.alternative() } else { *limb };
                bough(mesh, branch, detail, index);
            });
        }
    }
}
