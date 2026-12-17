#version 450
#extension GL_GOOGLE_include_directive : require
#include "reflections.glsl"

layout(location = 0) in vec3 v_pos;
layout(location = 1) in vec3 v_albedo;
layout(location = 2) in vec3 v_normal;
layout(location = 3) in float v_shade;
layout(location = 4) in vec2 v_uv;
layout(location = 5) flat in vec4 v_appearance; // scattering RGB, relative clarity
layout(location = 0) out vec4 out_color;

#include "water_data.glsl"

layout(set = 0, binding = 1) uniform sampler2D scene_depth;
layout(set = 0, binding = 2) uniform sampler2D scene_color;

const float HIT_DENOM_EPS = 1.0e-6;
const float HIT_MIN_T = 0.01;
const float MISS_T = 1.0e9;
const float COUNT_ROUND = 0.5;
const float NDC_SCALE = 2.0;
const float DEPTH_ALONG_EPS = 1.0e-4;
const float NORMAL_EPS = 1.0e-8;
const float CLEAR_DEPTH = 0.9995;
const float COS_T_FLOOR = 0.05;

#include "water_light.glsl"
const float FLOW_PERIOD = 3.0;
const float RIPPLE_NEAR = 9.0;
const float RIPPLE_FAR = 42.0;
const float RIPPLE_TILT = 0.12;
const float SURFACE_FOAM = 0.26;
const float REFRACTION_LIMIT = 0.65;

bool hit_plane(vec3 origin, vec3 dir, Plane p, out float travel, out vec3 color) {
    vec3 normal = p.normal_hv.xyz;
    float denom = dot(normal, dir);
    if (abs(denom) < HIT_DENOM_EPS) {
        return false;
    }
    travel = dot(normal, p.origin_hu.xyz - origin) / denom;
    if (travel < HIT_MIN_T) {
        return false;
    }
    vec3 at = origin + dir * travel;
    vec3 rel = at - p.origin_hu.xyz;
    float along_u = dot(rel, p.tangent.xyz);
    float along_v = dot(rel, p.bitangent.xyz);
    if (abs(along_u) > p.origin_hu.w || abs(along_v) > p.normal_hv.w) {
        return false;
    }
    color = p.color.rgb;
    return true;
}

vec3 nearest_plane(vec3 origin, vec3 dir, vec3 miss) {
    float best = MISS_T;
    vec3 color = miss;
    int count = int(water.sky.w + COUNT_ROUND);
    for (int i = 0; i < PLANE_CAP; i++) {
        if (i >= count) {
            break;
        }
        float travel;
        vec3 hit_color;
        if (hit_plane(origin, dir, water.planes[i], travel, hit_color) && travel < best) {
            best = travel;
            color = hit_color;
        }
    }
    return color;
}

vec3 reconstruct(float depth, vec2 frag) {
    vec2 size = max(water.params.zw, vec2(1.0));
    vec2 uv = frag / size;
    vec2 ndc = uv * NDC_SCALE - 1.0;
    float hx = ndc.x * water.up.w * water.params.y;
    float hy = -ndc.y * water.params.y;
    vec3 dir = normalize(water.forward.xyz + water.right.xyz * hx + water.up.xyz * hy);
    const float near_z = 0.05;
    const float far_z = 200.0;
    float row_z = far_z / (near_z - far_z);
    float row_w = (far_z * near_z) / (near_z - far_z);
    float z_cam = -row_w / (depth + row_z);
    float dist_fwd = -z_cam;
    float along = max(dot(water.forward.xyz, dir), DEPTH_ALONG_EPS);
    return water.eye.xyz + dir * (dist_fwd / along);
}

float forward_distance(float depth) {
    float offset = water.surface.z;
    float far = water.surface.y;
    return offset / (depth - 1.0 + offset / far);
}

#include "water_reflection.glsl"
#include "water_caustics.glsl"

vec3 ripples(vec2 p) {
    const vec2 a = vec2(3.2, 5.1);
    const vec2 b = vec2(7.4, -2.9);
    const vec2 c = vec2(-9.6, 13.3);
    const vec2 d = vec2(6.6, 17.7);
    const float fine = 0.35;
    const float crest_low = 1.25;
    const mat2 bend = mat2(0.72, 0.45, -0.37, 1.8);
    const mat2 bend_fine = mat2(2.74, 1.5, -2.37, 2.1);
    const float amplitude = 0.42;
    const float small_amplitude = 0.17;
    const float crest_high = 2.45;
    p += amplitude * sin(bend * p) + small_amplitude * cos(bend_fine * p);
    float phase = sin(dot(p, a));
    float first = sin(dot(p, b) + phase);
    float second = sin(dot(p, c) + first + phase);
    float third = sin(dot(p, d) + second);
    return vec3(first + fine * second, phase + fine * third,
                smoothstep(crest_low, crest_high, phase + second + third));
}

vec3 flow_detail(vec2 position, vec2 velocity) {
    float phase = fract(water.surface.x / FLOW_PERIOD);
    float alternate = fract(phase + GRADE_HALF);
    vec2 shift = velocity * FLOW_PERIOD;
    return mix(ripples(position - phase * shift), ripples(position - alternate * shift),
               abs(NDC_SCALE * phase - 1.0));
}

// A pair of diverging crests and a turbulent center line. Coordinates follow
// velocity through the water, so a boat at anchor faces the incoming flow.
vec3 wake_detail() {
    const float spread = 0.32;
    const float crest_width = 0.44;
    const float crest_spacing = 0.86;
    const float chop = 0.12;
    const float run = 4.0;
    const float max_run = 18.0;
    const float full_speed = 3.0;
    const float secondary = 0.46;
    const float churn = 0.65;
    const float tilt = 0.21;
    const float uv_scale = 1.4;
    vec3 total = vec3(0.0);
    for (int i = 0; i < WAKE_CAP; i++) {
        Wake w = water.wakes[i];
        if (w.origin.z == 0.0) break;
        if (abs(-v_shade - 1.0 - w.origin.w) > GRADE_HALF) continue;
        vec2 axis = w.motion.xy;
        vec2 side = vec2(-axis.y, axis.x);
        vec2 rel = (v_pos.xz - w.origin.xy) / w.origin.z;
        float aft = -dot(rel, axis);
        float beam = dot(rel, side);
        float reach = min(max_run, run * w.motion.z);
        if (aft < -1.0 || aft > reach || abs(beam) > spread * aft + NDC_SCALE) continue;
        float gain = min(1.0, w.motion.z / full_speed) * sqrt(w.motion.w)
                   * smoothstep(-1.0, 0.0, aft) * (1.0 - smoothstep(0.0, reach, aft));
        vec3 noise = ripples(uv_scale * vec2(aft - w.motion.z * water.surface.x, beam));
        float edge = abs(beam) - 1.0 - spread * aft + chop * noise.x;
        float crest = 1.0 - smoothstep(0.0, crest_width, abs(edge));
        crest += secondary * (1.0 - smoothstep(0.0, crest_width, abs(edge + crest_spacing)));
        float trail = 1.0 - smoothstep(0.0, 1.0 + chop * aft, abs(beam));
        vec2 slope = side * (sign(beam) * sign(edge) * crest + trail * noise.y);
        float foam = (crest + churn * trail) * mix(GRADE_HALF, 1.0, noise.z);
        total += gain * vec3(tilt * slope, foam);
    }
    return total;
}

// Signed distance under the local surface at this pixel's near-plane
// point. The eye can be dry while the lower part of the image is wet.
float lens_depth(vec3 view) {
    return water.surface.w * water.lens.y - water.lens.w * dot(view, water.lens.xyz);
}

vec3 sampled_surface(vec2 uv, float depth) {
    vec3 incident = normalize(v_pos);
    float range = length(v_pos);
    float fade = 1.0 - smoothstep(RIPPLE_NEAR, RIPPLE_FAR, range);
    float strength = fade * min(1.0, length(v_albedo.xy));
    // Interpolate small offsets before restoring world XZ to avoid distant ripple jitter.
    vec3 flow = flow_detail(v_pos.xz + water.eye.xz, v_albedo.xy);
    vec3 detail = strength * flow;
    vec3 wake = wake_detail();
    vec2 slope = RIPPLE_TILT * detail.xy + wake.xy;
    vec3 normal = normalize(v_normal + vec3(slope.x, 0.0, slope.y));
    bool below = water.lens.w > 0.0 ? lens_depth(v_pos * gl_FragCoord.w) > 0.0
                                      : water.surface.w > 0.0;
    // Grid cells outgrow the short waves in the distance. Fade their lighting
    // normals toward the mean before they turn into bright horizon stripes.
    const float filter_start = 16.0;
    const float filter_end = 62.0;
    float unresolved = smoothstep(filter_start, filter_end, range);
    vec3 horizon = normalize(mix(normal, vec3(0.0, 1.0, 0.0), unresolved));
    vec3 facing = below ? -normal : horizon;
    float ratio = below ? 1.0 / WATER_IOR : WATER_IOR;
    float fresnel = reflection_fresnel(ratio, max(0.0, dot(facing, -incident)));
    vec3 reflected = reflection_mirror_dir(incident, facing);
    // Under total internal reflection the ray turns back into the column.
    // Approximate its return light down to the bed without inventing scenery.
    vec3 environment;
    if (below) {
        float bed = v_albedo.z / max(COS_T_FLOOR, -reflected.y);
        environment = through_water(vec3(0.0), bed, 0.0, reflected, water_light(reflected));
    } else {
        // Distant subpixel ripples still catch sunlight. Filter their slope
        // for the single geometry ray so that thin silhouettes stay coherent.
        const float ripple_filter_near = 3.0;
        const float ripple_filter_far = 18.0;
        float roughness = smoothstep(ripple_filter_near, ripple_filter_far, range);
        vec3 smooth_normal = normalize(mix(horizon, normalize(v_normal), roughness));
        vec3 scene_ray = reflection_mirror_dir(incident, smooth_normal);
        environment = reflect_scene(uv, scene_ray, sky_reflection(reflected));
    }
    vec3 reflection = nearest_plane(water.eye.xyz + v_pos, reflected, environment);
    vec3 transmitted;
    vec3 result = reflection;
    if (reflection_refract(incident, facing, 1.0 / ratio, transmitted)) {
        float to_opaque = max(0.0, forward_distance(depth) * gl_FragCoord.w - 1.0) * range;
        float column = min(v_albedo.z, abs(incident.y) * to_opaque);
        float path = column / max(COS_T_FLOOR, abs(dot(transmitted, facing)));
        vec3 hit = v_pos + transmitted * min(REFRACTION_LIMIT, path);
        vec2 offset = vec2(dot(hit, water.right.xyz) / water.up.w, -dot(hit, water.up.xyz));
        float ahead = dot(hit, water.forward.xyz);
        vec2 bent = GRADE_HALF + GRADE_HALF * offset / (max(ahead, DEPTH_ALONG_EPS) * water.eye.w);
        if (ahead <= 0.0 || any(lessThan(bent, vec2(0.0))) || any(greaterThan(bent, vec2(1.0)))
            || texture(scene_depth, bent).r <= gl_FragCoord.z) {
            bent = uv;
        }
        vec3 background = texture(scene_color, bent).rgb;
        vec3 transmission = background;
        if (below && texture(scene_depth, bent).r >= 1.0) {
            transmission = sky_reflection(transmitted);
        } else if (!below) {
            vec3 light = water_light(transmitted) + (1.0 - unresolved) * crest_light(incident, normal);
            background = caustic_receiver(background, bent, v_pos.y);
            transmission = through_water(background, path, 0.0, transmitted, light);
        }
        result = mix(transmission, reflection, fresnel);
    }
    // The surface draw carries signed horizontal area loss in the spare UV slot.
    // Break up the compressed band with the same advected texture as the ripples.
    const float crest_start = 0.032;
    const float crest_full = 0.082;
    const float crest_gain = 0.78;
    const vec3 flecks = vec3(0.25, 0.17, 0.55);
    const float haze = 0.08;
    float crest = water.ambient.w * smoothstep(crest_start, crest_full, v_uv.x);
    float white = clamp(haze + dot(flecks, flow), 0.0, 1.0);
    float foam = min(1.0, SURFACE_FOAM * detail.z + wake.z + crest_gain * crest * fade * white);
    return below ? through_water(result, range, max(0.0, water.surface.w), incident, water_light(incident))
                 : mix(result, vec3(1.0), foam);
}

void main() {
    vec2 frag = gl_FragCoord.xy;
    vec2 uv = frag / max(water.params.zw, vec2(1.0));
    float depth = texture(scene_depth, uv).r;
    if (v_shade == 0.0) {
        vec2 screen = (uv * NDC_SCALE - 1.0) * vec2(water.up.w, 1.0) * water.eye.w;
        vec3 view = water.forward.xyz + screen.x * water.right.xyz - screen.y * water.up.xyz;
        float coverage = 1.0;
        if (water.lens.w > 0.0) {
            float wet = lens_depth(view);
            float edge = NDC_SCALE * water.lens.w * water.eye.w / water.params.w;
            if (wet <= -edge) discard;
            coverage = smoothstep(-edge, edge, wet);
        }
        float distance = length(view) * forward_distance(depth);
        vec3 ray = normalize(view);
        vec3 background = texture(scene_color, uv).rgb;
        vec3 receiver = caustic_receiver(background, uv, water.surface.w);
        float start = max(0.0, water.surface.w);
        vec3 immersed = through_water(receiver, distance, start, ray, water_light(ray));
        out_color = vec4(mix(background, immersed, coverage), 1.0);
        return;
    }
    if (v_shade < 0.0) {
        out_color = vec4(sampled_surface(uv, depth), 1.0);
        return;
    }
    vec3 eye = water.eye.xyz;
    vec3 incident = normalize(v_pos - eye);
    vec3 geom = dot(v_normal, v_normal) > NORMAL_EPS ? normalize(v_normal) : vec3(0.0, 1.0, 0.0);
    bool below = dot(geom, eye - v_pos) < 0.0;
    vec3 facing = below ? -geom : geom;
    // eta_t / eta_i. From under the surface the ratio is the reciprocal.
    float eta_ratio = below ? (1.0 / WATER_IOR) : WATER_IOR;
    float cos_i = clamp(dot(facing, -incident), 0.0, 1.0);
    float fresnel = reflection_fresnel(eta_ratio, cos_i);
    vec3 reflected_dir = reflection_mirror_dir(incident, facing);
    vec3 transmitted_dir = incident;
    bool bent = reflection_refract(incident, facing, 1.0 / eta_ratio, transmitted_dir);
    vec3 reflected = nearest_plane(v_pos, reflected_dir, water.sky.xyz);
    // Transmission follows the refracted ray. A miss keeps the opaque albedo.
    // Total internal reflection has no transmitted direction; Fresnel is 1.
    vec3 transmitted = v_albedo;
    if (bent) {
        transmitted = nearest_plane(v_pos, transmitted_dir, v_albedo);
    }
    float beer_dist = 0.0;
    if (depth < CLEAR_DEPTH) {
        vec3 hit = reconstruct(depth, frag);
        float thickness = abs(dot(hit - v_pos, facing));
        float cos_t = bent ? max(abs(dot(normalize(transmitted_dir), facing)), COS_T_FLOOR) : 1.0;
        beer_dist = thickness / cos_t;
    }
    vec3 shaded = reflection_water_shade(fresnel, reflected, transmitted, water.params.x, beer_dist);
    out_color = vec4(shaded, 1.0);
}
