//! Placement and the stable variant palette used for the valley benchmark.
use super::forest::Seed;
use genos_foliage::procedural::{PlantKind, PlantRecipe};
use genos_math::Vec3;
use std::f32::consts::TAU;

pub(super) fn recipe(variant: usize) -> PlantRecipe {
    let kind = match variant {
        0..12 => PlantKind::Fir,
        12..20 => PlantKind::Broadleaf,
        20..50 => PlantKind::Shrub,
        _ => PlantKind::Grass,
    };
    // Independent of which slots are visible and of the placement RNG.
    let mut rng = Seed(0xba5e_2026);
    for _ in 0..=variant {
        rng.next();
    }
    PlantRecipe::new(kind, rng.0)
}

pub(super) fn kind(variant: usize) -> &'static str {
    match recipe(variant).kind {
        PlantKind::Fir => "fir",
        PlantKind::Broadleaf => "broadleaf",
        PlantKind::Shrub => "shrub",
        PlantKind::Grass => "grass",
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
            .chain(normals.iter())
            .chain(colors.iter())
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
        let old = forest::plant(
            &mut low,
            100,
            Layout::Instanced,
            false,
            crate::Flora::default(),
        )?;
        for batch in old.stands {
            assert!(small_faces(positions(&low, batch.index)?) < 1_000);
        }
        let mut world = crate::optic::dark_world();
        let valley = forest::plant(
            &mut world,
            100,
            Layout::Botanical,
            false,
            crate::Flora::default(),
        )?;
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
        let samples = forest::plant(
            &mut nursery,
            100,
            Layout::Nursery,
            false,
            crate::Flora::default(),
        )?;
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
        let empty = forest::plant(
            &mut world,
            0,
            Layout::Botanical,
            false,
            crate::Flora::default(),
        )?;
        assert_eq!(empty.stands.len(), 2);
        assert!(empty
            .stands
            .iter()
            .all(|s| s.trees == 1 && s.instances() == 1));
        Ok(())
    }
}
