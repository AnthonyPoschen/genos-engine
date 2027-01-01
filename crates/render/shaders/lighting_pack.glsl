// GI packing helpers shared by the G-buffer and the passes.

vec2 lighting_oct_wrap(vec2 v) {
    return (1.0 - abs(v.yx)) * vec2(v.x >= 0.0 ? 1.0 : -1.0, v.y >= 0.0 ? 1.0 : -1.0);
}

vec2 lighting_oct_encode(vec3 n) {
    n /= abs(n.x) + abs(n.y) + abs(n.z);
    return n.z >= 0.0 ? n.xy : lighting_oct_wrap(n.xy);
}

vec3 lighting_oct_decode(vec2 e) {
    vec3 n = vec3(e, 1.0 - abs(e.x) - abs(e.y));
    if (n.z < 0.0) {
        n.xy = lighting_oct_wrap(n.xy);
    }
    return normalize(n);
}

uint lighting_pack_normal(vec3 n) {
    return packSnorm2x16(lighting_oct_encode(n));
}

vec3 lighting_unpack_normal(uint w) {
    return lighting_oct_decode(unpackSnorm2x16(w));
}

// A normal map tilts the lighting normal, but the lamp shadow ray still
// starts on the mesh. Keep its original normal in word 4's free bits.
// Oct coordinates use 1..127 with exact zero at 64. An empty pair means
// the shading normal already describes the surface.
const float SURFACE_OCT_RANGE = 63.0;
const float SURFACE_OCT_ZERO = 64.0;
// Surface coordinates are 1..127. Reserve x=0,y>0 for thin foliage.
// Its geometric shadow normal falls back to the shading normal.
uint lighting_pack_leaf(float transmission) {
    uint y = uint(round(clamp(transmission,0.,1.) * 126.)) + 1u;
    return ((y & 1u) << 23u) | ((y >> 1u) << 26u);
}

float lighting_leaf(uint material) {
    if ((material & 0x007f0000u) != 0u) return 0.;
    uint y = ((material >> 23u) & 1u) | ((material >> 26u) << 1u);
    return float(y) / 127.;
}

uint lighting_pack_surface_normal(vec3 n) {
    uvec2 oct = uvec2(round(lighting_oct_encode(n) * SURFACE_OCT_RANGE) + SURFACE_OCT_ZERO);
    uint pair = oct.x | (oct.y << 7u);
    return ((pair & 255u) << 16u) | ((pair >> 8u) << 26u);
}

vec3 lighting_surface_normal(uint material, vec3 n) {
    uint pair = ((material >> 16u) & 255u) | ((material >> 26u) << 8u);
    if ((pair & 127u) == 0u) {
        return n;
    }
    vec2 oct = vec2(pair & 127u, pair >> 7u);
    return lighting_oct_decode((oct - SURFACE_OCT_ZERO) / SURFACE_OCT_RANGE);
}

// Shared-exponent RGB (9 bits each, 5-bit exponent): non-negative light in a uint.
uint lighting_pack_rgb9e5(vec3 rgb) {
    const float MAX = 65408.0;
    vec3 c = clamp(rgb, vec3(0.0), vec3(MAX));
    float m = max(c.r, max(c.g, c.b));
    int e = max(-16, int(floor(log2(max(m, 1.0e-30))))) + 1;
    float scale = exp2(float(9 - e));
    if (floor(m * scale + 0.5) >= 512.0) {
        e += 1;
        scale *= 0.5;
    }
    uvec3 q = uvec3(min(floor(c * scale + 0.5), vec3(511.0)));
    return q.r | (q.g << 9u) | (q.b << 18u) | (uint(e + 15) << 27u);
}

vec3 lighting_unpack_rgb9e5(uint w) {
    float scale = exp2(float(int(w >> 27u) - 15 - 9));
    return vec3(float(w & 511u), float((w >> 9u) & 511u), float((w >> 18u) & 511u)) * scale;
}
