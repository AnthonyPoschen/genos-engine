//! Static source geometry for the near-plant and full-valley replays.
mod deciduous;
mod fir;

use super::forest::{Seed, Stand};
use genos_math::Vec3;
use std::f32::consts::TAU;

type Mesh = Stand;

fn xyz(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

impl Mesh {
    fn tri(&mut self, [a, b, c]: [Vec3; 3], color: Vec3) {
        let n = (b - a).cross(c - a);
        let len = n.length();
        if len <= 0. {
            return;
        }
        let n = n * (1. / len);
        let n = if n.y < 0. { n * -1. } else { n };
        let normal = (n + Vec3::Y * 0.48).normalize();
        self.vertices.extend([xyz(a), xyz(b), xyz(c)]);
        self.normals.extend([xyz(normal); 3]);
        self.colors.extend([xyz(color); 3]);
    }

    fn wood(&mut self, a: Vec3, b: Vec3, r0: f32, r1: f32, sides: u8, color: Vec3) {
        if sides >= 10 {
            self.bark(a, b, r0, r1, color);
            return;
        }
        let dir = (b - a).normalize();
        let axis = if dir.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        let right = dir.cross(axis).normalize();
        let up = dir.cross(right);
        let radial = |i: u8| {
            let (s, c) = (TAU * f32::from(i % sides) / f32::from(sides)).sin_cos();
            right * c + up * s
        };
        for i in 0..sides {
            let p = radial(i);
            let q = radial(i + 1);
            let tint = color * (0.78 + 0.26 * (f32::from(i) * 3.8).cos());
            let rim = a + p * r0;
            let tip = b + q * r1;
            self.tri([rim, a + q * r0, tip], tint);
            self.tri([rim, tip, b + p * r1], tint);
        }
    }
    // Keep the same ridges across trunk segments. Vary colour along each
    // ridge to break long, uniform strips at eye height.
    fn bark(&mut self, a: Vec3, b: Vec3, r0: f32, r1: f32, color: Vec3) {
        const SIDES: u8 = 48;
        let ring = |side: u8, y: f32| {
            let azimuth = TAU * f32::from(side % SIDES) / f32::from(SIDES);
            let phase = azimuth
                + 0.032 * (y * 28. + azimuth * 4.).sin()
                + 0.012 * (y * 93. + azimuth * 11.).cos();
            let radius =
                1. + 0.061 * (13. * phase + 11. * y).cos() + 0.083 * (21. * phase + y * 9.).sin();
            Vec3::new(phase.cos(), 0., phase.sin()) * radius
        };
        for band in 0..4u8 {
            let fraction = f32::from(band) * 0.25;
            let point = |side: u8, f| {
                let center = a.lerp(b, f);
                let angle = f32::from(side % SIDES);
                let offset = ring(side, center.y);
                let streak = (angle * 57.43 + center.y * 23.).sin();
                let fleck = (angle * 45.48 + center.y * 342.).sin();
                let tone = 0.86 + 0.32 * streak + 0.26 * fleck + 1.4 * (offset.length() - 1.);
                let pigment =
                    color * tone + Vec3::new(0.021, 0.025, 0.015) * (fleck + streak - 0.63).max(0.);
                (center + offset * (r0 + (r1 - r0) * f), pigment)
            };
            for side in 0..SIDES {
                let left = point(side, fraction);
                let right = point(side + 1, fraction);
                let upper_left = point(side, fraction + 0.25);
                let upper_right = point(side + 1, fraction + 0.25);
                for face in [[left, right, upper_left], [upper_left, right, upper_right]] {
                    let start = self.colors.len();
                    self.tri(face.map(|v| v.0), color);
                    for (vertex, (_, pigment)) in self.colors[start..].iter_mut().zip(face) {
                        *vertex = xyz(pigment);
                    }
                }
            }
        }
    }
}

pub(super) fn kind(variant: usize) -> &'static str {
    match variant {
        0..12 => "fir",
        12..20 => "broadleaf",
        20..50 => "shrub",
        _ => "grass",
    }
}

pub(super) fn plant(mesh: &mut Mesh, variant: usize, seed: u32, level: usize) {
    match variant {
        0..12 => fir::generate(mesh, seed, level),
        12..20 => deciduous::generate(mesh, seed, false, level),
        20..50 => deciduous::generate(mesh, seed, true, level),
        _ => tuft(mesh, seed, level),
    }
    if variant < 50 {
        // Darker mature growth near the stem, brighter growth at exposed tips.
        for ([x, y, z], color) in mesh.vertices.iter().zip(&mut mesh.colors) {
            let rim = if variant < 12 {
                0.24 * (1. - y).max(0.) + 0.06
            } else if variant < 20 {
                0.29
            } else {
                0.42
            };
            let exposure = (x.hypot(*z) / rim).clamp(0., 1.);
            let high = (y * 1.7 - 0.65).clamp(0., 1.);
            let shade = 0.32 + 0.74 * exposure + 0.34 * high;
            for c in color {
                *c *= shade;
            }
        }
    }
}

fn tuft(mesh: &mut Mesh, seed: u32, level: usize) {
    let mut rng = Seed(seed);
    let hue = rng.next();
    let green = Vec3::new(
        0.065 + 0.085 * hue,
        0.143 + 0.066 * hue,
        0.028 + 0.018 * hue,
    );
    if hue > 0.5 {
        for _ in 0..3 {
            let top = Vec3::new(
                rng.next() * 0.5 - 0.25,
                1.0 + 0.42 * rng.next(),
                rng.next() * 0.5 - 0.25,
            );
            if level > 0 {
                continue;
            }
            let ochre = Vec3::new(0.36, 0.275, 0.119);
            mesh.wood(Vec3::Y * (-0.09), top, 0.004, 0.002, 3, ochre * 0.52);
            for floret in 0..16u8 {
                let h = f32::from(floret) / 16.;
                let (s, c) = (f32::from(floret) * 2.4).sin_cos();
                let bud = top * (0.78 + 0.22 * h);
                let wing = Vec3::new(-s, 0., c) * 0.009;
                let end = bud + Vec3::new(c, 0., s) * (0.043 - 0.028 * h) + Vec3::Y * 0.068;
                mesh.tri([bud - wing, bud + wing, end], ochre * (0.75 + h * 0.74));
            }
        }
    }
    for blade in 0..[36u8, 22, 12, 5][level] {
        let angle = 2.4 * f32::from(blade) + 0.6 * rng.next();
        let (sin, cos) = angle.sin_cos();
        let out = Vec3::new(cos, 0., sin);
        let side = Vec3::new(-sin, 0., cos);
        let end = 0.54 + 0.61 * rng.next();
        let reach = 0.11 + 0.88 * rng.next();
        let width = (0.012 + 0.022 * rng.next()) * [1., 1.55, 3.4, 7.][level];
        let twist = (rng.next() - 0.5) * 2.6;
        let root = out * (0.30 * rng.next()) - Vec3::Y * 0.1;
        let pigment = if rng.next() < 0.16 {
            Vec3::new(0.31, 0.234, 0.086)
        } else {
            green
        } * (0.64 + 0.58 * rng.next());
        let row = |t: f32| {
            let center =
                root + Vec3::Y * (end * t - reach * t * t * t * 0.52) + out * (reach * t * t);
            let across =
                (side * (twist * t).cos() + out * (twist * t).sin()) * (width * (1. - t * t));
            [center - across, center + across]
        };
        if level >= 2 {
            let [a, b] = row(0.);
            mesh.tri([a, b, row(0.9)[0]], pigment * 0.72);
            continue;
        }
        if level == 1 {
            let [a, b] = row(0.);
            let [c, d] = row(0.58);
            mesh.tri([a, b, c], pigment * 0.46);
            mesh.tri([c, b, d], pigment * 0.68);
            mesh.tri([c, d, row(1.)[0]], pigment);
            continue;
        }
        for step in 0..5u8 {
            let [a, b] = row(f32::from(step) * 0.2);
            let [p, q] = row(f32::from(step + 1) * 0.2);
            let color = pigment * (0.36 + 0.20 * f32::from(step));
            mesh.tri([a, b, p], color);
            if step < 4 {
                mesh.tri([p, b, q], color);
            }
        }
    }
}

use super::ridge::ground;
use genos_render::foliage::Plant;

pub(super) fn specimens(batches: &mut Vec<Vec<Plant>>, density: u8, nursery: bool) {
    let site = |x, z, height, yaw| Plant {
        root: Vec3::new(x, ground(x, z), z),
        height,
        yaw,
    };
    // Reuse the two original framing sites, including at zero optional density.
    batches[0].push(site(-3.8, -2.6, 7.7, 0.));
    batches[12].push(site(5., -4.1, 8.8, 0.));
    if density == 0 {
        return;
    }
    if nursery {
        batches[20].push(site(2.45, 0.75, 1.45, 0.));
        batches[21].push(site(-2.6, -0.2, 1.15, 1.));
    }
    batches.resize_with(56, Vec::new);
    let mut rng = Seed(0xc1a0_9423);
    // Denser meadow around the observation sites. The grass stays at its
    // original world position through every camera cut.
    for i in -78..800i16 {
        for j in -55..55i16 {
            let x = (f32::from(j) + rng.next()) * 0.20;
            let z = (f32::from(i) + rng.next()) * 0.20;
            let height = (0.24 + 0.37 * rng.next()) * (0.82 + 0.25 * (x + z).sin());
            let yaw = rng.next() * TAU;
            let id = 50 + usize::from(rng.0.to_le_bytes()[0]) % 6;
            let chance = rng.next();
            let bank = ((10.8 - x.abs() + 1.1 * (z * 0.37).sin()) / 5.).clamp(0., 1.);
            let meadow =
                (0.7 + 0.22 * (x * 1.9 + z * 0.6).sin() + 0.18 * (x * 0.4 - z * 0.89).cos())
                    .clamp(0.25, 1.);
            let edge = ((z + 15.) / 6.).clamp(0., 1.);
            if (x - 0.53 * (z * 0.21).sin()).abs() > 1.18 + 0.17 * (z * 1.2).sin()
                && chance < f32::from(density) * 0.01 * bank * meadow * edge
            {
                let mut clump = site(x, z, height, yaw);
                clump.root.y -= 0.01;
                batches[id].push(clump);
            }
        }
    }
}

pub(super) fn mountain(batches: &mut [Vec<Plant>], density: u8) {
    let mut rng = Seed(0xbed5_3481);
    let fraction = f32::from(density) * 0.01;
    for row in 0..192i16 {
        for col in -240..240i16 {
            let x = (f32::from(col) + rng.next()) * 8.;
            let z = -1120. - (f32::from(row) + rng.next()) * 8.;
            let mut scatter = Seed(rng.0.rotate_left(13));
            let moisture = (x * 0.038 + z * 0.022).sin()
                + (z * 0.087 - x * 0.047).cos()
                + (x * 0.16 + z * 0.098).sin() * 0.65;
            let elevation = ground(x, z);
            let fringe =
                ((elevation - 48.) / 75.).clamp(0., 1.) * ((558. - elevation) / 72.).clamp(0., 1.);
            let thicket = (0.42 + moisture * 0.29).clamp(0.05, 0.98);
            let brush = scatter.next() < thicket;
            for i in 0..7 {
                let shrub = i < 3;
                let angle = scatter.next() * TAU;
                let radius = scatter.next().sqrt() * if shrub { 3.9 } else { 6.8 };
                let px = x + angle.cos() * radius;
                let pz = z + angle.sin() * radius;
                let yaw = scatter.next() * TAU;
                let id = usize::from(scatter.0.to_le_bytes()[0]);
                let size = scatter.next();
                let (batch, height, weight) = if shrub {
                    (
                        20 + id % 30,
                        1.3 + size * 3.1,
                        if brush { 0.96 } else { 0.04 },
                    )
                } else {
                    (50 + id % 6, 0.61 + size * 0.94, 0.91 - 0.32 * thicket)
                };
                if scatter.next() < fraction * fringe * weight {
                    batches[batch].push(Plant {
                        root: Vec3::new(px, ground(px, pz) - height * 0.045, pz),
                        height,
                        yaw,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{forest, Layout};
    use genos_render::{DrawKind, World};

    fn positions(world: &World, index: usize) -> Result<&[[f32; 3]], String> {
        let DrawKind::Mesh {
            vertices,
            normals,
            colors,
            ..
        } = &world.objects[index].kind
        else {
            return Err("expected a static plant mesh".into());
        };
        assert_eq!(vertices.len(), colors.len());
        assert!(vertices
            .iter()
            .chain(normals)
            .chain(colors)
            .flatten()
            .all(|v| v.is_finite()));
        Ok(vertices)
    }

    // A crown made of a handful of large planes cannot supply fine edge
    // detail. Count small faces on the placed mesh, excluding collapsed ones.
    fn small_faces(vertices: &[[f32; 3]]) -> usize {
        let point = |p: [f32; 3]| Vec3::new(p[0], p[1], p[2]);
        vertices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|tri| {
                let ab = point(tri[1]) - point(tri[0]);
                let ac = point(tri[2]) - point(tri[0]);
                ab.cross(ac).length_squared() > 0.
                    && ab.length_squared().max(ac.length_squared()) < 0.05 * 0.05
            })
            .count()
    }

    #[test]
    fn the_nursery_and_valley_share_full_source_meshes() -> Result<(), String> {
        let mut low = crate::optic::dark_world();
        let old = forest::plant(&mut low, 100, Layout::Instanced, false)?;
        for batch in old.stands {
            assert!(small_faces(positions(&low, batch.index)?) < 1_000);
        }
        let mut world = crate::optic::dark_world();
        let valley = forest::plant(&mut world, 100, Layout::Botanical, false)?;
        assert_eq!(valley.stands.len(), 56);
        assert_eq!(valley.stands.iter().map(|s| s.trees).sum::<usize>(), 31079);
        assert_eq!(
            valley.stands.iter().map(|s| s.bushes).sum::<usize>(),
            112_232
        );
        assert_eq!(
            valley.stands.iter().map(|s| s.clumps).sum::<usize>(),
            263_445
        );
        assert!(valley.stands.iter().map(|s| s.triangles).sum::<usize>() > 1_000_000_000);
        for s in &valley.stands {
            let vertices = positions(&world, s.index)?;
            assert_eq!(s.stored_triangles(), vertices.len() / 3);
            if s.clumps == 0 {
                assert!(small_faces(vertices) > 1_000, "variant {:?}", s.variant);
            }
        }
        let mut nursery = crate::optic::dark_world();
        let samples = forest::plant(&mut nursery, 100, Layout::Nursery, false)?;
        assert_eq!(samples.stands.len(), 10);
        for sample in &samples.stands {
            let source = valley
                .stands
                .iter()
                .find(|s| s.variant == sample.variant)
                .ok_or("missing variant")?;
            let actual = positions(&nursery, sample.index)?;
            let full = positions(&world, source.index)?;
            assert!(actual
                .iter()
                .map(|v| v.map(f32::to_bits))
                .eq(full.iter().map(|v| v.map(f32::to_bits))));
        }
        Ok(())
    }

    #[test]
    fn mountain_clearings_keep_both_layers_as_density_changes() {
        let sites = |density| {
            let mut batches = vec![Vec::new(); 56];
            mountain(&mut batches, density);
            batches
        };
        let all = sites(100);
        let sparse = sites(35);
        for range in [20..50, 50..56] {
            let mut near_aim = 0;
            for i in range {
                let mut dense = all[i].iter();
                for plant in &sparse[i] {
                    assert!(dense.any(|p| p.root == plant.root));
                    if plant.root.x.abs() < 60. && (plant.root.z + 1930.).abs() < 100. {
                        near_aim += 1;
                    }
                }
            }
            assert!(near_aim > 50);
        }
    }

    #[test]
    fn optional_plants_can_be_removed_without_losing_the_framing_pair() -> Result<(), String> {
        let mut world = crate::optic::dark_world();
        let empty = forest::plant(&mut world, 0, Layout::Botanical, false)?;
        assert_eq!(empty.stands.len(), 2);
        assert!(empty
            .stands
            .iter()
            .all(|s| s.trees == 1 && s.instances() == 1));
        Ok(())
    }
}
