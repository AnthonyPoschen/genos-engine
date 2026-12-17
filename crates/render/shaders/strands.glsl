// One translation record per guide. The two half-lengths follow the
// interpolated tangent at their midpoints so bending preserves arc length.
void deform_vertex(Instance item, vec2 uv, uvec4 joints, vec4 weights,
                   inout vec3 position, inout vec3 normal) {
    const uint MAT_STRAND = 1u << 25u;
    if ((floatBitsToUint(item.extra.w) & MAT_STRAND) == 0u) {
        skin_dqs(item.ids.z, item.ids.w, joints, weights, position, normal);
        return;
    }
    if (item.ids.w < joints.x + 4u || uv.x == 0.0) {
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
    position += (lower - normal) * (0.5 * uv.y);
    if (uv.x > 0.5) {
        position += (upper - normal) * (0.5 * uv.y);
    }
    normal = uv.x > 0.5 ? upper : normalize(lower + upper);
}
