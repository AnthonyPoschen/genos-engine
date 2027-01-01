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
