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

/// Bump when a generator changes the mesh for unchanged recipe inputs.
pub const GENERATOR_REVISION: u32 = 1;

#[derive(Debug)]
pub struct Verification {
    pub generator_revision: u32,
    pub recipe_revision: u32,
    pub evidence: &'static str,
}

#[derive(Debug)]
pub struct SpeciesModel {
    pub wcvp_id: u32,
    pub name: &'static str,
    pub revision: u32,
    pub bases: &'static [PlantRecipe],
    pub verification: Option<Verification>,
}

/// Append only. Each entry reserves ten consecutive IDs after the valley slots.
pub static SPECIES: &[SpeciesModel] = checked(&[]);

const fn checked(models: &'static [SpeciesModel]) -> &'static [SpeciesModel] {
    let mut i = 0;
    while i < models.len() {
        let model = &models[i];
        assert!(model.revision > 0 && model.bases.len() >= 3 && model.bases.len() <= 10);
        let mut j = 0;
        while j < i {
            assert!(models[j].wcvp_id != model.wcvp_id);
            j += 1;
        }
        i += 1;
    }
    models
}

impl SpeciesModel {
    #[must_use]
    pub fn coverage(&self) -> Coverage {
        if self.evidence().is_some() {
            Coverage::Verified
        } else {
            Coverage::Procedural
        }
    }

    #[must_use]
    pub fn evidence(&self) -> Option<&'static str> {
        self.verification
            .as_ref()
            .filter(|proof| {
                proof.generator_revision == GENERATOR_REVISION
                    && proof.recipe_revision == self.revision
                    && !proof.evidence.trim().is_empty()
            })
            .map(|proof| proof.evidence)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    Missing,
    Generic,
    Procedural,
    Verified,
}

impl Coverage {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Generic => "generic",
            Self::Procedural => "procedural",
            Self::Verified => "verified",
        }
    }
}

#[must_use]
pub fn coverage(wcvp_id: u32) -> Coverage {
    if let Some(model) = SPECIES.iter().find(|m| m.wcvp_id == wcvp_id) {
        model.coverage()
    } else if crate::biome::BIOMES
        .iter()
        .flat_map(crate::biome::BiomeFlora::candidates)
        .any(|p| p.wcvp_id == wcvp_id)
    {
        Coverage::Generic
    } else {
        Coverage::Missing
    }
}

#[must_use]
pub const fn species_start(index: usize) -> usize {
    RECIPES.len() + index * 10
}

#[must_use]
pub fn recipe(id: usize) -> Option<&'static PlantRecipe> {
    if let Some(offset) = id.checked_sub(RECIPES.len()) {
        SPECIES.get(offset / 10)?.bases.get(offset % 10)
    } else {
        RECIPES.get(id)
    }
}
