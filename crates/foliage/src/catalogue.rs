//! Stable recipe IDs shared by games and the botanical benchmark.
use crate::procedural::{PlantKind, PlantRecipe};
use std::ops::Range;

pub const FIRS: Range<usize> = 0..12;
pub const BROADLEAVES: Range<usize> = FIRS.end..20;
pub const TREES: Range<usize> = FIRS.start..BROADLEAVES.end;
pub const SHRUBS: Range<usize> = TREES.end..50;
pub const GRASSES: Range<usize> = SHRUBS.end..56;

pub static RECIPES: [PlantRecipe; GRASSES.end] = {
    let mut recipes = [PlantRecipe::new(PlantKind::Grass, 0); GRASSES.end];
    let mut seed = 0xba5e_2026_u32;
    let mut id = 0;
    while id < recipes.len() {
        let kind = if id < FIRS.end {
            PlantKind::Fir
        } else if id < BROADLEAVES.end {
            PlantKind::Broadleaf
        } else if id < SHRUBS.end {
            PlantKind::Shrub
        } else {
            PlantKind::Grass
        };
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        recipes[id] = PlantRecipe::new(kind, seed);
        id += 1;
    }
    recipes
};
