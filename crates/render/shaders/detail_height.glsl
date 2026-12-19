const uint MAT_DETAIL_HEIGHT = 1u << 27u;
const uint MAT_REFINED = 1u << 30u;
const float detail_plane = 1.0 / 3.0;
const mat3 turn = mat3(2, 2, 1, -2, 1, 2, 1, -2, 2) / 3.0;
const float coarse_frequency = 0.29;
const float warp_metres = 0.48;
const float near_period = 4.0;

float detail_span(uint flags) {
    const float metres_per_mm = 0.001;
    uint mm = ((flags >> 16u) & 255u) | (((flags >> 28u) & 3u) << 8u);
    return float(mm == 0u ? 16u : mm) * metres_per_mm;
}

float geometry_weight(uint flags, float distance_m) {
    const float fade_start_m = 0.65;
    const float fade_end_m = 1.25;
    return (flags & MAT_REFINED) == 0u ? 0.0 : 1.0 - smoothstep(fade_start_m, fade_end_m, distance_m);
}

// Four corners of one horizontal slice of a 3D value-noise lattice.
vec4 terrain_corners(uint cell) {
    uvec4 h = cell + uvec4(0u, 1u, 0x9e3779b9u, 0x9e3779bau);
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    const float signed_scale = 1.0 / 2147483648.0;
    return vec4(h ^ (h >> 16u)) * signed_scale - 1.0;
}

// xyz is the analytic gradient. Its projection onto the ground gives a
// normal perturbation independent of pixel size, even along a silhouette.
vec4 terrain_noise(vec3 p) {
    uvec3 cell = uvec3(ivec3(floor(p)));
    const uint slice = 0x85ebca6bu;
    uint key = cell.x + cell.y * 0x9e3779b9u + cell.z * slice;
    vec4 lo = terrain_corners(key);
    vec4 hi = terrain_corners(key + slice);
    vec3 f = fract(p);
    vec3 t = smoothstep(vec3(0), vec3(1), f);
    vec4 xy = mix(lo, hi, t.z);
    vec2 row = mix(xy.xz, xy.yw, t.x);
    vec2 dz = mix(hi.xz - lo.xz, hi.yw - lo.yw, t.x);
    vec3 gradient = vec3(mix(xy.y - xy.x, xy.w - xy.z, t.y),
                         row.y - row.x, mix(dz.x, dz.y, t.y));
    const float cubic_derivative = 6.0;
    return vec4(gradient * cubic_derivative * f * (1.0 - f), mix(row.x, row.y, t.y));
}

#ifdef HEIGHT_VERTEX
void displace_detail(Instance item, vec2 uv, vec3 normal, inout vec3 local) {
    uint flags = floatBitsToUint(item.extra.w);
    if ((flags & MAT_REFINED) == 0u) return;
    mat3 linear = mat3(item.model);
    vec3 relative = linear * local + (item.model[3].xyz - scene.eye.xyz);
    float weight = geometry_weight(flags, length(relative));
    if (weight == 0.0 || dot(normal, normal) == 0.0) return;
    float height;
    if ((flags & MAT_TERRAIN) != 0u) {
        vec3 world = relative + scene.eye.xyz;
        float warp = terrain_noise(turn * world * coarse_frequency).w * warp_metres;
        vec3 p = (world + vec3(warp, -warp, warp)) / near_period;
        vec3 w = normal * normal;
        const float triplanar_weight_cutoff = 0.01;
        w = max(w * w - triplanar_weight_cutoff, vec3(0));
        w /= w.x + w.y + w.z;
        height = 0.0;
        if (w.x > 0.0) height += w.x * material_fetch(item.atlas, fract(p.zy)).a;
        if (w.y > 0.0) height += w.y * material_fetch(item.atlas, fract(p.xz)).a;
        if (w.z > 0.0) height += w.z * material_fetch(item.atlas, fract(p.xy)).a;
    } else {
        height = material_fetch(item.atlas, fract(uv)).a;
    }
    float scale = length(linear * normal);
    if (scale > 0.0) local += normal * ((height - detail_plane) * detail_span(flags) * weight / scale);
}
#endif
