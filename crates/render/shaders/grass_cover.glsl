// The zero-length skin on painted terrain addresses an index of discs
// packed by world/grass_cover.rs. Both stages see the same 32-byte stride.
struct GrassNode {
    vec4 bounds_or_disc;
    uvec4 links;
};
layout(std430, set = 0, binding = 8) readonly buffer GrassIndex {
    GrassNode nodes[];
} cover_index;

float grass_coverage(uint base, vec2 point) {
    uint end = cover_index.nodes[base].links.x;
    uint newest = 0u;
    float cover = 0.0;
    uint i = 0u;
    while (i < end) {
        GrassNode node = cover_index.nodes[base + i];
        vec4 b = node.bounds_or_disc;
        uint next = node.links.x;
        if (node.links.y > newest) {
            if (next == i + 1u) {
                vec2 delta = point - b.xy;
                if (dot(delta, delta) <= b.z) {
                    cover = b.w;
                    newest = node.links.y;
                }
            } else if (all(greaterThanEqual(point, b.xy)) && all(lessThanEqual(point, b.zw))) {
                next = i + 1u;
            }
        }
        i = next;
    }
    return cover;
}

void grass_cover(uint base, vec3 world, vec3 from_eye, inout vec3 albedo) {
    // At grazing angles preserve detail across the short axis of a pixel.
    vec2 span = vec2(length(dFdx(v_pos)), length(dFdy(v_pos)));
    float footprint = max(min(span.x, span.y), max(span.x, span.y) * 0.15);
    float cover = grass_coverage(base, world.xz);
    if (cover <= 0.0) {
        return;
    }
    // Filter away each octave before it becomes smaller than the pixel.
    // The broadest variation survives the approach from helicopter altitude.
    const mat3 turn = mat3(2, 2, 1, -2, 1, 2, 1, -2, 2) / 3.0;
    vec3 p = turn * world;
    float variation = 0.0;
    float frequency = 0.008;
    for (int i = 0; i < 9; ++i) {
        float fade = 1.0 - smoothstep(0.12, 1.05, footprint * frequency);
        if (fade == 0.0) {
            break;
        }
        float grain = terrain_noise(p * frequency).w;
        variation += fade * grain * 0.68;
        p = turn * p;
        frequency *= 3.0;
    }
    // Short, slightly inclined strokes break up the soil between blades.
    float fine = 1.0 - smoothstep(0.016, 0.11, footprint);
    vec3 fibre = vec3(world.x * 32.0, world.z * 7.0, world.z * 14.0);
    float stalks = terrain_noise(fibre).w;
    // Keep the finest resolved detail visible between increasingly sparse
    // clusters. Adjacent powers of two share an octave as the eye moves.
    float level = clamp(-log2(max(footprint * 1.7, 0.001)), -8.0, 5.0);
    vec3 cell = turn * world * exp2(floor(level));
    float detail = mix(terrain_noise(cell).w, terrain_noise(cell * 2.0).w, fract(level));
    float dryness = smoothstep(-1.3, 2.0, variation + stalks * fine * 0.55);
    vec3 grass = mix(vec3(0.098, 0.20, 0.037), vec3(0.24, 0.34, 0.072), dryness);
    grass *= 1.0 + variation * 0.065 + fine * stalks * 0.26 + detail * 0.24;
    float fill = mix(0.70, 1.0, smoothstep(0.0, 5.5, length(from_eye)));
    albedo = mix(albedo, grass, cover * fill);
}
