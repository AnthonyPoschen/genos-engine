#ifndef GRASS_COMPUTE
#include "grass_palette.glsl"
// The zero-length skin on painted terrain addresses an index of discs
// packed by world/grass_cover.rs. Both stages see the same 32-byte stride.
struct GrassNode {
    vec4 bounds_or_disc;
    uvec4 links;
};
layout(std430, set = 0, binding = 8) readonly buffer GrassIndex {
    GrassNode nodes[];
} cover_index;

#endif
#include "grass_mask.glsl"
#include "turf.glsl"

void meadow(vec3 world, vec3 from_eye, vec2 span, float footprint, float narrow,
            float cover, float lawn, inout vec3 albedo) {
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
    // Short grass consists of overlapping bundles, not isolated strands.
    // Match their darker blade colour after the geometry thins out.
    albedo = mix(albedo, grass * vec3(.72, .84, .38), lawn);
}

void grass_cover(uint base, vec3 world, vec3 from_eye, vec3 dx, vec3 dy, inout vec3 albedo, out vec3 turf, out vec4 paint, out PatchMap patches) {
    // At grazing angles preserve detail across the short axis of a pixel.
    const float min_axis_ratio = 0.15;
    vec2 span = vec2(length(dx), length(dy));
    float footprint = max(min(span.x, span.y), max(span.x, span.y) * min_axis_ratio);
    turf.y = footprint;
    vec3 canopy;
    float cover = grass_coverage(base, world.xz, footprint, length(from_eye), turf.x, turf.z, canopy, paint, patches);
    if (cover <= 0.0 && !any(greaterThan(canopy, vec3(0.)))) {
        return;
    }
    // Transition on projected size. The short axis avoids turning a near
    // slope into canopy just because a pixel straddles a distant valley.
    float narrow = length(cross(dx, dy)) / max(max(span.x, span.y), .001);
    vec3 unresolved = canopy * smoothstep(vec3(.004, .08, .55), vec3(.04, .65, 4.), vec3(narrow));
    bool meadow_visible = turf.z - min(turf.x, 0.) < 1.;
    if (!meadow_visible && unresolved.y + unresolved.z == 0.) return;
    if (meadow_visible) meadow(world, from_eye, span, footprint, narrow, cover, unresolved.x, albedo);
    if (unresolved.y + unresolved.z > 0.) {
        // Keep canopy patches anchored to the map. Integrate the crown
        // and stand scales separately as each falls below a pixel.
        float crowns = terrain_noise(world * .18).w * (1. - smoothstep(1., 6., footprint));
        float stands = terrain_noise(world * .018).w * (1. - smoothstep(12., 55., footprint));
        float brightness = 1. + .36 * crowns + .21 * stands;
        albedo = mix(albedo, vec3(.092, .202, .042) * brightness, unresolved.y);
        albedo = mix(albedo, vec3(.056, .144, .036) * brightness, unresolved.z);
        // Leaf litter and dirt are applied later. Keep them visible through gaps.
        float visible = (1. - unresolved.y) * (1. - unresolved.z);
        turf.xz *= visible;
        paint *= visible;
    }
}

#ifndef GRASS_COMPUTE
void grass_cover(uint base, vec3 world, vec3 from_eye, inout vec3 albedo, out vec3 turf, out vec4 paint, out PatchMap patches) {
    grass_cover(base, world, from_eye, dFdx(v_pos), dFdy(v_pos), albedo, turf, paint, patches);
}
#endif
