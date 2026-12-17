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

vec3 landscape_inverse(vec3 d) {
    return 1.0 / mix(d, vec3(LANDSCAPE_PARALLEL), lessThan(abs(d), vec3(LANDSCAPE_PARALLEL)));
}

bool landscape_box(uint at, vec3 eye, vec3 origin, vec3 inv) {
    precise vec3 a = (landscape_point(at) - eye - origin) * inv;
    precise vec3 b = (landscape_point(at + 4u) - eye - origin) * inv;
    vec3 lo = min(a, b);
    vec3 hi = max(a, b);
    return max(max(lo.x, lo.y), max(lo.z, LANDSCAPE_START)) <= min(hi.x, min(hi.y, hi.z));
}

bool landscape_hit(uint at, vec3 eye, vec3 origin, vec3 dir) {
    precise vec3 s = origin - (landscape_point(at) - eye);
    vec3 e1 = landscape_point(at + 3u);
    vec3 e2 = landscape_point(at + 6u);
    vec3 p = cross(dir, e2);
    float det = dot(e1, p);
    vec3 q = cross(s, e1);
    vec3 uvt = vec3(dot(s, p), dot(dir, q), dot(e2, q)) / det;
    return abs(det) > LANDSCAPE_PARALLEL && uvt.z > LANDSCAPE_START
        && min(uvt.x, uvt.y) >= 0.0 && uvt.x + uvt.y <= 1.0;
}

bool landscape_mesh(uint root, vec3 eye, vec3 origin, vec3 dir) {
    vec3 inv = landscape_inverse(dir);
    uint end = root + mesh_field.words[root + 3u];
    uint at = root;
    [[dont_unroll]] while (at < end) {
        uint next = at + mesh_field.words[at + 3u];
        if (!landscape_box(at, eye, origin, inv)) {
            at = next;
            continue;
        }
        uint count = mesh_field.words[at + 7u];
        at += LANDSCAPE_NODE;
        [[dont_unroll]] for (uint i = 0u; i < count; i++, at += LANDSCAPE_TRIANGLE) {
            if (landscape_hit(at, eye, origin, dir)) return true;
        }
    }
    return false;
}

bool landscape_occluded(vec3 eye, vec3 origin, vec3 toward) {
    uint root = mesh_field.words[4];
    if (root == 0u) return false;
    vec3 inv = landscape_inverse(toward);
    uint end = root + mesh_field.words[root + 3u];
    uint at = root;
    [[dont_unroll]] while (at < end) {
        uint next = at + mesh_field.words[at + 3u];
        if (!landscape_box(at, eye, origin, inv)) {
            at = next;
            continue;
        }
        uint count = mesh_field.words[at + 7u];
        at += LANDSCAPE_NODE;
        [[dont_unroll]] for (uint i = 0u; i < count; i++, at += LANDSCAPE_INSTANCE) {
            mat3 rotation = transpose(mat3(landscape_point(at + 1u),
                landscape_point(at + 5u), landscape_point(at + 9u)));
            vec3 translation = vec3(mf_f(at + 4u), mf_f(at + 8u), mf_f(at + 12u));
            if (landscape_mesh(root + mesh_field.words[at], rotation * eye + translation,
                               rotation * origin, rotation * toward))
                return true;
        }
    }
    return false;
}

bool landscape_blocked(uvec2 p, vec3 normal, vec3 toward) {
    // Keep the eye separate until after subtracting it from the geometry.
    // At 20 km, adding a close pixel's offset to the eye loses millimetres.
    vec3 eye = lighting_eye_origin(p);
    float distance_m = uintBitsToFloat(gbuf_word(p.y * pc.dims.x + p.x, 0u));
    vec3 origin = lighting_eye_dir(p) * distance_m
        + normal * (dot(normal, toward) < 0.0 ? -LANDSCAPE_LIFT : LANDSCAPE_LIFT);
    return landscape_occluded(eye, origin, toward);
}

vec3 landscape_sun(vec3 light, uvec2 p, vec3 normal) {
    if (mesh_field.words[4] == 0u || !any(greaterThan(light, vec3(0.0)))) return light;
    Lamp lamp = scene_lamp(cwork.w[CONE_SUN_INDEX]);
    return landscape_blocked(p, normal, -normalize(lamp.pos.xyz)) ? vec3(0.0) : light;
}
