// The order is the compact spotlight order in the scene tail, independent
// of point-lamp ranking. Small lists and exhausted scene buffers use all beams.
uint beam_first() { return scene.tail_at.y + scene.occ_count * 4u; }
uint beam_count() { return (scene.tail_at.z - beam_first()) / 2u; }
Lamp beam_lamp(uint index) {
    return scene_lamp(scene.tail[beam_first() + 2u * index + 1u].x);
}
struct BeamCell {
    uint offset;
    uint words;
};
BeamCell beam_cell(vec3 pos, uint count) {
    if (count == 0u) return BeamCell(0u, 0u);
    uint table = scene.tail[beam_first() + 1u].z;
    if (table == 0u) return BeamCell(0u, (count + 31u) / 32u);
    --table;
    vec2 origin = uintBitsToFloat(uvec2(grid_word(table), grid_word(table + 1u)));
    float cell = uintBitsToFloat(grid_word(table + 2u));
    ivec2 c = ivec2(floor((pos.xz - origin) / cell));
    if (any(lessThan(c, ivec2(0))) || any(greaterThanEqual(c, ivec2(16)))) return BeamCell(0u, 0u);
    uint stride = grid_word(table + 3u);
    return BeamCell(table + 4u + uint(c.y * 16 + c.x) * stride, stride);
}
uint beam_mask(BeamCell cell, uint word, uint count) {
    if (cell.offset != 0u) return grid_word(cell.offset + word);
    return 0xffffffffu >> (32u - min(count - 32u * word, 32u));
}

const uint BEAM_SAMPLES = 5u;
uint beam_hit_at(uint i) {
    return cone_sun_at() + pc.dims.x * pc.dims.y + i * 8u;
}
