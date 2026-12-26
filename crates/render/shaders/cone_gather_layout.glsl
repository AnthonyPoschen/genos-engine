// Resolve uses the packed grid. Only an exact same-frame fill may consume
// these floats. No cache is allocated at scale one.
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
