use super::{Mesh, Seed, Vec3};
use std::f32::consts::TAU;

const BARK: Vec3 = Vec3::new(0.098, 0.054, 0.029);
const BOUGHS: u8 = 84;

fn radial(angle: f32) -> Vec3 {
    Vec3::new(angle.cos(), 0., angle.sin())
}

// The dark central pairs stand for older growth. Brighter needles project
// past their outline and rise around the twig, especially at the new tip.
fn spray(mesh: &mut Mesh, rng: &mut Seed, root: Vec3, shoot: Vec3, green: Vec3) {
    let axis = shoot.normalize();
    let across = axis.cross(Vec3::Y).normalize();
    let up = across.cross(axis);
    let tip = root + shoot;
    mesh.wood(root, tip, 0.00085, 0.00035, 3, BARK * 0.65);
    let spread = 0.010 + 0.011 * rng.next();
    let center = root.lerp(tip, 0.52);
    for sign in [-1., 1.] {
        let outer = center + across * (sign * spread * 0.88) - up * 0.003;
        let lifted = center + up * 0.002;
        mesh.tri([root, lifted, outer], green * 0.56);
        mesh.tri([outer, lifted, tip], green * 0.81);
    }
    for i in 0..28u8 {
        let t = (f32::from(i) + rng.next() * 0.85) / 28.;
        let sign = if i % 2 == 0 { 1. } else { -1. };
        let origin = root.lerp(tip, t);
        let length = spread * (0.93 + 0.82 * rng.next());
        let flare = sign * (1. - 0.56 * t);
        let rise = rng.next() * 1.12 - 0.43;
        let end = origin + (across * flare + axis * (0.28 + t * 0.69) + up * rise) * length;
        let half = (axis + up * (rng.next() - 0.5)) * 0.00185;
        let pigment = green * (0.50 + 0.65 * t + 0.42 * rng.next());
        mesh.tri([origin - half, origin + half, end], pigment);
    }
}

fn bough(
    mesh: &mut Mesh,
    rng: &mut Seed,
    base: Vec3,
    out: Vec3,
    reach: f32,
    age: f32,
    green: Vec3,
) {
    let sideways = out.cross(Vec3::Y);
    let bend = rng.next() * 0.32 - 0.16;
    let pitch = 0.63 - age * (0.83 + 0.56 * rng.next());
    let radius = 0.0015 + reach * 0.014;
    let mut prev = base;
    for segment in 0..4u8 {
        let t = f32::from(segment + 1) * 0.25;
        // Older limbs sag under their own weight and turn up at the ends.
        let lift = t * (pitch - 0.54 * (1. - t));
        let point = base + (out * t + sideways * (bend * t * t) + Vec3::Y * lift) * reach;
        mesh.wood(
            prev,
            point,
            radius * (1.2 - t),
            radius * (0.95 - t * 0.85),
            4,
            BARK * (0.61 + 0.18 * t),
        );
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
            spray(mesh, rng, prev.lerp(point, fraction), shoot, color);
        }
        prev = point;
    }
}

pub(super) fn fir(mesh: &mut Mesh, seed: u32) {
    let mut rng = Seed(seed);
    let lean = radial(rng.next() * TAU) * (0.012 + 0.032 * rng.next());
    let width = 0.012 + 0.006 * rng.next();
    let trunk = |t: f32| Vec3::Y * t + lean * (t * t);
    let girth = |t: f32| width * (1. - 0.95 * t + 0.65 * (1. - t * 15.).max(0.));
    let mut bottom = -0.034;
    for i in 0..22u8 {
        let top = f32::from(i + 1) / 22.;
        mesh.wood(
            trunk(bottom),
            trunk(top),
            girth(bottom),
            girth(top),
            12,
            BARK * (0.82 + 0.18 * rng.next()),
        );
        bottom = top;
    }
    let angle = rng.next() * TAU;
    let skirt = 0.155 + 0.16 * rng.next();
    let spread = 0.202 + 0.062 * rng.next();
    let hue = rng.next();
    let green = Vec3::new(
        0.029 + 0.033 * hue,
        0.095 + 0.048 * hue,
        0.039 + 0.019 * rng.next(),
    );
    for i in 0..BOUGHS {
        let height = (f32::from(i) + rng.next() * 0.64) / f32::from(BOUGHS);
        let level = skirt + (0.956 - skirt) * height;
        let age = 1. - height;
        let reach = (0.012 + spread * age.powf(0.74)) * (0.66 + 0.41 * rng.next());
        let out = radial(angle + f32::from(i) * 2.40 + rng.next() * 0.57);
        let color = green * (0.51 + 0.46 * height + 0.34 * rng.next());
        bough(mesh, &mut rng, trunk(level), out, reach, age, color);
    }
}
