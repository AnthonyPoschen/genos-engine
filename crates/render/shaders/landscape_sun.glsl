#include "landscape_query.glsl"

#ifdef GENOS_RAY_QUERY
// The instance transforms and rays share a camera-near anchor. Keep the
// surface offset separate until after subtracting large world coordinates.
bool landscape_ray(vec3 eye, vec3 offset, vec3 direction, float reach, uint mask, bool check_trim, out bool trim) {
    trim = false;
    if (!landscape_may_hit(eye, offset, direction, reach, mask)) return false;
    const uint at = CONE_HEADER_WORDS - 5u;
    uvec2 handle = uvec2(cwork.w[at], cwork.w[at + 1u]);
    vec3 anchor = cone_word3(at + 2u);
    precise vec3 from = (eye - anchor) + offset;
    rayQueryEXT ray;
    rayQueryInitializeEXT(ray, accelerationStructureEXT(handle),
        gl_RayFlagsTerminateOnFirstHitEXT, mask, from, LANDSCAPE_START, direction, reach);
    while (rayQueryProceedEXT(ray)) {}
    if (rayQueryGetIntersectionTypeEXT(ray, true) == gl_RayQueryCommittedIntersectionNoneEXT) return false;
    if (check_trim) {
        const uint TRIM_BIT = 1u << 16u;
        trim = (uint(rayQueryGetIntersectionInstanceCustomIndexEXT(ray, true)) & TRIM_BIT) != 0u;
    }
    return true;
}

bool landscape_ray(vec3 eye, vec3 offset, vec3 direction, float reach, uint mask) {
    bool unused;
    return landscape_ray(eye, offset, direction, reach, mask, false, unused);
}
#endif

// A point lamp only sees blockers between the receiver and the bulb.
// Use the resident triangle tree even outside the camera's voxel field.
// Walk both levels in one loop so adjacent rays can test boxes together
// even when only some have entered a mesh. Keep the world cursor parked
// at the next instance until the current mesh runs out of nodes.
bool landscape_shadow_hit(uint id, bool structural, vec3 lamp, vec3 origin, vec3 ray, float limit, out bool trim, out uvec2 blocker) {
    blocker = uvec2(0u);
    uint root = mesh_field.words[4];
    uint split = root + mesh_field.words[root];
    uint end = structural ? split : root + mesh_field.words[root + 1u];
    uint cursor = root + 2u;
#ifdef CONE_GATHER_STARTS
    if (id < CONE_INDEXED_LAMPS && limit <= CONE_START_REACH) {
        uint octant = (ray.x > 0.0 ? 1u : 0u) | (ray.y > 0.0 ? 2u : 0u) | (ray.z > 0.0 ? 4u : 0u);
        cursor = cwork.w[cone_starts_at() + id * 8u + octant];
    }
#endif
    uint instances = 0u;
    uint node = 0u;
    uint mesh_end = 0u;
    vec3 eye = lamp;
    vec3 offset_eye = origin;
    vec3 dir = ray;
    vec3 inv = landscape_inverse(ray);
    vec3 world_inv = inv;
    trim = false;
    [[dont_unroll]] while (true) {
        bool mesh = node < mesh_end;
        if (!mesh && instances > 0u) {
            uint item = cursor;
            cursor += LANDSCAPE_INSTANCE;
            --instances;
            uint offset = mesh_field.words[item];
            // Retired static reference to an object that moved.
            if (offset == 0u) continue;
            mat3 rotation = transpose(mat3(landscape_point(item + 1u),
                landscape_point(item + 5u), landscape_point(item + 9u)));
            vec3 translation = vec3(mf_f(item + 4u), mf_f(item + 8u), mf_f(item + 12u));
            eye = landscape_local(rotation, lamp, translation);
            offset_eye = rotation * origin;
            dir = rotation * ray;
            inv = landscape_inverse(dir);
            trim = item >= split;
            node = root + offset;
            mesh_end = node + mesh_field.words[node + 3u];
            mesh = true;
        }
        // The last instance can advance cursor to end before its mesh is tested.
        if (!mesh && cursor >= end) return false;
        uint at = mesh ? node : cursor;
        uint next = at + mesh_field.words[at + 3u];
        uint count = mesh_field.words[at + 7u];
        bool hit = landscape_box(at, mesh ? eye : lamp, mesh ? offset_eye : origin, mesh ? inv : world_inv, limit);
        uint after = hit ? at + LANDSCAPE_NODE : next;
        if (!hit) count = 0u;
        if (mesh) {
            node = after + count * LANDSCAPE_TRIANGLE;
            vec3 normal = vec3(0);
            [[dont_unroll]] for (uint i = 0u; i < count; i++, after += LANDSCAPE_TRIANGLE) {
                if (landscape_hit(after, eye, offset_eye, dir, false, limit, normal)) {
                    blocker = uvec2(cursor - LANDSCAPE_INSTANCE, after);
                    return true;
                }
            }
        } else {
            cursor = after;
            instances = count;
        }
    }
    return false;
}

bool landscape_lamp_blocked(uint id, bool structural, vec3 lamp, vec3 ray, float limit, out bool trim, out uvec2 blocker) {
    return landscape_shadow_hit(id, structural, lamp, vec3(0.0), ray, limit, trim, blocker);
}

#ifdef CONE_GATHER_STARTS
// A direction only predicts the blocker. Intersect the actual finite ray
// against that triangle in instance space before skipping the full walk.
bool landscape_near_hit(uint id, vec3 lamp, vec3 ray, float limit) {
    vec2 uv = ray.xy / dot(abs(ray), vec3(1.0));
    if (ray.z < 0.0) uv = (1.0 - abs(uv.yx)) * mix(vec2(-1), vec2(1), greaterThanEqual(uv, vec2(0)));
    uvec2 cell = min(uvec2((uv * 0.5 + 0.5) * float(CONE_SIDE)), uvec2(CONE_SIDE - 1u));
    uint slot = cone_blocker_at(id, cell);
    uint item = cwork.w[slot];
    if (item == 0u) return false;
    mat3 rotation = transpose(mat3(landscape_point(item + 1u),
        landscape_point(item + 5u), landscape_point(item + 9u)));
    vec3 translation = vec3(mf_f(item + 4u), mf_f(item + 8u), mf_f(item + 12u));
    vec3 unused = vec3(0);
    return landscape_hit(cwork.w[slot + 1u], landscape_local(rotation, lamp, translation), vec3(0), rotation * ray, false, limit, unused);
}
#endif

float landscape_lamp_visibility(uint id, vec3 from, vec3 target, bool mapped) {
    if (mesh_field.words[4] == 0u) return 1.0;
    vec3 toward = target - from;
    float limit = length(toward);
    if (limit <= LANDSCAPE_START) return 1.0;
    // Map refinement can replace the blended share, so mapped lamps keep
    // both trees. Other lamps fade only trim hits, never solid blockers.
    const float TRIM_FADE_START = 50.0;
    const float TRIM_FADE_END = 100.0;
    float fade = mapped ? 0.0 : smoothstep(TRIM_FADE_START, TRIM_FADE_END, distance(scene.eye.xyz, from));
#ifdef GENOS_RAY_QUERY
    // The software forest visits structural geometry before trim. Within
    // the trim fade interval an opaque wall still wins behind a trim hit.
    vec3 ray = -toward / limit;
    bool trim;
    if (!landscape_ray(target, vec3(0), ray, limit, fade >= 1.0 ? 1u : 3u,
            fade > 0.0 && fade < 1.0, trim)) return 1.0;
    if (!trim || landscape_ray(target, vec3(0), ray, limit, 1u)) return 0.0;
    return fade;
#else
#ifdef CONE_GATHER_STARTS
    if (id < CONE_INDEXED_LAMPS && landscape_near_hit(id, target, -toward / limit, limit)) return 0.0;
#endif
    bool trim;
    uvec2 unused;
    // Start at the light so nearby receivers traverse the same branches.
    if (!landscape_lamp_blocked(id, fade >= 1.0, target, -toward / limit, limit, trim, unused)) return 1.0;
    return trim ? fade : 0.0;
#endif
}

// Spotlights, startup and probe-ranked scenes use the complete tree.
float landscape_lamp_visibility(vec3 from, vec3 target, bool mapped) {
    return landscape_lamp_visibility(~0u, from, target, mapped);
}

bool landscape_occluded(vec3 eye, vec3 origin, vec3 toward) {
#ifdef GENOS_RAY_QUERY
    return landscape_ray(eye, origin, toward, 1e30, 3u);
#else
    vec3 normal;
    float limit = 1e30;
    return landscape_query(eye, origin, toward, false, limit, normal);
#endif
}

bool landscape_blocked(uint pixel, LightingReceiver receiver, vec3 normal, vec3 toward) {
    // Keep the eye separate until after subtracting it from the geometry.
    // At 20 km, adding a close pixel's offset to the eye loses millimetres.
    vec3 eye = receiver.eye;
    vec3 origin = receiver.offset + normal * (dot(normal, toward) < 0.0
        ? -LANDSCAPE_LIFT : LANDSCAPE_LIFT + gbuf_unpack_recess(receiver.material));
#ifdef GENOS_RAY_QUERY
    return landscape_ray(eye, origin, toward, 1e30, 3u);
#elif defined(CONE_SUN_BLOCKERS)
    // The previous blocker is a candidate only. Trace today's ray in
    // instance space, preserving the separate eye and lifted offset.
    uint slot = cone_specular_at() + pc.dims.x * pc.dims.y + 2u * pixel;
    uint item = cwork.w[slot];
    float limit = 1e30;
    vec3 unused;
    if (item != 0u) {
        mat3 rotation = transpose(mat3(landscape_point(item + 1u),
            landscape_point(item + 5u), landscape_point(item + 9u)));
        vec3 translation = vec3(mf_f(item + 4u), mf_f(item + 8u), mf_f(item + 12u));
        if (landscape_hit(cwork.w[slot + 1u], landscape_local(rotation, eye, translation),
                rotation * origin, rotation * toward, false, limit, unused)) return true;
    }
    uvec2 blocker;
    bool trim;
    bool hit = landscape_shadow_hit(~0u, false, eye, origin, toward, limit, trim, blocker);
    if (hit || item != 0u) {
        cwork.w[slot] = blocker.x;
        cwork.w[slot + 1u] = blocker.y;
    }
    return hit;
#else
    return landscape_occluded(eye, origin, toward);
#endif
}

vec3 landscape_sun(vec3 light, uint pixel, LightingReceiver receiver, vec3 normal) {
    if (mesh_field.words[4] == 0u || !any(greaterThan(light, vec3(0.0)))) return light;
    Lamp lamp = scene_lamp(cwork.w[CONE_SUN_INDEX]);
    return landscape_blocked(pixel, receiver, normal, -normalize(lamp.pos.xyz)) ? vec3(0.0) : light;
}
