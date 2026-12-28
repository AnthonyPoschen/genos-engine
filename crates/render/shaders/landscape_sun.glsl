// Stackless traversal of landscape.rs trees in the resident mesh field.
const uint LANDSCAPE_NODE = 8u;
const uint LANDSCAPE_INSTANCE = 13u;
const uint LANDSCAPE_TRIANGLE = 9u;
const float LANDSCAPE_PARALLEL = 1e-12;
const float LANDSCAPE_LIFT = 0.003;
const float LANDSCAPE_START = 0.001;

vec3 landscape_point(uint at) {
    return vec3(mf_f(at), mf_f(at + 1u), mf_f(at + 2u));
}

vec3 landscape_local(mat3 rotation, vec3 point, vec3 translation) {
    // Rotating world coordinates first can lose more than the ray lift.
    precise vec3 delta = point - translation;
    return rotation * delta;
}

vec3 landscape_inverse(vec3 d) {
    return 1.0 / mix(d, vec3(LANDSCAPE_PARALLEL), lessThan(abs(d), vec3(LANDSCAPE_PARALLEL)));
}

bool landscape_box(uint at, vec3 eye, vec3 origin, vec3 inv, float limit) {
    precise vec3 a = (landscape_point(at) - eye - origin) * inv;
    precise vec3 b = (landscape_point(at + 4u) - eye - origin) * inv;
    vec3 lo = min(a, b);
    vec3 hi = max(a, b);
    return max(max(lo.x, lo.y), max(lo.z, LANDSCAPE_START)) <= min(limit, min(hi.x, min(hi.y, hi.z)));
}

bool landscape_hit(uint at, vec3 eye, vec3 origin, vec3 dir, bool nearest, inout float limit, inout vec3 normal) {
    precise vec3 s = origin - (landscape_point(at) - eye);
    vec3 e1 = landscape_point(at + 3u);
    vec3 e2 = landscape_point(at + 6u);
    vec3 p = cross(dir, e2);
    float det = dot(e1, p);
    vec3 q = cross(s, e1);
    vec3 uvt = vec3(dot(s, p), dot(dir, q), dot(e2, q)) / det;
    if (abs(det) > LANDSCAPE_PARALLEL && uvt.z > LANDSCAPE_START && uvt.z < limit
        && min(uvt.x, uvt.y) >= 0.0 && uvt.x + uvt.y <= 1.0) {
        if (nearest) {
            limit = uvt.z;
            normal = cross(e1, e2) * sign(det);
        }
        return true;
    }
    return false;
}

bool landscape_mesh(uint root, vec3 eye, vec3 origin, vec3 dir, bool nearest, inout float limit, inout vec3 normal) {
    vec3 inv = landscape_inverse(dir);
    float before = limit;
    uint end = root + mesh_field.words[root + 3u];
    uint at = root;
    [[dont_unroll]] while (at < end) {
        uint next = at + mesh_field.words[at + 3u];
        if (!landscape_box(at, eye, origin, inv, limit)) {
            at = next;
            continue;
        }
        uint count = mesh_field.words[at + 7u];
        at += LANDSCAPE_NODE;
        [[dont_unroll]] for (uint i = 0u; i < count; i++, at += LANDSCAPE_TRIANGLE) {
            if (landscape_hit(at, eye, origin, dir, nearest, limit, normal) && !nearest) return true;
        }
    }
    return limit < before;
}

// Shadow queries mesh_end at any blocker. Diffuse visibility needs the first
// triangle and its normal facing the ray origin, including on thin walls.
bool landscape_query(vec3 eye, vec3 origin, vec3 toward, bool nearest, inout float limit, out vec3 normal) {
    normal = vec3(0.0);
    uint root = mesh_field.words[4];
    if (root == 0u) return false;
    vec3 inv = landscape_inverse(toward);
    float before = limit;
    uint end = root + mesh_field.words[root + 1u];
    uint at = root + 2u;
    [[dont_unroll]] while (at < end) {
        uint next = at + mesh_field.words[at + 3u];
        if (!landscape_box(at, eye, origin, inv, limit)) {
            at = next;
            continue;
        }
        uint count = mesh_field.words[at + 7u];
        at += LANDSCAPE_NODE;
        [[dont_unroll]] for (uint i = 0u; i < count; i++, at += LANDSCAPE_INSTANCE) {
            // A zero offset retires a static reference after its owner moves.
            if (mesh_field.words[at] == 0u) continue;
            mat3 rotation = transpose(mat3(landscape_point(at + 1u),
                landscape_point(at + 5u), landscape_point(at + 9u)));
            vec3 translation = vec3(mf_f(at + 4u), mf_f(at + 8u), mf_f(at + 12u));
            vec3 local = vec3(0.0);
            if (landscape_mesh(root + mesh_field.words[at], landscape_local(rotation, eye, translation),
                               rotation * origin, rotation * toward, nearest, limit, local)) {
                if (!nearest) return true;
                normal = local * rotation;
            }
        }
    }
    return limit < before;
}

// A point lamp only sees blockers between the receiver and the bulb.
// Use the resident triangle tree even outside the camera's voxel field.
// Walk both levels in one loop so adjacent rays can test boxes together
// even when only some have entered a mesh. Keep the world cursor parked
// at the next instance until the current mesh runs out of nodes.
bool landscape_lamp_blocked(uint id, bool structural, vec3 lamp, vec3 ray, float limit, out bool trim) {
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
        bool hit = landscape_box(at, mesh ? eye : lamp, vec3(0.0), mesh ? inv : world_inv, limit);
        uint after = hit ? at + LANDSCAPE_NODE : next;
        if (!hit) count = 0u;
        if (mesh) {
            node = after + count * LANDSCAPE_TRIANGLE;
            vec3 normal = vec3(0);
            [[dont_unroll]] for (uint i = 0u; i < count; i++, after += LANDSCAPE_TRIANGLE) {
                if (landscape_hit(after, eye, vec3(0.0), dir, false, limit, normal)) return true;
            }
        } else {
            cursor = after;
            instances = count;
        }
    }
    return false;
}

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
    bool trim;
    // Start at the light so nearby receivers traverse the same branches.
    if (!landscape_lamp_blocked(id, fade >= 1.0, target, -toward / limit, limit, trim)) return 1.0;
    return trim ? fade : 0.0;
}

// Spotlights, startup and probe-ranked scenes use the complete tree.
float landscape_lamp_visibility(vec3 from, vec3 target, bool mapped) {
    return landscape_lamp_visibility(~0u, from, target, mapped);
}

bool landscape_occluded(vec3 eye, vec3 origin, vec3 toward) {
    vec3 normal;
    float limit = 1e30;
    return landscape_query(eye, origin, toward, false, limit, normal);
}

bool landscape_blocked(uvec2 p, vec3 normal, vec3 toward) {
    // Keep the eye separate until after subtracting it from the geometry.
    // At 20 km, adding a close pixel's offset to the eye loses millimetres.
    vec3 eye = lighting_eye_origin(p);
    uint pixel = p.y * pc.dims.x + p.x;
    float distance_m = uintBitsToFloat(gbuf_word(pixel, 0u));
    vec3 origin = lighting_eye_dir(p) * distance_m
        + normal * (dot(normal, toward) < 0.0 ? -LANDSCAPE_LIFT : LANDSCAPE_LIFT + gbuf_recess(pixel));
    return landscape_occluded(eye, origin, toward);
}

vec3 landscape_sun(vec3 light, uvec2 p, vec3 normal) {
    if (mesh_field.words[4] == 0u || !any(greaterThan(light, vec3(0.0)))) return light;
    Lamp lamp = scene_lamp(cwork.w[CONE_SUN_INDEX]);
    return landscape_blocked(p, normal, -normalize(lamp.pos.xyz)) ? vec3(0.0) : light;
}
