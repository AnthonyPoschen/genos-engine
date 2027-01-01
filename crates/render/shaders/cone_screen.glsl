// Only read finished diffuse pixels. The specular dispatch updates the
// radiance word of metal and wet pixels concurrently.
bool cone_screen_diffuse(uint pixel, vec3 ray, out vec3 normal) {
    uint material = gbuf_word(pixel, 4u);
    uint packed = gbuf_word(pixel, 1u);
    const uint water_bits = 0x00030003u;
    if (((material & (GBUF_FLAG_BASE << 24u)) != 0u && (material & 0xff00u) != 0u)
        || (scene.weather_at != 0u && (packed & water_bits) != 0u)
        || (gbuf_word(pixel, 2u) & (1u << 24u)) != 0u || lighting_leaf(material) > 0.0) {
        return false;
    }
    normal = lighting_surface_normal(material, lighting_unpack_normal(packed));
    const float grazing = -0.25;
    return dot(normal, ray) < grazing;
}

// This frame's transform identifies the contributing object (or skin
// attachment). Zero has no owner, so the plane tests still apply. Never
// borrow a lit neighbour from a different object just because it is flat.
bool cone_same_owner(uint a, uint b) {
    return gbuf_word(a, 5u) == gbuf_word(b, 5u);
}

float cone_screen_depth(uvec2 p, float range) {
#ifndef GENOS_GLASS
    if (pc.params.x == CONE_GRID_SCALE) {
        uvec2 tile = (p + CONE_GRID_SCALE / 2u) / CONE_TILE;
        uint through = (cone_depth_bit(floatBitsToUint(range)) << 1u) - 1u;
        uint depths = cwork.w[cone_tile_at(tile)] & ~CONE_TILE_RECEIVERS;
        if ((depths & through) == 0u) return 0.0;
    }
#endif
    return uintBitsToFloat(gbuf_word(p.y * gbuf.header.x + p.x, 0u));
}

bool cone_screen_light(vec3 offset, vec3 ray, float width, out vec3 light) {
    const float max_range = 32.0;
    const float max_footprint = 0.25;
    const float max_interval = 0.02;
    const float max_gap = 0.05;
    const float min_alignment = 0.95;
    const float max_depth_span = 2.0;
    const float max_width = 0.16;
    const int steps = 8;
    const int refine = 4;
    const float min_gap = 0.08;
    if (width > max_width || dot(offset, offset) > max_range * max_range
        || scene.monitor_eye.w > 0.0 || scene.scope_mask.w > 1.0 || scene.view_up.w > 0.0) return false;
    vec2 dims = vec2(gbuf.header.xy);
    vec2 focal = vec2(0.5, -0.5) / (scene.view_right.w * vec2(scene.view_forward.w, 1.0));
    float lo = 0.0;
    float hi = 0.0;
    float t = min_gap;
    uint hit = 0u;
    float depth_error = 0.0;
    // Exponential steps to a possible crossing, then bisect that interval.
    // A depth discontinuity that never meets the ray is a miss.
    [[dont_unroll]]
    for (int i = 0; i < steps + refine; ++i) {
        vec3 p = offset + ray * t;
        float z = dot(scene.view_forward.xyz, p);
        if (z <= 0.0) return false;
        vec2 projected = vec2(dot(scene.view_right.xyz, p), dot(scene.view_up.xyz, p));
        vec2 xy = (0.5 + projected * focal / z) * dims;
        if (!all(greaterThanEqual(xy, vec2(2.0))) || !all(lessThan(xy, dims - 2.0))) return false;
        float range = length(p);
        float d = cone_screen_depth(uvec2(xy), range);
        float gap = range - d;
        if (d > 0.0 && gap >= 0.0) {
            if (lo == 0.0) return false;
            hi = t;
            depth_error = gap;
            hit = uint(xy.y) * gbuf.header.x + uint(xy.x);
        } else {
            lo = t;
        }
        if (hi == 0.0) {
            if (i + 1 >= steps || lo * width > max_footprint) return false;
            t *= 1.75;
        } else {
            if (hi - lo <= max_interval) break;
            t = 0.5 * (lo + hi);
        }
    }
    if (depth_error > max_gap || hi * width > max_footprint) return false;
    vec3 normal;
    if (!cone_screen_diffuse(hit, ray, normal)) return false;
    // Reject isolated coverage and thin edges. Filter over the lobe's
    // footprint only if both neighbours are still on the same surface.
    float d = uintBitsToFloat(gbuf_word(hit, 0u));
    float span = max(hi * width * 0.25, d / (abs(focal.y) * dims.y));
    uint radius = max(1u, uint(round(span * abs(focal.y) * dims.y / d)));
    uint x = hit % gbuf.header.x;
    if (radius > min(x, gbuf.header.x - 1u - x)) return false;
    vec3 sum = vec3(0.0);
    for (int k = -1; k <= 1; k += 2) {
        uint other = k < 0 ? hit - radius : hit + radius;
        float depth = uintBitsToFloat(gbuf_word(other, 0u));
        vec3 n;
        if (!(abs(depth - d) <= max_depth_span * span) || !cone_same_owner(hit, other)
            || !cone_screen_diffuse(other, ray, n)
            || dot(normal, n) < min_alignment) return false;
        sum += lighting_unpack_rgb9e5(gbuf_word(other, 3u));
    }
    light = 0.25 * sum + 0.5 * lighting_unpack_rgb9e5(gbuf_word(hit, 3u));
    return true;
}
