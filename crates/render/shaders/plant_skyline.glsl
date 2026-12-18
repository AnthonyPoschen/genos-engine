float skyline_parameter(uint index) {
    return uintBitsToFloat(data[terrainBase + index]);
}

bool skyline_covers(uint axis, vec3 p, vec3 extent, float clipW, float radius) {
    float depth = abs(p.z);
    float nearest = depth - extent.z;
    float farthest = depth + extent.z;
    const float minForwardRatio = 0.25;
    if (nearest <= 1.0 || clipW - radius < minForwardRatio * farthest) return false;

    uint offset = data[terrainBase + axis + uint(p.z > 0.0)];
    if (offset == 0u) return false;
    uint sector = terrainBase + offset;
    uint count = data[sector];
    uint bins = data[terrainBase + 11u];
    float inv = 1.0 / nearest;
    float distant = 1.0 / farthest;
    float padding = skyline_parameter(8u);
    vec2 lower = min((p.xy - extent.xy) * inv, (p.xy - extent.xy) * distant) - padding;
    vec2 upper = max((p.xy + extent.xy) * inv, (p.xy + extent.xy) * distant) + padding;
    const float sectorLimit = 2.0;
    if (lower.x <= -sectorLimit || upper.x >= sectorLimit) return false;

    float margin = skyline_parameter(7u) * (clipW + radius) * inv;
    float limit = 1.0 / (inv + margin);
    uint above = sector + 1u;
    uint depths = above + bins;
    uint lo = 0u, hi = count;
    while (lo < hi) {
        uint mid = (lo + hi) / 2u;
        if (uintBitsToFloat(data[depths + mid]) < limit) lo = mid + 1u;
        else hi = mid;
    }
    if (lo == 0u) return false;

    uint below = depths + count + (lo - 1u) * bins;
    uvec2 span = uvec2(vec2(lower.x, upper.x) * skyline_parameter(9u) + skyline_parameter(10u));
    if (span.x > span.y || span.y >= bins) return false;
    for (uint i = span.x; i <= span.y; ++i) {
        if (!(uintBitsToFloat(data[above + i]) < lower.y &&
              uintBitsToFloat(data[below + i]) > upper.y)) return false;
    }
    return true;
}

bool terrain_hidden(vec3 center, vec3 halfSize) {
    if (terrainBase == 0u) return false;
    vec3 p = center - eye;
    vec3 forward = vec3(skyline_parameter(4u), skyline_parameter(5u), skyline_parameter(6u));
    float clipW = dot(p, forward);
    float radius = dot(halfSize, abs(forward));
    if (isnan(clipW) || isinf(clipW) || isnan(radius) || isinf(radius)) return false;
    return skyline_covers(2u, p, halfSize, clipW, radius)
        || skyline_covers(0u, p.zyx, halfSize.zyx, clipW, radius);
}
