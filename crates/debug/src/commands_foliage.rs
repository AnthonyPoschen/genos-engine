use super::{spec, CommandSpec};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        spec("foliage_catalogue", "List regional plants, WCVP IDs, coverage, versioned recipes, evidence, heights and weights."),
        spec("foliage_stats", "Tree joint damage, guide counts and maximum deflection. Use dump=true for every segment and patch."),
        spec("foliage_wind", "Read wind or change x, y, z in m/s, gust (0 to 1) or seed. Samples the field at the tree."),
        spec("foliage_paint", "Paint a grass stroke with center [x,z], radius, density, length [min,max], width and seed. Zero density erases."),
        spec("foliage_hit", "Strike the tree at point [x,y,z] with impulse [x,y,z] in N s."),
        spec("foliage_snapshot", "Remember the current tree, paint, guides, wind and tick."),
        spec("foliage_restore", "Return to the last foliage snapshot."),
    ]
}
