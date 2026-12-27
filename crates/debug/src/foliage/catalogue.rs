use super::count;
use genos_foliage::{
    biome::{Candidate, BIOMES},
    catalogue::{coverage, species_start, Coverage, GENERATOR_REVISION, RECIPES, SPECIES},
    procedural::PlantRecipe,
};
use genos_mcp::json::{array, float, int, object, string, Value};

fn base(id: usize, recipe: &PlantRecipe) -> Value {
    let growth = recipe.growth;
    object([
        ("id", count(id)),
        ("generator", string(recipe.kind.name())),
        ("seed", int(recipe.seed.into())),
        ("branches", int(growth.branches.into())),
        ("spread", float(growth.spread.into())),
        ("lift", float(growth.lift.into())),
        ("bend", array(growth.bend.map(|v| float(v.into())).to_vec())),
    ])
}

fn candidate(plant: &Candidate) -> Value {
    let model = coverage(plant.wcvp_id);
    let ids = array(plant.variants().map(count).collect());
    object([
        ("wcvp_id", int(plant.wcvp_id.into())),
        ("name", string(plant.name)),
        ("weight", int(plant.weight.into())),
        ("height_m", float(plant.height_m.into())),
        ("kind", string(plant.base(0).1.kind.name())),
        ("model", string(model.name())),
        ("recipe_ids", ids.clone()),
        (
            "proxy_ids",
            if model == Coverage::Generic {
                ids
            } else {
                array(vec![])
            },
        ),
    ])
}

#[must_use]
pub fn catalogue() -> Value {
    let profiles = BIOMES
        .iter()
        .map(|profile| {
            object([
                ("id", string(profile.id)),
                (
                    "candidates",
                    array(profile.candidates().iter().map(candidate).collect()),
                ),
            ])
        })
        .collect();
    let mut bases: Vec<_> = RECIPES
        .iter()
        .enumerate()
        .map(|(id, r)| base(id, r))
        .collect();
    let mut dedicated = vec![];
    for (index, species) in SPECIES.iter().enumerate() {
        let start = species_start(index);
        let ids = start..start + species.bases.len();
        bases.extend(ids.clone().zip(species.bases).map(|(id, r)| base(id, r)));
        dedicated.push(object([
            ("wcvp_id", int(species.wcvp_id.into())),
            ("name", string(species.name)),
            ("recipe_revision", int(species.revision.into())),
            ("recipe_ids", array(ids.map(count).collect())),
            ("evidence", species.evidence().map_or(Value::Null, string)),
        ]));
    }
    object([
        ("recipes", count(bases.len())),
        ("generator_revision", int(GENERATOR_REVISION.into())),
        ("bases", array(bases)),
        ("dedicated", array(dedicated)),
        ("biomes", array(profiles)),
    ])
}
