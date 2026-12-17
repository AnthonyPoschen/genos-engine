#include "grass_palette.glsl"
// One translation record per guide. Grass stores the exact root in the
// position attribute, the guide coordinates in weights.xy and the cross
// section in weights.zw. Plain strand ribbons keep their own bind pose.
vec2 grass_fade(float d, float phase, uint grid) {
    if (grid == 0u) return vec2(1);
    // Let the next grid reach full height early. Thin the previous grid
    // over a longer interval, keeping seed heads above the canopy. Reach is
    // six patch widths, including stagger, as in grass/landscape.rs.
    const vec2 enter_range = vec2(0.32, 0.93);
    const vec2 exit_range = vec2(1.85, 4.25);
    const vec2 jitter = vec2(0.41, 1.75);
    const float tuft_onset = 0.28;
    float onset = grid == 4u ? d + tuft_onset : d;
    float enter = grid == 1u ? 1.0 : smoothstep(enter_range.x, enter_range.y, onset - jitter.x * phase);
    const vec2 blade_exit = vec2(3.0, 4.75);
    const float blade_jitter = 1.25;
    float exit = grid == 1u ? 1.0 - smoothstep(blade_exit.x, blade_exit.y, d - blade_jitter * phase)
                           : 1.0 - smoothstep(exit_range.x, exit_range.y, d - jitter.y * phase);
    float area = enter * exit;
    float height = sqrt(sqrt(area));
    return vec2(height, height * height * height);
}

void deform_vertex(Instance item, vec2 uv, uvec4 joints, vec4 weights,
                   inout vec3 position, inout vec3 normal, inout vec3 albedo) {
    const uint MAT_STRAND = 1u << 25u;
    if ((floatBitsToUint(item.extra.w) & MAT_STRAND) == 0u) {
        skin_dqs(item.ids.z, item.ids.w, joints, weights, position, normal);
        return;
    }

    const float midpoint = 0.5;
    const float lower_bend = 0.35;
    const float upper_bend = 1.35;
    bool grass = joints.z != 0u;
    float height = uv.y;
    float distance_m = 0.0;
    if (grass) {
        const float offset_scale = 4.0;
        const float phase_scale = 1.0 / 65535.0;
        distance_m = distance(position, scene.eye.xyz);
        float d = distance_m / max(1.0, float(joints.y));
        vec2 fade = grass_fade(d, float(joints.w) * phase_scale, joints.y);
        height *= fade.x;
        position.xz += (weights.zw - midpoint) * (offset_scale * fade.y);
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
