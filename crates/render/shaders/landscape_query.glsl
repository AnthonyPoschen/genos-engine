// Stackless traversal of landscape.rs trees in the resident mesh field.
const uint LANDSCAPE_NODE = 8u;
const uint LANDSCAPE_INSTANCE = 14u;
const uint LANDSCAPE_TRIANGLE = 9u;
const float LANDSCAPE_PARALLEL = 1e-12;
const float LANDSCAPE_LIFT = 0.003;
const float LANDSCAPE_START = 0.001;

vec3 landscape_point(uint at) {
    return vec3(mf_f(at), mf_f(at + 1u), mf_f(at + 2u));
}

#ifdef GENOS_RAY_QUERY
// The world forest can have separate static and moving roots in each layer.
// Pad the coarse test for world-space rounding. Only the TLAS decides a hit.
bool landscape_may_hit(vec3 eye, vec3 offset, vec3 direction, float reach, uint mask) {
    uint root = mesh_field.words[4];
    if (root == 0u) return true;
    uint end = root + mesh_field.words[root + uint(mask != 1u)];
    vec3 start = eye + offset;
    vec3 finish = start + direction * reach;
    const float pad = 0.25;
    vec3 lo = min(start, finish) - pad;
    vec3 hi = max(start, finish) + pad;
    uint at = root + 2u;
    [[dont_unroll]] while (at < end) {
        if (!any(greaterThan(landscape_point(at), hi))
            && !any(lessThan(landscape_point(at + 4u), lo))) return true;
        at += mesh_field.words[at + 3u];
    }
    return false;
}
#endif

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
bool landscape_query(vec3 eye, vec3 origin, vec3 toward, bool nearest, inout float limit, out vec3 normal, out uint instance) {
    normal = vec3(0.0);
    instance = 0u;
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
                instance = at;
            }
        }
    }
    return limit < before;
}

bool landscape_query(vec3 eye, vec3 origin, vec3 toward, bool nearest, inout float limit, out vec3 normal) {
    uint unused;
    return landscape_query(eye, origin, toward, nearest, limit, normal, unused);
}
