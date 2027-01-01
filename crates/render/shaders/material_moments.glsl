// Bits 8..15 hold a chart's strength or a finish control on those surfaces.
uint material_moments(inout vec4 sample_value, uint flags) {
    const uint chart_or_finish = (1u << 26u) | 64u;
    const uint normal_moments = 1u << 8u;
    const uint weighted_moments = 1u << 9u;
    const uint baked_visibility = 1u << 10u;
    const float variation = 0.125;
    const float occlusion_levels = 127.0;
    if ((flags & (chart_or_finish | normal_moments)) != normal_moments) return 0u;
    vec2 xy = sample_value.xy * 2.0 - 1.0;
    if ((flags & weighted_moments) == 0u) {
        float spread = max(0.0, sample_value.b - dot(xy, xy));
        sample_value.a = min(1.0, sample_value.a + variation * spread);
        return 0u;
    }
    float blocked = sample_value.b;
    float weight = 1.0 - 0.5 * blocked;
    vec2 direction = xy / weight;
    sample_value.xy = direction * 0.5 + 0.5;
    // Alpha contains roughness plus the second moment. Remove the squared
    // mean after filtering to leave only the unresolved part.
    sample_value.a = clamp((1.0 + variation) * sample_value.a
        - variation * dot(direction, xy), 0.0, 1.0);
    return (flags & baked_visibility) == 0u ? uint(round(blocked * occlusion_levels)) << 25u : 0u;
}
