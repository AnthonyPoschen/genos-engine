use genos_foliage::{
    grass::{Grass, Stroke},
    tree::Tree,
};
use genos_math::Vec3;
use genos_render::{
    foliage::{GrassDraw, TreeDraw},
    Bounds, DrawKind, Object, Surface, TerrainPatch, TerrainSample, TerrainVertex, World,
    MAT_TERRAIN,
};

fn ramp(value: f32, low: f32, high: f32) -> f32 {
    ((value - low) / (high - low)).clamp(0., 1.)
}

fn elevation(x: f32, z: f32) -> f32 {
    let basin = -7. * ramp(z, 24., 72.) + 9.625 * ramp(z, 72., 128.) + (z - 128.).max(0.) / 16.;
    let banks = ramp(x.abs(), 2., 32.)
        * (x.abs().min(80.) * 0.09
            + 1.6 * (x * 0.18 + z * 0.07).sin()
            + 0.7 * (z * 0.27 - x * 0.08).cos());
    let mut height = basin + banks;
    for (distance, phase, rise) in [(125., 0.8, 0.12), (590., 3.7, 0.21), (2150., 2.1, 0.34)] {
        let u = x / distance;
        let v = -z / distance;
        let spine = 1. + 0.18 * (3. * u + phase).sin() + 0.07 * (9. * u + phase).cos();
        let flank = 1. - ((v - spine) * 2.).abs();
        if flank <= 0. {
            continue;
        }
        let crags = (5. * u + phase).cos().abs() * 0.41
            + (17. * u + 9. * v).sin().abs() * 0.19
            + (41. * u - 23. * v).cos().abs() * 0.08;
        height += distance * rise * flank * (1.1 - crags);
    }
    height
}

fn sample(x: f32, z: f32) -> TerrainVertex {
    let step = (0.014 * x.abs().max(z.abs())).max(0.5);
    let normal = Vec3::new(
        elevation(x - step, z) - elevation(x + step, z),
        2. * step,
        elevation(x, z - step) - elevation(x, z + step),
    )
    .normalize();
    let height = elevation(x, z);
    let grain = (x * 42.57 + z * 83.61).sin() * 2836.73;
    let mottling =
        grain.fract() + 0.44 * (x * 0.49 + z * 0.33).sin() + 0.43 * (x * 0.14 - z * 0.16).cos();
    let trail = (x - 0.9 * (z * 0.21).sin()).abs() + 0.25 * mottling;
    let turf = Vec3::new(0.088, 0.14, 0.056) * (1. + 0.18 * mottling);
    let soil = Vec3::new(0.19, 0.123, 0.068) * (1. + 0.11 * mottling);
    let meadow = soil.lerp(turf, ramp(trail, 0.24, 1.95));
    let stone = Vec3::new(0.21, 0.225, 0.24);
    let rock = ramp(height, 30., 220.).max(ramp(1. - normal.y, 0.08, 0.37));
    let color = meadow.lerp(stone, rock).lerp(
        Vec3::new(0.65, 0.73, 0.81),
        ramp(height + 38. * mottling, 415., 540.) * normal.y,
    );
    let point = TerrainSample {
        height,
        normal: [normal.x, normal.y, normal.z],
        color: [color.x, color.y, color.z],
    };
    TerrainVertex::new([x, z], point, point)
}

fn axis(index: i16) -> f32 {
    let n = index.abs();
    if n < 16 {
        return f32::from(index);
    }
    f32::from(index.signum() * (16 + n % 16)) * 2_f32.powi(i32::from(n / 16) - 1)
}

pub fn landscape(world: &mut World) {
    let surface = world.surfaces.len();
    world.surfaces.push(Surface {
        material_flags: MAT_TERRAIN,
        ..Surface::default()
    });
    let row = |j| {
        (-144..=144)
            .map(|i| sample(axis(i), axis(j)))
            .collect::<Vec<_>>()
    };
    let mut back = row(-144);
    let mut vertices = Vec::with_capacity(288 * 212 * 6);
    for j in -143..=68 {
        let front = row(j);
        for (a, b) in back.windows(2).zip(front.windows(2)) {
            vertices.extend([a[0], b[0], a[1], a[1], b[0], b[1]]);
        }
        back = front;
    }
    world.terrain_horizon_m = 6000.;
    world.objects.push(Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [0., 400., -1968.],
            half: [4096., 420., 2128.],
        },
        kind: DrawKind::Terrain {
            patch: TerrainPatch::new(vertices),
            surface,
            blend: 0.,
        },
    });
}

fn cell(value: f32) -> (f32, f32, f32) {
    let step = 2_f32.powf((value.abs() / 16.).log2().floor().max(0.));
    let lower = (value / step).floor() * step;
    (lower, lower + step, (value - lower) / step)
}

pub fn ground(x: f32, z: f32) -> f32 {
    let (left, right, u) = cell(x);
    let (back, front, v) = cell(z);
    let east = elevation(right, back);
    let north = elevation(left, front);
    if u + v <= 1. {
        elevation(left, back) * (1. - u - v) + u * east + v * north
    } else {
        elevation(right, front) * (u + v - 1.) + (1. - v) * east + (1. - u) * north
    }
}

pub fn grove(world: &mut World, density: u8) -> usize {
    let mut plant = |x, z, height, seed| {
        let root = Vec3::new(x, ground(x, z) - height * 0.02, z);
        TreeDraw::new(world, &Tree::new(root, height, seed));
    };
    plant(-3.8, -2.6, 7.7, 37);
    plant(5., -4.1, 8.8, 982);
    let count = 56 * u16::from(density) / 100;
    for i in 0..count {
        let (x, z, spread) = match i % 7 {
            0 => (-14., -18., 9.),
            1 => (20., -26., 12.),
            2 => (-24., 76., 17.),
            3 => (24., 112., 15.),
            4 => (8., -72., 25.),
            5 => (-51., -50., 24.),
            _ => (48., 17., 21.),
        };
        let angle = f32::from(i) * 2.4;
        let radius = spread * ((f32::from(i / 7) + 0.5) / 8.).sqrt();
        let height = 11. + 5. * (f32::from(i) * 4.1).sin();
        plant(
            x + radius * angle.cos(),
            z + radius * angle.sin(),
            height,
            3283 * u32::from(i) + 91,
        );
    }
    usize::from(count) + 2
}

pub fn plant(world: &mut World, density: u8) -> Result<(usize, usize), String> {
    let mut grass = Grass::default();
    let patches = [
        ([-2.9, 0.3], 2.2),
        ([4.7, 18.], 3.6),
        ([-5., 143.], 4.2),
        ([3.6, -1.], 2.4),
        ([-4.1, 19.], 3.2),
        ([5.4, 145.], 4.1),
        ([0., -6.], 3.4),
        ([8.6, 10.], 4.),
        ([-12., 135.], 4.),
        ([-7., -6.], 3.),
        ([-6.2, 9.], 4.),
        ([10., 135.], 4.8),
    ];
    for (seed, (center, radius)) in (733..).zip(patches).take(12 * usize::from(density) / 100) {
        grass.apply(
            Stroke {
                center,
                radius,
                density: 128,
                length: [0.09, 0.37],
                width: 0.024,
                seed,
            },
            |x, z| Some(ground(x, z)),
        )?;
    }
    let trees = grove(world, density);

    if grass.root_count() > 0 {
        GrassDraw::new(world, &grass);
    }
    Ok((trees, grass.root_count()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_and_dense_plantings_frame_the_same_sightline() -> Result<(), String> {
        let mut sparse = crate::optic::dark_world();
        let mut dense = crate::optic::dark_world();
        let first = sparse.objects.len();
        assert_eq!(plant(&mut sparse, 0)?, (2, 0));
        let (trees, roots) = plant(&mut dense, 25)?;
        assert!(trees > 2 && roots > 0);
        for i in first..first + 2 {
            let a = sparse.objects[i].bounds;
            let b = dense.objects[i].bounds;
            assert_eq!(a.center, b.center);
            assert_eq!(a.half, b.half);
            assert!(a.center[0].abs() > a.half[0]);
        }
        Ok(())
    }
}
