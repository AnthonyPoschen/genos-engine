// Even-odd fill with the same inward material fade as the circular brush.
// Work relative to the sampled point to retain precision on large maps.
float polygon_inset(vec2 point, uint start, uint end) {
    bool inside = false;
    float nearest = 1e30;
    for (uint j = start; j < end; ++j) {
        vec4 edge = cover_index.nodes[j].bounds_or_disc;
        vec2 a = edge.xy - point;
        vec2 b = edge.zw - point;
        vec2 d = b - a;
        vec2 p = a + d * clamp(-dot(a, d) / max(dot(d,d), 1e-20), 0., 1.);
        nearest = min(nearest, dot(p,p));
        if ((a.y > 0.) != (b.y > 0.) && ((a.x * d.y > a.y * d.x) == (d.y > 0.))) {
            inside = !inside;
        }
    }
    return inside ? sqrt(nearest) : -sqrt(nearest);
}

float grass_coverage(uint base, vec2 point, out float turf, out vec3 canopy) {
    turf = 0.;
    canopy = vec3(0.);
    uint node_len = uint(cover_index.nodes.length());
    if (base >= node_len) {
        return 0.0;
    }
    uint end = min(cover_index.nodes[base].links.x, node_len - base);
    uint newest = 0u;
    float cover = 0.0;
    uint i = 0u;
    while (i < end) {
        GrassNode node = cover_index.nodes[base + i];
        vec4 b = node.bounds_or_disc;
        uint next = node.links.x;
        if (node.links.y > newest || (turf < 0. && turf > -1.)) {
            bool polygon = (node.links.w & 1u) != 0u;
            if (next == i + 1u || polygon) {
                vec2 delta = point - b.xy;
                float distance2 = dot(delta, delta);
                if (distance2 <= b.z) {
                    float radius = sqrt(b.z);
                    float fringe = min(0.45 * radius, 6.0);
                    float inside = radius - sqrt(distance2);
                    if (polygon) {
                        inside = polygon_inset(point, base + i + 1u, base + next);
                        if (inside < 0.) {
                            i = next;
                            continue;
                        }
                    }
                    float kind = uintBitsToFloat(node.links.z);
                    float material = kind * smoothstep(0., min(fringe, kind < 0. ? 1.6 : .18), inside);
                    // Overlapping leaf-fall stamps share a continuous floor.
                    if (turf < 0. && kind < 0.) material = min(turf, material);
                    if (node.links.y > newest) {
                        cover = b.w * smoothstep(0.0, fringe, inside);
                        canopy = unpackUnorm4x8(node.links.w).yzw * smoothstep(0., min(fringe, .3), inside);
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
