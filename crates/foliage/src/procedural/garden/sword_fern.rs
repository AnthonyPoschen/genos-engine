//! Arching fronds grow from one basal crown. Young central fronds are
//! upright. Older outer fronds droop and carry longer rows of pinnae.
use super::{radial, Growth, Mesh, Seed, Vec3, TAU, Y};

pub(super) fn grow(mesh: &mut Mesh, rng: &mut Seed, growth: Growth, level: u8) {
    let phase = rng.next() * TAU;
    let count = growth.branches.saturating_add(growth.branches / 2);
    let steps = [30u8, 20, 12, 7][usize::from(level)];
    for i in 0..count {
        let age = f32::from(i) / f32::from(count - 1);
        let axis = radial(phase + f32::from(i) * 2.4 + rng.next() * 0.44);
        let side = axis.cross(Y);
        let reach = (0.17 + 0.85 * age) * (0.79 + rng.next() * 0.35);
        let lean = (rng.next() - 0.5) * 0.31;
        let rise = 1.03 + rng.next() * 0.14 + growth.lift * reach;
        let curve = |t: f32| {
            let x = reach * (0.19 + 0.81 * t) * t;
            let y = t * (rise - (0.13 + 0.78 * age) * t);
            axis * x + side * (lean * t * t) + Y * y
        };
        let green = Vec3::new(0.155, 0.395, 0.046).lerp(Vec3::new(0.022, 0.129, 0.033), age)
            * (0.81 + rng.next() * 0.32);
        let stem = Vec3::new(0.29, 0.37, 0.079).lerp(Vec3::new(0.17, 0.17, 0.034), age);
        let mut pinnae = Seed(rng.0.wrapping_add(831));
        let spacing = 1. / f32::from(steps);
        for j in 0..steps {
            let t = f32::from(j) * spacing;
            let a = curve(t);
            let b = curve(t + spacing);
            let radius = |v: f32| 0.006 - 0.005 * v;
            mesh.wood(a, b, radius(t), radius(t + spacing), 3, stem);
            if t < 0.14 {
                continue;
            }
            let tangent = (b - a).normalize();
            let normal = tangent.cross(side).normalize();
            for sign in [-1., 1.] {
                let base = if sign > 0. { a } else { a.lerp(b, 0.47) };
                let envelope = (0.5 * TAU * t).sin().sqrt();
                let size = (0.025 + 0.094 * envelope) * (0.85 + pinnae.next() * 0.31);
                let flare = 0.12 + 0.35 * pinnae.next();
                let tip = base
                    + (side * sign + tangent * (0.22 + t * t * 0.61) + normal * (flare - 0.31))
                        * size;
                let span = tangent * (spacing * (0.35 + 0.27 * envelope));
                let shoulder = base.lerp(tip, 0.38);
                let tint = green * (0.72 + pinnae.next() * 0.5 + 0.26 * t);
                if level < 2 {
                    let rib = shoulder + normal * (size * 0.113);
                    for face in [-1., 1.] {
                        let rim = shoulder + span * face;
                        mesh.tri([base, rim, rib], tint * 0.77);
                        mesh.tri([rib, rim, tip], tint * (1. + face * 0.15));
                    }
                } else {
                    mesh.tri([base - span, base + span, tip], tint);
                }
            }
        }
    }
}
