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
        float d = distance(position, scene.eye.xyz) / float(joints.y);
        float phase = fract(weights.x * 17.31 + weights.y * 241.0);
        float exit = smoothstep(2.8 + 1.8 * phase, 5.0 + phase, d);
        float enter = joints.y == 1u ? 1.0 : smoothstep(0.28 + 0.28 * phase, 0.8 + 0.25 * phase, d);
        // Scale area linearly, since height and width both change.
        float blend = sqrt(enter * (1.0 - exit));
        height *= blend;
        position.xz += (weights.zw - 0.5) * (4.0 * blend);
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
    vec3 lower = normalize(normal + 0.35 * bend);
    vec3 upper = normalize(normal + 1.35 * bend);
    position += (lower - normal) * (0.5 * height);
    if (uv.x > 0.5) {
        position += (upper - normal) * (0.5 * height);
    }
    normal = uv.x > 0.5 ? upper : normalize(lower + upper);
}
