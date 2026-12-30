uint key(uvec2 cell) {
    uint h = cell.x * 73856093u ^ cell.y * 19349663u; // visual noise: vary the colour
    return h;
}
float sample_noise(uvec2 cell) {
    uint h = cell.x * 73856093u ^ cell.y * 19349663u; // visual noise:
    uint k = cell.x * 73856093u ^ cell.y * 19349663u;
    return float(h + k);
}
float lookup(uvec2 cell) {
    return float(cell.x * 73856093u ^ cell.y * 19349663u); // visual noise: vary the colour
}
