// One translation record per guide. The two half-lengths follow the
// interpolated tangent at their midpoints so bending preserves arc length.
void deform_vertex(Instance item, vec2 uv, uvec4 joints, vec4 weights,
                   inout vec3 position, inout vec3 normal) {
    const uint MAT_STRAND = 1u << 25u;
    if ((floatBitsToUint(item.extra.w) & MAT_STRAND) == 0u) {
        skin_dqs(item.ids.z, item.ids.w, joints, weights, position, normal);
        return;
    }

    // Cross-fade consecutive world grids by growing the incoming blades
    // while the previous grid shrinks. This also works directly below an
    // aircraft. Reach matches grass/landscape.rs, including its guard band.
    float height = uv.y;
    if (joints.y != 0u) {
        // The bind position is the exact root, shared by every vertex.
        // Collapse both width and height, including on sloped ground.
        const vec2 phase_scale = vec2(17.31, 241.0);
        const vec2 exit_range = vec2(2.8, 5.0);
        const float exit_start_jitter = 1.8;
        const vec2 enter_range = vec2(0.28, 0.8);
        const vec2 enter_jitter = vec2(0.28, 0.25);
        const float offset_bias = 0.5;
        const float offset_scale = 4.0;
        float d = distance(position, scene.eye.xyz) / float(joints.y);
        float phase = fract(weights.x * phase_scale.x + weights.y * phase_scale.y);
        float exit = smoothstep(exit_range.x + exit_start_jitter * phase, exit_range.y + phase, d);
        float enter = joints.y == 1u ? 1.0 : smoothstep(enter_range.x + enter_jitter.x * phase,
                                                     enter_range.y + enter_jitter.y * phase, d);
        // Scale area linearly, since height and width both change.
        float blend = sqrt(enter * (1.0 - exit));
        height *= blend;
        position.xz += (weights.zw - offset_bias) * (offset_scale * blend);
        position += normal * (uv.x * height);
        vec2 q = weights.xy;
        weights = vec4((1.0 - q.x) * (1.0 - q.y), q.x * (1.0 - q.y),
                       (1.0 - q.x) * q.y, q.x * q.y);
    }
    if (uv.x == 0.0) return;
    if (item.ids.w < joints.x + 4u) {
        return;
    }
    uint base = item.ids.z + joints.x;
    vec3 bend = bones.items[base].dual.xyz * weights.x
              + bones.items[base + 1u].dual.xyz * weights.y
              + bones.items[base + 2u].dual.xyz * weights.z
              + bones.items[base + 3u].dual.xyz * weights.w;
    bend -= normal * dot(normal, bend);
    const float lower_bend = 0.35;
    const float upper_bend = 1.35;
    const float midpoint = 0.5;
    vec3 lower = normalize(normal + lower_bend * bend);
    vec3 upper = normalize(normal + upper_bend * bend);
    position += (lower - normal) * (midpoint * height);
    if (uv.x > midpoint) {
        position += (upper - normal) * (midpoint * height);
    }
    normal = uv.x > midpoint ? upper : normalize(lower + upper);
}
