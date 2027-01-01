#version 450
#extension GL_EXT_control_flow_attributes : require
#extension GL_GOOGLE_include_directive : require
#include "reflections.glsl"
#include "curvature.glsl"

layout(location = 0) in vec3 v_pos;
layout(location = 1) in vec3 v_albedo;
layout(location = 2) in vec3 v_normal;
layout(location = 3) in float v_shade;
layout(location = 4) in vec2 v_uv;
layout(location = 5) flat in vec4 v_appearance; // scattering RGB, relative clarity
layout(location = 6) in vec2 v_river;
layout(location = 7) flat in int v_zoom;
layout(location = 0) out vec4 out_color;

#include "water_data.glsl"
#define GENOS_SCENE_BINDING 3
#include "scene_data.glsl"
#define GENOS_WATER_VIEW
#include "weather_grid.glsl"

layout(set = 0, binding = 1) uniform sampler2D scene_depth;
layout(set = 0, binding = 2) uniform sampler2D scene_color;

const float HIT_DENOM_EPS = 1.0e-6;
const float HIT_MIN_T = 0.01;
const float MISS_T = 1.0e9;
const float COUNT_ROUND = 0.5;
const float NDC_SCALE = 2.0;

bool in_scope(vec2 uv) {
    if (water.scope_mask.w <= 1.0) return false;
    vec2 delta = (uv * NDC_SCALE - 1.0 - water.scope_mask.xy) * vec2(water.up.w, 1.0);
    return dot(delta, delta) < water.scope_mask.z * water.scope_mask.z;
}

vec2 water_ndc(vec2 uv) {
    vec2 ndc = uv * NDC_SCALE - 1.0;
    return in_scope(uv) ? (ndc - water.scope_offset.xy) / water.scope_mask.w : ndc;
}
const float DEPTH_ALONG_EPS = 1.0e-4;
const float NORMAL_EPS = 1.0e-8;
const float CLEAR_DEPTH = 0.0005;
const float COS_T_FLOOR = 0.05;

#include "water_light.glsl"
#include "hdr_shoulder.glsl"
#include "hdr_intensifier.glsl"
#include "hdr_agx_eval.glsl"

// The opaque pass can see either a seabed or the sky behind this water.
// Neither supplies the colour of the air between the eye and the waves.
vec4 water_air(vec3 ray, float range) {
    if (coastal_surface() && !sea_cached) {
        float transmission = exp(-0.001*range*water.sunlight.w);
        return vec4(water.ambient.rgb*(1.0-transmission),transmission);
    }
    vec4 lighting;
    vec4 depth;
    if (sea_cached) { depth = sea_view; lighting = sea_view_light; }
    else depth = weather_path(water.eye.xyz, ray, range, false, water.sun.xyz, lighting);
    vec3 sun = water.sun.xyz;
    vec3 direct = water.sunlight.rgb / max(water.sun.y, 0.01);
    vec3 air = sky_radiance(water.eye.y, ray, sun, direct, scene.sky.rgb, water.sunlight.w, false);
    float sheet;
    vec3 layer = cloud_integral(water.clouds, water.eye.xyz, ray, range, air,
                                direct, scene.sky.rgb, sun, sheet);
    float transmission = exp(-depth.x) * sheet;
    vec3 scatter = regional_radiance(depth, lighting, ray, air, layer - air * sheet,
                                      direct, scene.sky.rgb, sun);
    return vec4(max(scatter, vec3(0.0)), transmission);
}

layout(std430, set = 0, binding = 4) readonly buffer WaterBackground {
    uvec2 pixels[];
} opaque;

bool linear_water() {
    return scene.weather_at != 0u && water.display.z > 0.5;
}

vec3 water_background(vec2 uv) {
    if (!linear_water()) return textureLod(scene_color, uv, 0.0).rgb;
    uvec2 dims = uvec2(water.params.zw);
    uvec2 p = uvec2(clamp(uv * water.params.zw, vec2(0.0), water.params.zw - 1.0));
    uvec2 packed = opaque.pixels[p.y * dims.x + p.x];
    return vec3(unpackHalf2x16(packed.x),unpackHalf2x16(packed.y).x);
}

vec3 display_water(vec3 c) {
    if (water.display.w > 0.0) {
        c = intensify(c, water.display.w);
    }
    c *= water.display.x;
    return water.display.y > 0.5 ? agx_eval(c)
        : vec3(tone_channel(c.r), tone_channel(c.g), tone_channel(c.b));
}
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
    vec2 ndc = water_ndc(uv);
    float hx = ndc.x * water.up.w * water.params.y;
    float hy = -ndc.y * water.params.y;
    vec3 dir = normalize(water.forward.xyz + water.right.xyz * hx + water.up.xyz * hy);
    const float near_z = 0.05;
    float dist_fwd = near_z / max(depth, 1.0e-7);
    float along = max(dot(water.forward.xyz, dir), DEPTH_ALONG_EPS);
    return water.eye.xyz + dir * (dist_fwd / along);
}

float forward_distance(float depth) {
    float near = water.surface.z;
    return near / max(depth, 1.0e-7);
}

const vec4 RIVER_KX = vec4(1.08, -0.58, 7.83, -3.59);
const vec4 RIVER_KZ = vec4(0.52, 1.45, -1.64, 13.22);
const vec4 RIVER_K2 = RIVER_KX * RIVER_KX + RIVER_KZ * RIVER_KZ;
const vec4 RIVER_HEIGHT = vec4(0.013, 0.012, 0.0054, 0.0036);

vec4 river_ripples(vec2 p, float phase_offset) {
    const mat2 bend = mat2(0.74, 1.56, -1.16, 0.83);
    const mat2 eddy = mat2(3.53, -3.92, 2.51, 1.89);
    const mat2 short_waves = mat2(8.1, -11.6, 9.2, 4.74);
    const vec2 drift = vec2(0.94, -0.67);
    const vec2 swirl = vec2(-1.53, 2.34);
    const vec2 chop = vec2(3.25, -3.71);
    const float bend_radius = 0.42;
    const float eddy_radius = 0.165;
    const float chop_radius = 0.058;
    const vec4 frequency = vec4(0.87, -1.17, 2.6, -4.87);
    const vec4 periods = vec4(5.13, 4.27, 2.61, 1.93);
    const vec4 offsets = vec4(0.13, 0.52, 0.77, 0.31);
    float t = water.surface.x;
    p += bend_radius * sin(bend * p - drift * t);
    p += eddy_radius * sin(eddy * p - swirl * t);
    p += chop_radius * sin(short_waves * p - chop * t);
    vec4 phase = RIVER_KX * p.x + RIVER_KZ * p.y - frequency * t + phase_offset;
    // Bound the travel of each layer so velocity gradients at bends cannot stretch it indefinitely.
    vec4 shift = periods * (RIVER_KX * v_albedo.x + RIVER_KZ * v_albedo.y);
    vec4 age = fract(t / periods + offsets);
    vec4 weight = smoothstep(0.0, 1.0, abs(NDC_SCALE * age - 1.0));
    return mix(sin(phase - shift * age), sin(phase - shift * fract(age + GRADE_HALF)), weight);
}

// Interpolate the four corners in water coordinates. Using a separate
// pattern for foam keeps the short optical waves from printing stripes.
float froth_noise(vec2 p) {
    const uvec2 stride = uvec2(0x9e3779b9u, 0x85ebca6bu);
    const uint avalanche = 0x7feb352du;
    const float unit = 1.0 / 4294967296.0;
    uvec2 base = uvec2(ivec2(floor(p))) * stride;
    uvec4 corners = base.x + base.y + uvec4(0u, stride, stride.x + stride.y);
    corners = (corners ^ (corners >> 16u)) * avalanche;
    corners = (corners ^ (corners >> 15u)) * avalanche;
    vec4 values = vec4(corners) * unit;
    vec2 w = smoothstep(vec2(0.0), vec2(1.0), fract(p));
    vec2 rows = mix(values.xz, values.yw, w.x);
    return mix(rows.x, rows.y, w.y);
}

vec2 froth_patch(vec2 p) {
    const float clumps = 2.85;
    const float bubbles = 17.8;
    return vec2(froth_noise(clumps * p), froth_noise(bubbles * p));
}

vec3 river_detail(vec3 incident, float pixel, float footprint) {
    const float clear = 0.7;
    const float cutoff = 3.8;
    const float burst = 0.27;
    vec4 along = RIVER_KX * incident.x + RIVER_KZ * incident.z;
    vec4 phase_width = pixel * sqrt(RIVER_K2) + footprint * abs(along);
    vec4 resolved = 1.0 - smoothstep(clear, cutoff, phase_width);
    if (!any(greaterThan(resolved, vec4(0.0)))) return vec3(0.0);
    vec4 ripples = river_ripples(v_pos.xz + water.eye.xz, 0.0) * resolved;
    vec4 height = RIVER_HEIGHT * ripples;
    vec2 slope = vec2(dot(height, RIVER_KX), dot(height, RIVER_KZ));
    float foam = v_river.y * burst;
    const float filter_end = 0.36;
    if (foam > 0.0 && footprint < filter_end) {
        const float cycle = 5.3;
        const float swirl = 0.15;
        const float fine = 0.065;
        const float full = 0.012;
        const float low = 0.23;
        const float high = 0.86;
        const float spread = 1.55;
        const float onset = 0.35;
        const float peak = 0.91;
        const float chop = 0.085;
        vec2 p = v_pos.xz + water.eye.xz + swirl * ripples.zw;
        vec2 shift = cycle * v_albedo.xy;
        float age = fract(water.surface.x / cycle);
        float blend = smoothstep(0.0, 1.0, abs(NDC_SCALE * age - 1.0));
        vec2 f = mix(froth_patch(p - shift * age),
                     froth_patch(p - shift * fract(age + GRADE_HALF)), blend);
        float resolved_fine = 1.0 - smoothstep(full, fine, footprint);
        float clumps = smoothstep(low, high, f.x);
        float froth = smoothstep(onset, peak, mix(clumps, f.y, GRADE_HALF * resolved_fine));
        float visible = 1.0 - smoothstep(fine, filter_end, footprint);
        foam *= mix(1.0, spread * froth, visible);
        slope += chop * v_river.y * visible * (f - GRADE_HALF);
    }
    return vec3(slope, min(foam, 1.0));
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

float shore_break(float column, float range) {
    float shoal = 1.0 - smoothstep(0.22, 1.45, column);
    if (shoal <= 0.0 || range > 180.0) return 0.0;
    vec2 p = water.eye.xz + v_pos.xz;
    float strength = smoothstep(0.02, 0.16, length(v_albedo.xy) + abs(v_uv.x));
    float breaker = smoothstep(0.016, 0.115, v_uv.x);
    float fringe = 1.0 - smoothstep(0.015, 0.19, column);
    float wash = max(max(breaker, v_river.y) * shoal, fringe * 0.88);
    if (wash*strength <= 0.015) return 0.;
    vec2 drift = 0.42 * v_albedo.xy + 0.095 * sin(1.32*water.surface.x + 0.63*p.yx);
    float patches = froth_noise(0.52 * p - drift);
    vec2 bubbles = p - drift + 0.18 * patches;
    float clumps = froth_noise(2.85*bubbles);
    float grains = 0.5;
    if (range < 28.) grains = mix(froth_noise(17.8*bubbles),0.5,smoothstep(6.,28.,range));
    float lace = smoothstep(0.32, 0.76, 0.4 * patches + 0.36 * clumps + 0.24 * grains);
    return strength * wash * (0.095 + 0.9 * lace) * (1.0 - smoothstep(72.0, 180.0, range));
}

vec3 sampled_surface(vec2 uv, float depth, bool below, out float coverage) {
    coverage = 1.0;
    vec3 incident = normalize(v_pos);
    float range = length(v_pos);
    vec2 slope;
    float foam;
    float unresolved;
    if (v_river.x > GRADE_HALF) {
        const float min_cos = 0.015;
        const float grid_scale = 0.24;
        float pixel = NDC_SCALE * water.eye.w * range / water.params.w;
        float footprint = pixel / max(min_cos, abs(incident.y));
        vec3 detail = river_detail(incident, pixel, footprint);
        slope = detail.xy;
        foam = detail.z;
        unresolved = 1.0 - inversesqrt(1.0 + grid_scale * grid_scale * footprint * footprint);
    } else {
        const float filter_start = 16.0;
        const float filter_end = 62.0;
        const float crest_start = 0.032;
        const float crest_full = 0.082;
        const float crest_gain = 0.78;
        const vec3 flecks = vec3(0.25, 0.17, 0.55);
        const float haze = 0.08;
        float fade = 1.0 - smoothstep(RIPPLE_NEAR, RIPPLE_FAR, range);
        float strength = fade * min(1.0, length(v_albedo.xy));
        vec3 flow = flow_detail(v_pos.xz + water.eye.xz, v_albedo.xy);
        vec3 detail = strength * flow;
        vec3 wake = wake_detail();
        slope = RIPPLE_TILT * detail.xy + wake.xy;
        float crest = water.ambient.w * smoothstep(crest_start, crest_full, v_uv.x);
        float white = clamp(haze + dot(flecks, flow), 0.0, 1.0);
        foam = min(1.0, SURFACE_FOAM * detail.z + wake.z + crest_gain * crest * fade * white);
        unresolved = smoothstep(filter_start, filter_end, range);
    }
    // Inverse transpose of the height displacement. Filtering unresolved
    // ripples still leaves the tilt of the sea at the geometric horizon.
    vec2 tilt = water.sun.w * v_pos.xz / max(1.0, PLANET_RADIUS_M - curve_drop(v_pos.xz));
    vec3 sea_up = normalize(vec3(tilt.x, 1.0, tilt.y));
    vec3 wave_normal = v_normal;
    wave_normal.xz += tilt * v_normal.y;
    vec3 normal = normalize(wave_normal + vec3(slope.x, 0.0, slope.y));
    vec3 horizon = normalize(mix(normal, sea_up, unresolved));
    vec3 facing = below ? -normal : horizon;
    float ratio = below ? 1.0 / WATER_IOR : WATER_IOR;
    float fresnel = reflection_fresnel(ratio, max(0.0, dot(facing, -incident)));
    vec3 reflected = reflection_mirror_dir(incident, facing);
    vec3 transmitted;
    bool refracted = reflection_refract(incident, facing, 1.0 / ratio, transmitted);
    vec2 bent;
    float column, path;
    bool sky_through_surface = false;
    if (refracted) {
        float to_opaque = max(0.0, forward_distance(depth) * gl_FragCoord.w - 1.0) * range;
        column = min(v_albedo.z, abs(incident.y) * to_opaque);
        path = column / max(COS_T_FLOOR, abs(dot(transmitted, facing)));
        vec3 hit = v_pos + transmitted * min(REFRACTION_LIMIT, path);
        vec2 offset = vec2(dot(hit, water.right.xyz) / water.up.w, -dot(hit, water.up.xyz));
        float ahead = dot(hit, water.forward.xyz);
        bent = GRADE_HALF + GRADE_HALF * offset / (max(ahead, DEPTH_ALONG_EPS) * water.eye.w);
        if (v_zoom != 0) {
            bent = GRADE_HALF + (bent - GRADE_HALF) * water.scope_mask.w + GRADE_HALF * water.scope_offset.xy;
        }
        if (ahead <= 0.0 || in_scope(bent) != (v_zoom != 0) || any(lessThan(bent, vec2(0.0))) || any(greaterThan(bent, vec2(1.0)))
            || texture(scene_depth, bent).r >= gl_FragCoord.z) {
            bent = uv;
        }
        sky_through_surface = below && texture(scene_depth, bent).r <= 0.0;
    }
    // Only one leg can see the sky. From below, the reflected leg stays
    // underwater and only a refracted ray can reach the atmosphere.
    vec3 sky = vec3(0.0);
    if (!below || sky_through_surface) sky = sky_reflection(below ? transmitted : reflected);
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
        vec3 smooth_normal = normalize(mix(horizon, normalize(wave_normal), roughness));
        vec3 scene_ray = reflection_mirror_dir(incident, smooth_normal);
        environment = reflect_scene(uv, scene_ray, sky, range);
    }
    vec4 air = vec4(0.,0.,0.,1.);
    if (!below && scene.weather_at != 0u) air = water_air(incident, range);
    vec3 reflection = nearest_plane(water.eye.xyz + v_pos, reflected, environment);
    vec3 result = reflection;
    if (refracted) {
        vec3 background = below ? texture(scene_color, bent).rgb : water_background(bent);
        if (!below && linear_water()) {
            // The opaque seabed already includes the air in front of the
            // water. Remove that shared segment before water attenuation.
            background = max(background - air.rgb, vec3(0.0)) / max(air.a, 1e-5);
        }
        vec3 transmission = sky_through_surface ? sky : background;
        if (!below) {
            vec3 light = water_light(transmitted);
            if (v_river.x <= GRADE_HALF) light += (1.0 - unresolved) * crest_light(incident, normal);
            background = caustic_receiver(background, bent, v_pos.y);
            transmission = through_water(background, path, 0.0, transmitted, light);
        }
        if (!below && water.sea.z < 0.0 && abs(v_shade - water.sea.z) < GRADE_HALF) {
            foam = max(foam, shore_break(column, range));
            // Fade the entire wash into dry sand, including foam and caustics.
            // Reuse the foam breakup so the fringe varies along the beach.
            coverage = smoothstep(0.0, mix(0.075, 0.035, foam), column);
        }
        if (v_river.x > GRADE_HALF && !below) {
            const float shoreline = 0.09;
            fresnel *= smoothstep(0.0, shoreline, column);
        }
        result = mix(transmission, reflection, fresnel);
    }
    if (below) return through_water(result, range, max(0.0, water.surface.w), incident, water_light(incident));
    result = mix(result, vec3(1.0), foam);
    // The water surface is composited after opaque geometry. Reflection
    // rays already include their own sky. Integrate the remaining eye leg.
    if (linear_water()) return display_water(result * air.a + air.rgb);
    if (scene.weather_at != 0u) {
        // The byte-only pipeline has no scene radiance buffer.
        float opacity = 1.0 - air.a;
        if (opacity < 1e-6) return result;
        return mix(result, display_water(air.rgb / opacity), opacity);
    }
    if (water.sunlight.w > 0.0) {
        // The background already contains integrated scattering in the
        // framebuffer's display space. Reduce the surface contribution as
        // the foreground becomes opaque, matching the adjacent coastline.
        float cloud_trans;
        cloud_integral(water.clouds, water.eye.xyz, incident, range, vec3(0.0),
                       vec3(0.0), vec3(0.0), water.sun.xyz, cloud_trans);
        float trans = air_transmission(water.eye.xyz, incident, range, water.sunlight.w);
        result = mix(texture(scene_color, uv).rgb, result, trans * cloud_trans);
    }
    return result;
}

void main() {
    vec2 frag = gl_FragCoord.xy;
    vec2 uv = frag / max(water.params.zw, vec2(1.0));
    // The underwater overlay covers both views once. Surface geometry has two projections.
    if (v_shade != 0.0 && in_scope(uv) != (v_zoom != 0)) discard;
    float depth = texture(scene_depth, uv).r;
    vec3 view;
    float coverage = 1.0;
    bool submerged = false;
    if (v_shade == 0.0) {
        vec2 screen = water_ndc(uv) * vec2(water.up.w, 1.0) * water.eye.w;
        view = water.forward.xyz + screen.x * water.right.xyz - screen.y * water.up.xyz;
        if (water.lens.w > 0.0) {
            float wet = lens_depth(view);
            float edge = NDC_SCALE * water.lens.w * water.eye.w / water.params.w;
            if (wet <= -edge) discard;
            coverage = smoothstep(-edge, edge, wet);
        }
    } else if (v_shade < 0.0) {
        // The opaque depth copy is reversed Z. Skip the wave, reflection
        // and weather rays behind land even when discard delays depth tests.
        // Keep the hardware test for overlapping water and the scoped view.
        if (depth > gl_FragCoord.z) discard;
        submerged = water.lens.w > 0.0 ? lens_depth(v_pos * gl_FragCoord.w) > 0.0
                                      : water.surface.w > 0.0;
        if (!submerged) sample_sea_air();
    }
    if (v_shade <= 0.0) sample_water_light();
    if (v_shade == 0.0) {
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
        vec3 surface = sampled_surface(uv, depth, submerged, coverage);
        if (coverage < 1.0) {
            surface = mix(textureLod(scene_color, uv, 0.0).rgb, surface, coverage);
        }
        out_color = vec4(surface, 1.0);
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
    if (depth > CLEAR_DEPTH) {
        vec3 hit = reconstruct(depth, frag);
        float thickness = abs(dot(hit - v_pos, facing));
        float cos_t = bent ? max(abs(dot(normalize(transmitted_dir), facing)), COS_T_FLOOR) : 1.0;
        beer_dist = thickness / cos_t;
    }
    vec3 shaded = reflection_water_shade(fresnel, reflected, transmitted, water.params.x, beer_dist);
    out_color = vec4(shaded, 1.0);
}
