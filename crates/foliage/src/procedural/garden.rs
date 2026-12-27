use super::{Detail, Growth, Mesh, Seed, TAU, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Habit {
    Almond,
    Ixora,
    Crinum,
    Zoysia,
}

const Y: Vec3 = Vec3::Y;
fn radial(azimuth: f32) -> Vec3 {
    Vec3::new(azimuth.cos(), 0., azimuth.sin())
}
fn green(light: bool) -> Vec3 {
    if light {
        Vec3::new(0.19, 0.40, 0.055)
    } else {
        Vec3::new(0.036, 0.17, 0.042)
    }
}
fn leaf(mesh: &mut Mesh, p: Vec3, direction: Vec3, width: f32, color: Vec3) {
    let side = direction.cross(Y).normalize() * width;
    let mid = p + direction * 0.57 + Y * (width * 0.36);
    for sign in [-1., 1.] {
        let edge = p + direction * 0.58 + side * sign;
        mesh.tri([p, edge, mid], color);
        mesh.tri([mid, edge, p + direction], color);
    }
}
impl Habit {
    pub(super) fn emit(self, mesh: &mut Mesh, seed: u32, growth: Growth, detail: Detail) {
        let level: u8 = match detail {
            Detail::Source => 0,
            Detail::Economy | Detail::Near => 1,
            Detail::Middle => 2,
            Detail::Far => 3,
        };
        let mut rng = Seed(seed);
        match self {
            Self::Almond | Self::Ixora => {
                crown(mesh, &mut rng, self == Self::Almond, growth, level);
            }
            Self::Crinum => lily(mesh, &mut rng, growth, level),
            Self::Zoysia => turf(mesh, &mut rng, growth, level),
        }
        let top = mesh
            .vertices
            .iter()
            .map(|offset| offset[1])
            .fold(0.001, f32::max);
        for offset in &mut mesh.vertices {
            let p = growth.stem(Vec3::new(
                offset[0] * growth.spread,
                offset[1].max(0.) / top,
                offset[2] * growth.spread,
            ));
            *offset = super::xyz(p);
        }
    }
}

fn crown(mesh: &mut Mesh, rng: &mut Seed, tree: bool, growth: Growth, level: u8) {
    let bark = Vec3::new(0.17, 0.11, 0.066);
    let thickness = if tree { 0.026 } else { 0.018 };
    mesh.wood(
        Vec3::ZERO,
        Y * 0.89,
        thickness,
        0.005,
        if level == 0 { 10 } else { 6 },
        bark,
    );
    let count = growth.branches;
    let phase = rng.next() * TAU;
    for i in 0..count {
        let fraction = f32::from(i) / f32::from(count);
        let azimuth = phase + f32::from(i) * 2.4 + rng.next() * 0.33;
        let height = if tree {
            0.32 + f32::from(i / 5) * 0.16
        } else {
            0.04 + fraction * 0.55
        };
        let base = Y * height;
        let spread = (0.44 - 0.25 * fraction) * (0.9 + rng.next() * 0.27);
        let rise = if tree { 0.09 } else { 0.12 + 0.19 * fraction };
        let tip =
            base + radial(azimuth) * spread + Y * (rise + growth.lift * spread + rng.next() * 0.05);
        mesh.wood(
            base,
            tip,
            thickness * 0.52,
            0.005,
            if level < 2 { 5 } else { 3 },
            bark,
        );
        let mut forks = Seed(rng.0.wrapping_add(78));
        for j in 0u8..if tree { 5 } else { 3 } {
            let fork = tip.lerp(base, f32::from(j) * 0.14);
            let angle = azimuth + if j % 2 == 0 { 1.2 } else { -1.2 };
            let end = fork
                + radial(angle) * (0.08 + forks.next() * 0.10)
                + Y * (0.045 + forks.next() * 0.08);
            mesh.wood(fork, end, 0.006, 0.002, 3, bark);
            let mut shoot = Seed(forks.0.wrapping_add(231));
            let leaves: u8 = [17, 10, 5, 3][usize::from(level)];
            let size = [0.115, 0.15, 0.20, 0.24][usize::from(level)];
            for k in 0..leaves {
                let theta = angle + f32::from(k) * 2.4;
                let dir = radial(theta) * (0.7 + shoot.next() * 0.5) + Y * (shoot.next() - 0.38);
                leaf(mesh, end, dir * size, size * 0.36, green(k % 4 == 0));
            }
            if !tree && j % 2 == 0 {
                flower(mesh, end, level, false);
            }
        }
    }
}
fn flower(mesh: &mut Mesh, base: Vec3, level: u8, white: bool) {
    let tint = if white {
        Vec3::new(0.99, 0.96, 0.8)
    } else {
        Vec3::new(0.94, 0.048, 0.012)
    };
    let count: u8 = if white {
        7
    } else {
        [9, 5, 3, 1][usize::from(level)]
    };
    for i in 0..count {
        let azimuth = f32::from(i) * 2.4;
        let center = base
            + radial(azimuth) * (if white { 0.12 } else { 0.045 })
            + Y * (0.12 - 0.008 * f32::from(i));
        let width = if white {
            0.105
        } else {
            0.035 + 0.011 * f32::from(level)
        };
        mesh.tri(
            [base, center + Vec3::X * 0.012, center - Vec3::X * 0.012],
            tint,
        );
        let petals: u8 = if white { 6 } else { 4 };
        for k in 0..petals {
            let direction = radial(azimuth + TAU * f32::from(k) / f32::from(petals));
            let offset = direction.cross(Y) * width * if white { 0.21 } else { 0.45 };
            let edge = center + direction * width + Y * (width * 0.3);
            mesh.tri([center, edge + offset, edge - offset], tint);
        }
    }
}
fn lily(mesh: &mut Mesh, rng: &mut Seed, growth: Growth, level: u8) {
    let steps: u8 = [9, 6, 4, 2][usize::from(level)];
    for i in 0..growth.branches.saturating_mul(2) {
        let direction = radial(f32::from(i) * 2.4 + rng.next() * 0.2);
        let side = direction.cross(Y) * (0.038 + rng.next() * 0.035);
        let reach = 0.18 + rng.next() * 0.66;
        let height = 0.86 - reach * 0.6 + growth.lift * reach;
        let point = |t: f32| {
            direction * (reach * t)
                + Y * ((height - reach * 0.32) * t + reach * 0.46 * (TAU * 0.5 * t).sin())
        };
        let mut prev = Vec3::ZERO;
        let mut old_edge = side;
        for k in 1..=steps {
            let t = f32::from(k) / f32::from(steps);
            let p = point(t);
            let color = green(i % 3 == 0);
            let edge = side * (1. - 0.94 * t.powi(5));
            mesh.tri([prev - old_edge, prev + old_edge, p + edge], color);
            mesh.tri([prev - old_edge, p + edge, p - edge], color);
            old_edge = edge;
            prev = p;
        }
    }
    mesh.wood(Vec3::ZERO, Y * 0.8, 0.023, 0.013, 6, green(true));
    flower(mesh, Y * 0.8, level, true);
}
fn turf(mesh: &mut Mesh, rng: &mut Seed, growth: Growth, level: u8) {
    for i in 0..growth.branches {
        let direction = radial(f32::from(i) * 2.4);
        let root = direction * (rng.next().sqrt() * 2.33);
        let height = 0.53 + rng.next() * 0.47;
        for j in 0..(5 - level) {
            let dir = radial(f32::from(j) * 2.4 + f32::from(i));
            let side = dir.cross(Y) * (0.047 + 0.024 * f32::from(level));
            let tip = root + dir * (0.19 + f32::from(j) * 0.09) + Y * (height + growth.lift * 0.3);
            mesh.tri([root - side, root + side, tip], green(j % 2 == 0));
        }
    }
}
