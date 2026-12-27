use genos_foliage::{
    biome::{BiomeFlora, Planting, BIOMES},
    catalogue::recipe,
    procedural::PlantKind,
};
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn regional_grasses_stay_local_when_cells_load_in_reverse() -> Result<(), String> {
    assert!(BiomeFlora::find("unknown").is_none());
    let nz = BiomeFlora::find("nz-short-tussock").ok_or("missing tussock")?;
    let prairie = BiomeFlora::find("eastern-tallgrass-prairie").ok_or("missing prairie")?;
    let names = |b: &BiomeFlora| {
        (0..256)
            .map(|key| b.choose(key).name)
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(
        names(nz),
        BTreeSet::from(["Poa cita", "Festuca novae-zelandiae"])
    );
    assert_eq!(
        names(prairie),
        BTreeSet::from(["Andropogon gerardi", "Sorghastrum nutans"])
    );

    let collect = |keys: Vec<u32>| {
        let mut planting = Planting::default();
        for key in keys {
            let biome = if key % 2 == 0 { nz } else { prairie };
            planting.place(biome.choose(key), key, key);
        }
        let mut sites = BTreeMap::new();
        let batches = planting.into_batches();
        assert_eq!(batches.len(), 6);
        for (id, _, keys) in batches {
            assert_eq!(recipe(id).map(|r| r.kind), Some(PlantKind::Grass));
            for key in keys {
                assert!(sites.insert(key, id).is_none());
            }
        }
        sites
    };
    let forward = collect((0..10_000).collect());
    assert_eq!(forward.len(), 10_000);
    assert_eq!(forward, collect((0..10_000).rev().collect()));
    Ok(())
}

#[test]
fn every_species_reuses_a_bounded_set_of_one_plant_kind() {
    let mut pools = BTreeMap::new();
    for biome in BIOMES {
        for species in biome.candidates() {
            let variants = species.variants();
            assert!((3..=10).contains(&variants.len()));
            if let Some(prior) = pools.insert(species.wcvp_id, variants.clone()) {
                assert_eq!(prior, variants);
            }
            let used: BTreeSet<_> = (0..10_000).map(|key| species.variant(key)).collect();
            assert_eq!(used, variants.clone().collect());
            let kind = species.base(0).1.kind;
            assert!(used
                .iter()
                .all(|&id| recipe(id).is_some_and(|r| r.kind == kind)));
        }
    }
}
