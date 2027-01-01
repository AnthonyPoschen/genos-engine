// Ground::append_visibility appends the surface directory and the diffuse
// transfer data to the coarse field. IDs start at one. Zero is a black hit.
const uint LAND_SKY = 65535u;
const uint LAND_GROUND = 65534u;
const uint LAND_LINK_PAIRS = 64u;
uint land_level = 0u;
uint land_side() { return land_level == 0u ? 128u : 256u; }
float land_step() {
    const float LAND_NEAR_STEP = 0.25;
    return land_level == 0u ? LAND_NEAR_STEP : 1.0;
}
// Match the projection and grid spacing in cone_field/ground.rs.
const float LAND_MIN_UP = 0.5;
const float LAND_UP_TOLERANCE = 0.05;
const float LAND_SIDE_TOLERANCE = 0.08;
const float LAND_MIN_ALIGNMENT = 0.90;
// A joint can expose a dark surface only 2 cm below the panel tops.
const float LAND_PLANE_TOLERANCE = 0.015;
const float LAND_OLD_PLANE_TOLERANCE = 0.06;
const uint CONE_LANDSCAPE_PLANE_FLAG = 1u << 26u;
// Tangent rays store distance as a signed fraction of their reach.
const float LAND_REACH_STEPS = 2.0;
float land_reach() { return LAND_REACH_STEPS * land_step(); }
const float LAND_EDGE_MIN_DISTANCE = -0.003;

layout(std430, set = 0, binding = 22) buffer LandscapeCache {
    uint words[];
} landscape_cache;

uint land_directory() {
    return ctab.head.x * ctab.head.y * ctab.head.z * CONE_VOXEL;
}
uint land_regions() {
    return ccoarse.cw[land_directory()+1u];
}
uint land_base() {
    return land_level == 0u ? ccoarse.cw[land_directory()] : ccoarse.cw[land_regions()+land_level];
}
uint land_word(uint at) {
    return land_level == 0u ? ccoarse.cw[at] : landscape_cache.words[at];
}
void land_store(uint at, uint value) {
    if (land_level == 0u) ccoarse.cw[at] = value;
    else landscape_cache.words[at] = value;
}
vec3 land_vec(uint i) {
    return uintBitsToFloat(uvec3(land_word(i), land_word(i+1u), land_word(i+2u)));
}
uint land_columns() { return land_base() + 7u; }
uint land_point(uint id) {
    return land_columns() + 7u * land_side() * land_side() + (id - 1u) * 10u;
}
// Ground::append_visibility stores the next sample in the low half
// and the TLAS instance custom index in the high half. Zero has no owner.
uint land_next(uint point) {
    return land_word(point + 9u) & 0xffffu;
}
uint land_count() {
    return land_word(land_base()+3u);
}
uint land_value_offset(uint id) {
    return (id-1u) * 8u;
}
uint land_values(uint id) {
    return land_point(land_count()+1u) + land_value_offset(id);
}
// Keep the point sum outside the two alternating exchange slots and
// the last published irradiance. The gather still reads eight-word records.
uint land_lamps(uint id) {
    return land_values(land_count()+1u) + (id-1u);
}
uint land_links(uint id) {
    // Store a row per pair. Neighbouring receivers read adjacent words
    // during each of the seven irradiance exchanges.
    return land_lamps(id) + land_count();
}
int land_axis(vec3 n) {
    return abs(n.y) >= LAND_MIN_UP ? 1 : (abs(n.x) >= abs(n.z) ? 0 : 2);
}
// Quantized receiver normals and the original triangles can fall on
// opposite sides of a projection boundary.
int land_alternate(vec3 n, int axis) {
    if (abs(abs(n.y)-LAND_MIN_UP) < LAND_UP_TOLERANCE) return axis == 1 ? (abs(n.x)>=abs(n.z) ? 0 : 2) : 1;
    if (axis != 1 && abs(abs(n.x)-abs(n.z)) < LAND_SIDE_TOLERANCE) return 2-axis;
    return axis;
}
vec2 land_uv(vec3 p, int ax) {
    return vec2(p[(ax+2)%3], p[(ax+1)%3]);
}
// The four tangent rays at a sample find nearby edges, e.g. a wall
// crossing an otherwise continuous floor. Reject interpolation through it.
bool land_connected(uint id, vec3 delta) {
    uint at = land_values(id)+4u;
    uvec4 planes = uvec4(land_word(at), land_word(at+1u), land_word(at+2u), land_word(at+3u));
    if (planes == uvec4(0u)) return true;
    [[unroll]] for (uint i=0u; i<4u; ++i) {
        vec4 plane = unpackSnorm4x8(planes[i]);
        if (dot(plane.xyz,delta) + land_reach()*plane.w < LAND_EDGE_MIN_DISTANCE) return false;
    }
    return true;
}
uint land_column(ivec2 uv, uint side) {
    if (any(lessThan(uv,ivec2(0))) || any(greaterThanEqual(uv,ivec2(land_side())))) return 0u;
    uint column = (side * land_side() + uint(uv.y))*land_side() + uint(uv.x);
    return land_word(land_columns()+column);
}
// Test distance from the actual plane. A parallel surface just behind a
// thin sheet cannot lend it light, even if both share a voxel.
uint land_match(ivec2 uv, int ax, vec3 pos, vec3 n) {
    float tolerance = (pc.lamp.x & CONE_LANDSCAPE_PLANE_FLAG) != 0u
        ? LAND_PLANE_TOLERANCE : LAND_OLD_PLANE_TOLERANCE;
    uint id = land_column(uv, uint(ax*2) + uint(n[ax] < 0.0));
    while (id != 0u) {
        uint t = land_point(id);
        vec3 normal = land_vec(t+3u);
        vec3 delta = pos-land_vec(t);
        if (dot(n,normal) > LAND_MIN_ALIGNMENT && abs(dot(delta,normal)) < tolerance &&
            land_connected(id,delta)) return id;
        id = land_next(t);
    }
    return 0u;
}

// A hardware ray supplies a position, but no geometric normal. Only
// accept a unique front-facing sample from the fine surface grid. Reject
// seams, silhouettes and competing planes rather than choosing a side.
// The caller only enables this on a completed, current lighting solve.
bool land_reflected(vec3 pos, vec3 ray, uint owner, out vec3 light) {
    if (owner == 0u) return false;
    const float min_facing = 0.25;
    land_level = 0u;
    uint grid = land_base();
    if (grid == 0u) return false;
    vec3 local = pos - land_vec(grid);
    float size = land_step();
    vec3 cells = local / size;
    if (any(lessThan(cells, vec3(0))) || any(greaterThanEqual(cells, vec3(land_side())))) return false;
    uint chosen = 0u;
    for (int ax = 0; ax < 3; ++ax) {
        ivec2 uv = ivec2(land_uv(cells, ax));
        for (uint side = 0u; side < 2u; ++side) {
            uint id = land_column(uv, uint(2*ax) + side);
            while (id != 0u) {
                uint point = land_point(id);
                vec3 n = land_vec(point + 3u);
                vec3 delta = pos - land_vec(point);
                if (dot(n, ray) < -min_facing && abs(dot(n, delta)) < LAND_PLANE_TOLERANCE &&
                    dot(delta, delta) <= size * size && land_connected(id, delta)) {
                    if (chosen != 0u || (land_word(point + 9u) >> 16u) != owner) return false;
                    chosen = id;
                }
                id = land_next(point);
            }
        }
    }
    if (chosen == 0u) return false;
    uint values = land_values(chosen);
    vec3 direct = lighting_unpack_rgb9e5(land_word(values));
    vec3 bounce = lighting_unpack_rgb9e5(land_word(values + 3u));
    light = direct + land_vec(land_point(chosen) + 6u) * (bounce / CONE_PI);
    return true;
}
