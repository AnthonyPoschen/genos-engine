#version 450
#extension GL_GOOGLE_include_directive : require
#include "scene_data.glsl"
#include "reflections.glsl"
#include "scope_portal.glsl"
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
    for (uint i = 0u; i < scene.tail_at.w; ++i) {
        Lamp lamp = scene_lamp(grid_word(scene.grid_at.z + i));
        float spread = max(MIN_SUN_SPREAD, blur * blur);
        float alignment = max(dot(reflected, -normalize(lamp.pos.xyz)), 0.0);
        environment += lamp.color.rgb * pow(alignment, SUN_EXPONENT / spread) * (1.0 - blur);
    }
    float absorption = (1.0 - fresnel) * clamp(opacity, 0.0, 1.0);
    out_color = vec4(fresnel * environment + absorption * tint, fresnel + absorption);
}
