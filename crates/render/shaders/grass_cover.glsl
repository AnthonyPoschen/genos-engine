#include "grass_palette.glsl"
#include "turf.glsl"
// The zero-length skin on painted terrain addresses an index of discs
// packed by world/grass_cover.rs. Both stages see the same 32-byte stride.
struct GrassNode {
    vec4 bounds_or_disc;
    uvec4 links;
};
layout(std430, set = 0, binding = 8) readonly buffer GrassIndex {
    GrassNode nodes[];
} cover_index;

float grass_coverage(uint base, vec2 point, out float turf) {
    turf = 0.;
    uint end = cover_index.nodes[base].links.x;
    uint newest = 0u;
    float cover = 0.0;
    uint i = 0u;
    while (i < end) {
        GrassNode node = cover_index.nodes[base + i];
        vec4 b = node.bounds_or_disc;
        uint next = node.links.x;
        if (node.links.y > newest || (turf < 0. && turf > -1.)) {
            if (next == i + 1u) {
                vec2 delta = point - b.xy;
                float distance2 = dot(delta, delta);
                if (distance2 <= b.z) {
                    float radius = sqrt(b.z);
                    float fringe = min(0.45 * radius, 6.0);
                    float inside = radius - sqrt(distance2);
                    float kind = uintBitsToFloat(node.links.z);
                    float material = kind * smoothstep(0., min(fringe, kind < 0. ? 1.6 : .18), inside);
                    // Overlapping leaf-fall stamps share a continuous floor.
                    if (turf < 0. && kind < 0.) material = min(turf, material);
                    if (node.links.y > newest) {
                        cover = b.w * smoothstep(0.0, fringe, inside);
                        turf = material;
                        newest = node.links.y;
                    } else if (kind < 0.) {
                        turf = material;
                    }
                }
            } else if (all(greaterThanEqual(point, b.xy)) && all(lessThanEqual(point, b.zw))) {
                next = i + 1u;
            }
        }
        i = next;
    }
    return cover;
}

void grass_cover(uint base, vec3 world, vec3 from_eye, inout vec3 albedo, out vec2 turf) {
    // At grazing angles preserve detail across the short axis of a pixel.
    const float min_axis_ratio = 0.15;
    vec3 dx = dFdx(v_pos);
    vec3 dy = dFdy(v_pos);
    vec2 span = vec2(length(dx), length(dy));
    float footprint = max(min(span.x, span.y), max(span.x, span.y) * min_axis_ratio);
    turf.y = footprint;
    float cover = grass_coverage(base, world.xz, turf.x);
    if (cover <= 0.0 || turf.x < 0.) {
        return;
    }
    // Filter away each octave before it becomes smaller than the pixel.
    // The broadest variation survives the approach from helicopter altitude.
    const mat3 turn = mat3(2, 2, 1, -2, 1, 2, 1, -2, 2) / 3.0;
    const float coarse_frequency = 0.008;
    const float frequency_ratio = 3.0;
    const vec2 octave_fade = vec2(0.12, 1.05);
    const float grain_strength = 0.68;
    vec3 p = turn * world;
    float variation = 0.0;
    float frequency = coarse_frequency;
    for (int i = 0; i < 9; ++i) {
        float fade = 1.0 - smoothstep(octave_fade.x, octave_fade.y, footprint * frequency);
        if (fade == 0.0) {
            break;
        }
        float grain = terrain_noise(p * frequency).w;
        variation += fade * grain * grain_strength;
        p = turn * p;
        frequency *= frequency_ratio;
    }
    // Short, slightly inclined strokes break up the soil between blades.
    const vec2 stalk_fade = vec2(0.016, 0.11);
    const vec3 fibre_scale = vec3(32.0, 7.0, 14.0);
    float fine = 1.0 - smoothstep(stalk_fade.x, stalk_fade.y, footprint);
    vec3 fibre = vec3(world.x * fibre_scale.x, world.z * fibre_scale.y, world.z * fibre_scale.z);
    float stalks = terrain_noise(fibre).w;
    // Keep the finest resolved detail visible between increasingly sparse
    // clusters. Adjacent powers of two share an octave as the eye moves.
    const float detail_scale = 1.7;
    const float min_cell_size = 0.001;
    const vec2 detail_levels = vec2(-8.0, 5.0);
    const float octave_ratio = 2.0;
    // At a grazing angle one pixel can straddle a hillside and the next
    // valley. Keep the horizontal texture of the last visible clumps.
    vec2 band = grass_bands(world.xz);
    float density = grass_density(band);
    const vec2 distant = vec2(90., 570.);
    const float high_cover = 0.75;
    const vec2 aerial = vec2(4., 10.);
    float narrow = length(cross(dx, dy)) / max(max(span.x, span.y), min_cell_size);
    float clumps = smoothstep(distant.x, distant.y, length(from_eye) * (1. + high_cover * density))
                 * (1. - smoothstep(aerial.x, aerial.y, narrow));
    const vec2 tip_span = vec2(0.86, 0.52);
    float cell_span = mix(footprint, narrow * mix(tip_span.x, tip_span.y, density), clumps);
    float level = clamp(-log2(max(cell_span * detail_scale, min_cell_size)), detail_levels.x, detail_levels.y);
    vec3 cell = turn * world * exp2(floor(level));
    float detail = mix(terrain_noise(cell).w, terrain_noise(cell * octave_ratio).w, fract(level));

    // Use the meadow's world-space moisture bands even when individual
    // blades are subpixel. Filter small stands before they start to alias.
    const vec3 rates = vec3(0.0625, 0.375, 1.75);
    const vec3 amounts = vec3(0.57, 0.68, 0.71);
    float habitat_span = mix(max(span.x, span.y), footprint, clumps);
    float dry = 0.0;
    for (int i = 0; i < 3; i++) {
        float fade = 1.0 - smoothstep(octave_fade.x, octave_fade.y, habitat_span * rates[i]);
        dry += fade * amounts[i] * terrain_noise(vec3(world.xz * rates[i], 0)).w;
    }
    vec3 grass = grass_stand(band, dry, cell_span);
    const float variation_contrast = 0.085;
    const float stalk_contrast = 0.24;
    const vec2 contrast = vec2(0.27, 0.31);
    float detail_contrast = mix(contrast.x, contrast.y, clumps);
    const float near_fill = 0.83;
    const float full_fill_distance = 4.5;
    grass *= 1.0 + variation * variation_contrast + fine * stalks * stalk_contrast + detail * detail_contrast;
    float fill = mix(near_fill, 1.0, smoothstep(0.0, full_fill_distance, length(from_eye)));
    float edge = cover * (1.0 - cover);
    float blend = clamp(cover + edge * (dry + detail), 0.0, 1.0);
    albedo = mix(albedo, grass, blend * fill);
}
