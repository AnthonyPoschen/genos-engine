use genos_foliage::{catalogue::RECIPES, procedural::PlantKind};

#[test]
fn saved_valley_slots_keep_their_shapes() {
    assert_eq!(RECIPES.len(), 56);
    for (id, kind, seed) in [
        (0, PlantKind::Fir, 1_471_920_461),
        (11, PlantKind::Fir, 1_189_054_882),
        (12, PlantKind::Broadleaf, 1_467_055_257),
        (19, PlantKind::Broadleaf, 2_187_074_954),
        (20, PlantKind::Shrub, 1_901_817_697),
        (49, PlantKind::Shrub, 3_398_809_912),
        (50, PlantKind::Grass, 1_145_940_791),
        (55, PlantKind::Grass, 4_231_679_998),
    ] {
        assert_eq!((RECIPES[id].kind, RECIPES[id].seed), (kind, seed));
    }
}
