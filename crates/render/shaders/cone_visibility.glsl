// The first words after the shared header hold the four bounds of each
// group of 32 analytic shapes. Insert writes them before trace runs.
const uint CONE_BOUND_BINS = 256u;
const uint CONE_BOUND_GROUP = 4u * CONE_BOUND_BINS;
const uint CONE_BOUND_LIMIT = 256u;
const float CONE_BOUND_WIDTH = 0.5;
const float CONE_BOUND_PAD = 0.002;

bool cone_has_bounds() {
    uint groups = (scene.occ_count + 31u) / 32u;
    return scene.occ_count <= CONE_BOUND_LIMIT && pc.dims.x * pc.dims.y >= groups * CONE_BOUND_BINS;
}

void cone_wall_bounds(uint lane) {
    uint first = (lane / CONE_BOUND_BINS) * 32u;
    if (first >= scene.occ_count || !cone_has_bounds()) {
        return;
    }
    uint bin = lane % CONE_BOUND_BINS;
    vec2 low = floor(scene.eye.xz) + (float(bin) - float(CONE_BOUND_BINS / 2u)) * CONE_BOUND_WIDTH;
    uvec2 below = uvec2(0u);
    uvec2 above = uvec2(0u);
    uint count = min(32u, scene.occ_count - first);
    for (uint j = 0u; j < count; j++) {
        Occ occ = scene_occ(first + j);
        vec2 extent = occ_reach(occ) + CONE_BOUND_PAD;
        vec2 center = occ.center_shape.xz;
        below |= uvec2(lessThanEqual(center - extent, low + CONE_BOUND_WIDTH)) << j;
        above |= uvec2(greaterThanEqual(center + extent, low)) << j;
    }
    // The outer bins extend to infinity.
    uint at = CONE_HEADER_WORDS + (lane / CONE_BOUND_BINS) * CONE_BOUND_GROUP + bin;
    cwork.w[at] = bin == 0u ? 0xffffffffu : above.x;
    cwork.w[at + CONE_BOUND_BINS] = bin == 0u ? 0xffffffffu : above.y;
    cwork.w[at + 2u * CONE_BOUND_BINS] = bin == CONE_BOUND_BINS - 1u ? 0xffffffffu : below.x;
    cwork.w[at + 3u * CONE_BOUND_BINS] = bin == CONE_BOUND_BINS - 1u ? 0xffffffffu : below.y;
}

uvec2 cone_bound_bin(vec2 p) {
    vec2 bin = floor((p - floor(scene.eye.xz)) / CONE_BOUND_WIDTH) + float(CONE_BOUND_BINS / 2u);
    return uvec2(clamp(bin, vec2(0.0), vec2(CONE_BOUND_BINS - 1u)));
}

// Only the part between a horizontal receiver and the lamp can cast
// onto it. This also removes the receiver itself when it is a box or
// cylinder top, even when the lamp map cell holds that shape's ID.
bool cone_clip_to_heights(inout Occ occ, float bottom, float top) {
    float low = max(bottom, occ.center_shape.y - CONE_HALF * occ.extent.y);
    float high = min(top, occ.center_shape.y + CONE_HALF * occ.extent.y);
    occ.center_shape.y = CONE_HALF * (low + high);
    occ.extent.y = high - low;
    return occ.extent.y > SCENE_SEGMENT_START;
}

// Project the box onto the plane perpendicular to the lamp ray. Each box
// axis crossed with the ray gives a normal to two parallel outline edges.
// Filtering their signed distances lets both edges meet at a soft corner.
float cone_box_visibility(Occ box, vec3 lamp, vec3 ray, float width) {
    vec3 center = box.center_shape.xyz - lamp;
    if (occ_turned(box)) {
        center.xz = occ_local(box, center.xz);
        ray.xz = occ_local(box, ray.xz);
    }
    vec3 extent = box.extent.xyz;
    extent.y *= CONE_HALF;
    vec3 a = abs(ray);
    vec3 gap = abs(cross(center, ray)) - extent.yzx * a.zxy - extent.zxy * a.yzx;
    vec3 scale = sqrt(a.zxy * a.zxy + a.yzx * a.yzx);
    vec3 distance_to_edge = gap / max(scale, vec3(CONE_TINY));
    vec3 coverage = 1.0 - smoothstep(-width, width, distance_to_edge);
    coverage = mix(vec3(1.0), coverage, greaterThan(scale, vec3(CONE_TINY)));
    return 1.0 - coverage.x * coverage.y * coverage.z;
}

// A cylinder projects to a strip between two elliptical caps. Measure
// the distance to the closer cap in its circular coordinates, then
// convert it back to metres along the projected normal.
float cone_shape_visibility(Occ occ, vec3 lamp, vec3 ray, float width) {
    if (occ_is_box(occ)) {
        return cone_box_visibility(occ, lamp, ray, width);
    }
    vec3 center = occ.center_shape.xyz - lamp;
    float h = occ.extent.y * CONE_HALF;
    float horizontal = length(ray.xz);
    vec2 u = horizontal > CONE_TINY ? ray.xz / horizontal : vec2(1.0, 0.0);
    float side = dot(center.xz, vec2(-u.y, u.x));
    float rise = dot(center.xz, u) * ray.y - center.y * horizontal;
    float cap = max(abs(rise) - h * horizontal, 0.0);
    float slope = max(abs(ray.y), CONE_TINY);
    vec2 q = vec2(side, cap / slope);
    float r = length(q);
    float gap = (r - occ.extent.w) * r / max(length(vec2(side, q.y / slope)), CONE_TINY);
    return r < CONE_TINY ? 0.0 : smoothstep(-width, width, gap);
}

// With a positive radius, require a solid to cover the entire lamp.
// Without the bounds table the centre ray can only prove point visibility.
bool cone_segment_blocked(vec3 a, vec3 b, float radius) {
    if (!cone_has_bounds()) {
        return radius <= 0.0 && scene_segment_blocked(a, b);
    }
    vec3 delta = b - a;
    float dist = length(delta);
    if (dist <= SCENE_SEGMENT_START + SCENE_SEGMENT_END) {
        return false;
    }
    vec3 dir = delta / dist;
    float end = dist - SCENE_SEGMENT_END;
    if (radius <= 0.0 && (min(a.y, b.y) <= 0.0 || (has_roof() && max(a.y, b.y) >= scene.ceiling.x))) {
        SceneHit hit;
        if (scene_ray_masked(a, dir, SCENE_SEGMENT_START, end, SCENE_FLOOR_BIT | SCENE_ROOF_BIT, hit)) {
            return true;
        }
    }
    uvec2 lo = cone_bound_bin(min(a.xz, b.xz));
    uvec2 hi = cone_bound_bin(max(a.xz, b.xz));
    uint at = CONE_HEADER_WORDS;
    for (uint first = 0u; first < scene.occ_count; first += 32u) {
        uint mask = cwork.w[at + lo.x] & cwork.w[at + CONE_BOUND_BINS + lo.y]
                  & cwork.w[at + 2u * CONE_BOUND_BINS + hi.x] & cwork.w[at + 3u * CONE_BOUND_BINS + hi.y];
        while (mask != 0u) {
            uint i = first + uint(findLSB(mask));
            mask &= mask - 1u;
            float enter;
            float leave;
            vec3 n;
            if (i < scene.occ_count && occ_ray(scene_occ(i), a, dir, enter, leave, n)
                    && leave > SCENE_SEGMENT_START && max(enter, SCENE_SEGMENT_START) < end) {
                if (radius > 0.0) {
                    // At the midpoint inside this blocker, the bundle of
                    // rays to the lamp fits in a ball of this radius. Only
                    // discard the map sample if the whole ball fits.
                    float t = CONE_HALF * (max(enter, SCENE_SEGMENT_START) + min(leave, end));
                    float margin = radius * t / dist;
                    Occ inner = scene_occ(i);
                    inner.extent = max(inner.extent - vec4(margin, CONE_HALVES * margin, margin, margin), vec4(0.0));
                    if (!occ_inside(inner, a + dir * t)) {
                        continue;
                    }
                }
                return true;
            }
        }
        at += CONE_BOUND_GROUP;
    }
    return false;
}

bool cone_segment_blocked(vec3 a, vec3 b) {
    return cone_segment_blocked(a, b, 0.0);
}

// Each half of the work buffer holds [probes][cones][visibility] per
// cascade. Each cone can save 63 decisions plus a valid bit. The trace
// still walks the current geometry and reads fresh radiance every time.
const uint CONE_REUSE_VISIBILITY = 1u << 16u;
const uint CONE_VISIBILITY_VALID = 1u << 31u;
bool cone_check_walls = false;
bool cone_visibility_reused = false;
uint cone_visibility_dest = 0u;
uint cone_visibility_index = 0u;
uvec2 cone_visibility_bits = uvec2(0u);

void cone_visibility_begin(int c, uint index, uint dirs, uint bin, uint r) {
    uint limit = pc.params.w;
    // The mask only accelerates fresh queries. A full scene walk yields
    // the same reusable decision, including on very small render targets.
    if (index >= limit) {
        return;
    }
    uint records = cone_cap(c) * dirs * CONE_CONE_WORDS;
    cone_visibility_dest = cone_cones_at(c) + records + 2u * index;
    // Culled and closed cones never reach the march.
    cwork.w[cone_visibility_dest + 1u] = 0u;
    uint prior = cwork.w[r + 20u];
    if ((pc.lamp.x & CONE_REUSE_VISIBILITY) == 0u || prior >= cone_cap(c)) {
        return;
    }
    uint prev_index = prior * dirs + bin;
    if (prev_index >= limit) {
        return;
    }
    // cone_prev_find matched cell, face and level. The chain may still
    // have moved the start onto a different child surface.
    uint prev = cone_prev_cones_at(c) - (cone_cap(c) - prior) * CONE_PROBE_WORDS;
    if (cwork.w[prev + 3u] != cwork.w[r + 3u] ||
            cwork.w[prev + CONE_PROBE_SEATED] != cwork.w[r + CONE_PROBE_SEATED]) {
        return;
    }
    for (uint k = 0u; k < 3u; k++) {
        if (cwork.w[prev + 12u + k] != cwork.w[r + 12u + k] ||
                cwork.w[prev + 16u + k] != cwork.w[r + 16u + k]) {
            return;
        }
    }
    uint read_at = cone_prev_cones_at(c) + records + 2u * prev_index;
    uint high = cwork.w[read_at + 1u];
    if ((high & CONE_VISIBILITY_VALID) != 0u) {
        cone_visibility_bits = uvec2(cwork.w[read_at], high);
        cone_visibility_reused = true;
    }
}

void cone_visibility_store() {
    if (cone_visibility_dest != 0u) {
        cwork.w[cone_visibility_dest] = cone_visibility_bits.x;
        cwork.w[cone_visibility_dest + 1u] = cone_visibility_bits.y | CONE_VISIBILITY_VALID;
    }
}

bool cone_face_hidden(uint t, ivec3 cell, float size, int face) {
    // Count every positive-area face, including dark ones. Lamp movement
    // must never change which segment a bit describes.
    uint ordinal = cone_visibility_index++;
    uint word = min(ordinal >> 5u, 1u);
    uint bit = 1u << (ordinal & 31u);
    if (cone_visibility_reused && ordinal < 63u) {
        return (cone_visibility_bits[word] & bit) != 0u;
    }
    vec3 mean = cone_mean_point(ccoarse.cw[t + CONE_VOXEL_SEAT], cell, size);
    vec3 seat = cone_face_point(t, cell, size, face, mean);
    bool blocked = cone_segment_blocked(cone_horizon_at + CONE_SURFACE_LIFT * cone_horizon_n,
                                        seat + CONE_SURFACE_LIFT * cone_axis(face));
    if (blocked && ordinal < 63u) {
        cone_visibility_bits[word] |= bit;
    }
    return blocked;
}

// Rigid moving meshes are absent from the static field. Resolve their
// filtered solar silhouettes and local diffuse occlusion at the receiver
// every frame. A sparse probe hit would shadow a whole cell as it moved.
const uint CONE_MOVING_OCCLUDERS = 1364u;
const uint CONE_MOVING_STRIDE = 13u;

float cone_moving_visibility(vec3 pos, vec3 n, vec3 toward, bool sun, float reach) {
    const float sun_limit_r2 = 1.5;
    const float sun_min_width = 0.035;
    const float sun_spread = 0.045;
    const float sun_max_width = 0.16;
    const float gap_weight = 3.0;
    const float fade_start_r2 = 6.0;
    const float fade_end_r2 = 12.0;
    const float diffuse_strength = 0.88;
    uint count = cwork.w[CONE_MOVING_OCCLUDERS];
    float visibility = 1.0;
    for (uint i = 0u; i < count; i++) {
        uint at = CONE_MOVING_OCCLUDERS + 1u + i * CONE_MOVING_STRIDE;
        vec3 delta = cone_word3(at) - pos;
        float above = dot(delta, n);
        if (above <= 0.0) {
            continue;
        }
        vec3 half_size = cone_word3(at + 9u);
        float r2 = dot(half_size, half_size);
        float d2 = dot(delta, delta);
        float along = dot(delta, toward);
        if (sun ? (along <= 0.0 || along >= reach || d2 - along * along > sun_limit_r2 * r2)
                : d2 > fade_end_r2 * r2) {
            continue;
        }
        vec3 x = cone_word3(at + 3u);
        vec3 y = cone_word3(at + 6u);
        mat3 frame = mat3(x, y, cross(x, y));
        vec3 local = delta * frame;
        bool cylinder = cwork.w[at + 12u] != 0u;
        if (sun) {
            vec3 ray = toward * frame;
            Occ occ;
            occ.center_shape = vec4(cylinder ? local.yxz : local, cylinder ? 1.0 : 0.0);
            occ.extent = cylinder ? vec4(half_size.y, CONE_HALVES * half_size.x, half_size.y, half_size.y)
                : vec4(half_size.x, CONE_HALVES * half_size.y, half_size.z, 0.0);
            occ.bounce = vec4(0.0, 0.0, 1.0, 0.0);
            float width = clamp(sun_min_width + sun_spread * along,
                                sun_min_width, sun_max_width);
            visibility = min(visibility, cone_shape_visibility(occ, vec3(0.0), cylinder ? ray.yxz : ray, width));
            if (visibility == 0.0) return 0.0;
        } else {
            // Approximate the projected solid angle of the nearest face.
            // Use radial distance for a wheel so spin cannot change coverage.
            vec3 gap = cylinder ? vec3(abs(local.x) - half_size.x, length(local.yz) - half_size.y, 0.0)
                : abs(local) - half_size;
            gap = max(gap, vec3(0.0));
            float area = half_size.x * half_size.z;
            float coverage = area / (area + gap_weight * dot(gap, gap));
            float cosine = above * inversesqrt(max(d2, CONE_TINY));
            float fade = 1.0 - smoothstep(fade_start_r2 * r2, fade_end_r2 * r2, d2);
            visibility = min(visibility, 1.0 - diffuse_strength * coverage * cosine * fade);
        }
    }
    return visibility;
}

float cone_moving_visibility(vec3 pos, vec3 n, vec3 toward, bool sun) {
    return cone_moving_visibility(pos, n, toward, sun, 1e30);
}
