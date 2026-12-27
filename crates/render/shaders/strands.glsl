#include "grass_palette.glsl"
#include "grass_tuft.glsl"
// One translation record per guide. Grass stores the exact root in the
// position attribute, the guide coordinates in weights.xy and the cross
// section in weights.zw. Plain strand ribbons keep their own bind pose.
vec2 grass_fade(float d, float phase, uint grid) {
    if (grid == 0u) return vec2(1);
    // Stagger the last few metres of full-detail leaves.
    const vec2 blade_exit = vec2(3.0, 4.75);
    const float blade_jitter = 1.25;
    float area = 1. - smoothstep(blade_exit.x, blade_exit.y, d - blade_jitter * phase);
    float height = sqrt(sqrt(area));
    return vec2(height, height * height * height);
}

// Each resident triangle carries one root. Instances select the three
// triangles of a leaf, a flowering stem or a group of oat spikelets.
vec2 grass_blade(uint id, uint kind, inout vec3 color) {
    uint triangle = uint(gl_InstanceIndex) & 65535u;
    uint corner = id % 3u;
    if (id < 3u) {
        const float middle = 0.5;
        const vec2 taper = vec2(0.48, 0.79);
        const vec3 shade = vec3(0.25, 0.94, 0.065);
        const vec2 leaf[9] = vec2[](
            vec2(0,-1), vec2(0,1), vec2(middle,-1),
            vec2(middle,-1), vec2(0,1), vec2(middle,1),
            vec2(middle,-1), vec2(middle,1), vec2(1,0));
        vec2 point = leaf[triangle * 3u + corner];
        if (point.x == middle) point.y *= kind == 1u ? taper.x : taper.y;
        color *= shade.x + shade.y * point.x + shade.z * point.y;
        return point;
    }
    const vec2 oat_shape = vec2(0.81, 0.55);
    const vec2 rye_shape = vec2(0.87, 0.43);
    const vec3 oat_color = vec3(0.72, 0.60, 0.30);
    const vec3 rye_color = vec3(0.53, 0.58, 0.22);
    bool oat = kind == 3u;
    vec2 shape = oat ? oat_shape : rye_shape;
    float neck = shape.x;
    if (id < 6u && triangle == 0u) {
        const float stem_width = 0.27;
        const vec2 stem_shade = vec2(0.35, 0.66);
        vec2 stem = corner == 2u ? vec2(neck, 0) : vec2(0, corner == 0u ? -stem_width : stem_width);
        color *= stem_shade.x + stem_shade.y * stem.x;
        return stem;
    }
    color = oat ? oat_color : rye_color;
    if (id >= 6u) {
        const vec3 spikelets[3] = vec3[](vec3(0.86, 0.79, 1.9), vec3(0.91, 0.84, -1.7), vec3(0.95, 0.90, 1.48));
        const vec2 spike_shade = vec2(0.68, 0.92);
        const vec2 shoulder = vec2(0.012, 0.82);
        vec3 spike = spikelets[triangle];
        if (corner == 0u) return vec2(spike.x, 0);
        color *= corner == 1u ? spike_shade.x : spike_shade.y;
        return corner == 1u ? spike.yz : vec2(spike.x - shoulder.x, spike.z * shoulder.y);
    }
    const float widest = 0.38;
    const vec2 ear_shade = vec2(0.84, 0.11);
    float mid = neck + (1. - neck) * widest;
    float width = shape.y;
    vec2 ear[6] = vec2[](
        vec2(neck, 0), vec2(mid, width), vec2(mid, -width),
        vec2(mid, -width), vec2(mid, width), vec2(1, 0));
    vec2 point = ear[(triangle - 1u) * 3u + corner];
    color *= ear_shade.x + ear_shade.y * point.y;
    return point;
}

void deform_vertex(Instance item, vec2 uv, uvec4 joints, vec4 weights,
                   inout vec3 position, inout vec3 normal, inout vec3 albedo) {
    // One placement per Vulkan instance in binding 8.
    if ((item.ids.w & 0x80000000u) != 0u) {
        BoneDq plant = bones.items[item.ids.z + (uint(gl_InstanceIndex) & 65535u)];
        vec2 cs = plant.dual.xy;
        mat2 yaw = mat2(cs, vec2(-cs.y, cs.x));
        position.xz = yaw * position.xz;
        normal.xz = yaw * normal.xz;
        // Cubic Bezier offsets [0, 0, tip * (0.4, 0.2), tip] anchor the root
        // and its tangent. Shear normals by the inverse transpose.
        vec2 tip = plant.dual.zw;
        if (any(notEqual(tip, vec2(0)))) {
            float h = clamp(position.y, 0., 1.);
            const vec2 a = vec2(1.2, 0.6);
            vec2 b = h * (1. - a);
            position.xz += tip * (h * h) * (a + b);
            const vec2 derivative = vec2(2., 3.);
            if (position.y <= 1.)
                normal.y -= dot(normal.xz, tip * h * (derivative.x * a + derivative.y * b));
        }
        position = position * plant.real.w + plant.real.xyz;
        return;
    }
    const uint MAT_STRAND = 1u << 25u;
    if ((floatBitsToUint(item.extra.w) & MAT_STRAND) == 0u) {
        skin_dqs(item.ids.z, item.ids.w, joints, weights, position, normal);
        return;
    }

    const float midpoint = 0.5;
    const float lower_bend = 0.35;
    const float upper_bend = 1.35;
    bool grass = joints.z != 0u;
    if (grass && joints.y >= 4u) {
        grass_tuft(item, uv, joints, weights, position, normal, albedo);
        return;
    }
    float height = uv.y;
    float distance_m = 0.0;
    if (grass) {
        const float offset_scale = 4.0;
        const float phase_scale = 1.0 / 65535.0;
        distance_m = distance(position, scene.eye.xyz);
        float d = distance_m / max(1.0, float(joints.y));
        vec2 fade = grass_fade(d, float(joints.w) * phase_scale, joints.y);
        height *= fade.x;
        vec2 point = grass_blade(uint(uv.x), joints.z & 3u, albedo);
        uv.x = point.x;
        position.xz += (weights.zw - midpoint) * (offset_scale * fade.y * point.y);
        vec2 q = weights.xy;
        weights = vec4((1.0 - q.x) * (1.0 - q.y), q.x * (1.0 - q.y),
                       (1.0 - q.x) * q.y, q.x * q.y);
    }
    if (uv.x == 0.0 && !grass) return;
    vec3 bend = vec3(0);
    if (item.ids.w >= joints.x + 4u) {
        uint base = item.ids.z + joints.x;
        bend = bones.items[base].dual.xyz * weights.x
             + bones.items[base + 1u].dual.xyz * weights.y
             + bones.items[base + 2u].dual.xyz * weights.z
             + bones.items[base + 3u].dual.xyz * weights.w;
    }
    if (grass) {
        // Fescue arches out from the crown, ryegrass folds less, and the
        // stiffer wild oat stems support their seed heads in the wind.
        const vec3 flex = vec3(1.25, 0.96, 0.62);
        const vec3 arch = vec3(1.56, 1.14, 0.52);
        const vec3 up = vec3(0,1,0);
        const vec2 normal_range = vec2(1.0, 14.0);
        const float far_normal = 0.95;
        uint species = (joints.z & 3u) - 1u;
        float span = scene.view_up.w > 0.0 ? scene.view_up.w : distance_m * scene.view_right.w;
        // A narrow field of view resolves the seed heads farther away.
        // Zero in the upper bits reserves the caller's custom tint.
        if (joints.z > 3u) {
            const float dry_scale = 2.0 / 16382.0;
            const float max_blend = 0.78;
            const float half_span = 10.0;
            float dry = float((joints.z >> 2u) - 1u) * dry_scale - 1.0;
            float tint = max_blend * span / (span + half_span);
            albedo = mix(albedo, grass_palette(dry), tint);
        }
        bend = bend * flex[species] + (normal - up) * arch[species];
        normal = normalize(mix(up, normal, lower_bend));
        float settle = far_normal * smoothstep(normal_range.x, normal_range.y, span);
        // Integrate each length separately so a seed head stays on the stem.
        vec3 lower = normalize(normal + lower_bend * bend);
        vec3 upper = normalize(normal + upper_bend * bend);
        position += height * (lower * min(midpoint, uv.x) + upper * max(0.0, uv.x - midpoint));
        normal = normalize(mix(mix(lower, upper, uv.x), up, settle));
        return;
    }
    bend -= normal * dot(normal, bend);
    vec3 lower = normalize(normal + lower_bend * bend);
    vec3 upper = normalize(normal + upper_bend * bend);
    position += (lower - normal) * (midpoint * height);
    if (uv.x > midpoint) {
        position += (upper - normal) * (midpoint * height);
    }
    normal = uv.x > midpoint ? upper : normalize(lower + upper);
}
