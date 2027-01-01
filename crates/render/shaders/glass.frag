#version 450
#extension GL_EXT_control_flow_attributes : require
#extension GL_GOOGLE_include_directive : require
#define GENOS_GLASS
#include "scene_data.glsl"
#include "atmosphere.glsl"
#include "reflections.glsl"
#include "scope_portal.glsl"
#include "gbuffer_layout.glsl"
#include "lighting_pack.glsl"
#include "cone_surface.glsl"
#include "cone_screen.glsl"
layout(early_fragment_tests) in;
layout(location = 0) in vec3 v_pos;
layout(location = 1) in vec3 tint;
layout(location = 2) in vec3 v_normal;
layout(location = 3) in float opacity;
layout(location = 4) in vec2 optics;
layout(location = 0) out vec4 out_color;

const float MIN_GLASS_IOR = 1.001;
const float HORIZON_LOW = -0.12;
const float HORIZON_HIGH = 0.16;
const float MIN_SUN_SPREAD = 0.002;
const float SUN_EXPONENT = 2.0;

// Glass keeps the directional weather model on the uncovered part of
// the cone. Read the same finished, filtered faces as the GI trace.
vec4 glass_reflection(vec3 point, vec3 n, vec3 ray, float rough) {
    const int steps = 24;
    const float max_range = 32.0;
    const float min_width = 0.08;
    if (scope_portal.raster.w != 0.0 || scope_portal.raster.x != 1.0
        || scene.view_up.w > 0.0 || distance(point, scene.eye.xyz) > max_range) return vec4(0.0);
    float width = max(min_width, 4.0 * rough * rough);
    vec3 lit;
    if (cone_screen_light(point - scene.eye.xyz, ray, width, lit)) return vec4(lit, 1.0);
    cone_horizon_on = true;
    cone_horizon_at = point;
    cone_horizon_n = dot(n, ray) < 0.0 ? -n : n;
    vec4 result = vec4(0.0);
    float t = 0.0;
    [[dont_unroll]]
    for (int i = 0; i < steps && t < max_range && result.a < 0.98; ++i) {
        int level = clamp(int(ceil(log2(max(width * t, cone_size(CONE_REFINE + 1)) / CONE_BASE))),
                          CONE_REFINE + 1, CONE_COARSEST);
        level = cone_held_level(level, point + t * ray);
        float size = cone_size(level);
        vec3 at = point + (t + 0.5 * size) * ray;
        t += size;
        if (level >= CONE_WHOLE_FINEST && cone_clear(level, at)) continue;
        float cover;
        cone_surface(level, at, ray, true, cover, lit);
        result += min(cover, 1.0 - result.a) * vec4(lit, 1.0);
    }
    return result;
}

void main() {
    if (scope_portal_cuts(scene_world(v_pos), 0u)) discard;
    vec3 ray = scene.view_up.w > 0.0 ? scene.view_forward.xyz :
        normalize(scene.relative_z != 0.0 ? v_pos : v_pos - scene.eye.xyz);
    vec3 n = normalize(v_normal);
    float cosine = abs(dot(n, ray));
    float fresnel = reflection_fresnel(max(MIN_GLASS_IOR, optics.x), cosine);
    vec3 reflected = reflect(ray, n);
    float blur = clamp(optics.y, 0.0, 1.0);
    float sky = smoothstep(HORIZON_LOW - blur, HORIZON_HIGH + blur, reflected.y);
    vec3 environment = mix(scene.floor_data.yzw, scene.sky, sky);
    bool weather = scene.view_up.w <= 0.0 && (scene.weather_at != 0u || scene.fire_color.w > 0.0);
    vec3 point = scene_world(v_pos);
    vec4 local = glass_reflection(point, n, reflected, blur);
    float transmission = 1.0;
    if (weather) {
        float range = length(scene.relative_z != 0.0 ? v_pos : point - scene.eye.xyz);
        transmission = air_transmission(scene.eye.xyz, ray, range, scene.fire_color.w);
    }
    for (uint i = 0u; i < scene.tail_at.w; ++i) {
        Lamp lamp = scene_lamp(grid_word(scene.grid_at.z + i));
        if (weather && i == 0u) {
            vec3 sun = -normalize(lamp.pos.xyz);
            if (sky > 0.0 && local.a < 1.0) {
                vec3 light = reflected_air(point, reflected, sun, lamp.color.rgb, scene.sky,
                                           scene.fire_color.w, scene.clouds, 1.0-blur);
                environment = mix(scene.floor_data.yzw, light, sky);
            }
            float cloud_trans;
            cloud_integral(scene.clouds, scene.eye.xyz, ray, distance(point,scene.eye.xyz),
                           vec3(0.0), vec3(0.0), vec3(0.0), sun, cloud_trans);
            transmission *= cloud_trans;
            continue;
        }
        float spread = max(MIN_SUN_SPREAD, blur * blur);
        float alignment = max(dot(reflected, -normalize(lamp.pos.xyz)), 0.0);
        environment += lamp.color.rgb * pow(alignment, SUN_EXPONENT / spread) * (1.0 - blur);
    }
    environment = local.rgb + (1.0 - local.a) * environment;
    float absorption = (1.0 - fresnel) * clamp(opacity, 0.0, 1.0);
    // Premultiplied pane over a background that already contains the air.
    // Fade the pane contribution and its opacity together.
    out_color = transmission * vec4(fresnel * environment + absorption * tint, fresnel + absorption);
}
