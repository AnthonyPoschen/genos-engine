// Adjacent samples share a cache line. An empty first lamp makes the
// remaining three planes irrelevant, including stale words from a prior frame.
uint cone_grid_slot(uvec2 cell, uvec2 cells) {
    return cone_gather_at() + cell.y * cells.x + cell.x;
}
uvec4 cone_grid_lamps(uint slot, uint count) {
    uint first = cwork.w[slot + count];
    if (first == 0u) return uvec4(0u);
    return uvec4(first, cwork.w[slot + 2u * count], cwork.w[slot + 3u * count], cwork.w[slot + 4u * count]);
}
// Resolve shares the geometric receiver. Only exact same-frame fills read
// the unpacked light and lamp shares. Scale one has no reuse planes.
uint cone_reuse_at(uvec2 cell, uvec2 cells) {
    uint index = cell.y * cells.x + cell.x;
    return cone_fill_at() - cells.x * cells.y * CONE_REUSE_WORDS + index;
}
// The gather grid: one gathered pixel for each square of `scale` pixels.
uvec2 cone_gather_cells(uint scale) {
    return (pc.dims.xy + scale - 1u) / scale;
}
// The pixel a grid cell gathers at: the middle of its square.
uvec2 cone_gather_pixel(uvec2 cell, uint scale) {
    return min(cell * scale + scale / 2u, pc.dims.xy - 1u);
}

// Classify the final G-buffer in the same shifted coordinates as resolve.
// One word covers an 8x8 tile, including slivers that miss every gather centre.
const uint CONE_SPECULAR_LAYOUT = 104u;
const uint CONE_TWO_SIDED = 1u;
const uint CONE_ONE_SIDED = 2u;
const uint CONE_TILE = 8u;
const uint CONE_GRID_SCALE = 4u;
const uint CONE_TILE_RECEIVERS = CONE_TWO_SIDED | CONE_ONE_SIDED;
// Four bins per octave from 0.25 to 32 m. Clamp both tails into the end bins.
uint cone_depth_bit(uint depth) {
    uint first = floatBitsToUint(0.25) >> 21u;
    uint bin = clamp(depth >> 21u, first, first + 28u) - first;
    return 4u << bin;
}
uint cone_tile_at(uvec2 tile) {
    uint stride = (pc.dims.x + CONE_GRID_SCALE / 2u + CONE_TILE - 1u) / CONE_TILE;
    return cwork.w[CONE_SPECULAR_LAYOUT] + 3u * pc.dims.x * pc.dims.y + tile.y * stride + tile.x;
}
uint cone_tile(uvec2 tile) {
    if (any(greaterThanEqual(tile * CONE_TILE, pc.dims.xy + CONE_GRID_SCALE / 2u))) return 0u;
    return cwork.w[cone_tile_at(tile)] & CONE_TILE_RECEIVERS;
}
