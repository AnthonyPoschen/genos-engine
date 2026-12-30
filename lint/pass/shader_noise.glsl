float sample_noise(uvec2 cell) {
    uint h = cell.x * 73856093u ^ cell.y * 19349663u; // visual noise: repeated brightness is harmless
    return float(h >> 24u);
}
