#ifndef GENOS_CLOUDS
#define GENOS_CLOUDS
#include "weather_grid.glsl"
float cloud_hash(vec2 lattice) {
    uvec2 v = uvec2(ivec2(lattice));
    uint h = v.x * 0x9e3779b9u ^ v.y * 0x85ebca6bu; // visual noise: cloud density can repeat across lattice points
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    return float(h ^ (h >> 16u)) * (1.0 / 4294967296.0);
}

float cloud_noise(vec2 p) {
    vec2 f = fract(p);
    f = f*f*(3.0-2.0*f);
    vec2 i = floor(p);
    return mix(mix(cloud_hash(i),cloud_hash(i+vec2(1,0)),f.x),
               mix(cloud_hash(i+vec2(0,1)),cloud_hash(i+vec2(1,1)),f.x), f.y);
}

float cloud_density(vec4 layer, vec2 pos) {
    vec2 p = (pos - layer.xy) / 850.0;
    float n = 0.6*cloud_noise(p) + 0.26*cloud_noise(p*2.4) + 0.14*cloud_noise(p*6.7);
    return smoothstep(0.75,1.14,n + layer.w*0.91);
}

// Layer z is the base in world metres. Keep shadow and view rays on the
// same vertical profile, even when a receiver lies inside the cloud.
const float CLOUD_HEIGHT = 360.0;
vec2 cloud_bounds(vec4 layer, float height, float slope, float limit) {
    if (abs(slope) < 1e-6)
        return vec2(0.0, height >= layer.z && height <= layer.z + CLOUD_HEIGHT ? limit : 0.0);
    vec2 t = (layer.z + vec2(0.0,CLOUD_HEIGHT) - height) / slope;
    return vec2(max(0.0,min(t.x,t.y)),min(limit,max(t.x,t.y)));
}

float cloud_volume(vec4 layer, vec3 p) {
    float h = (p.y-layer.z)/CLOUD_HEIGHT;
    float mass = cloud_density(layer,p.xz);
    if (mass <= 0.0) return 0.0;
    float texture_n = cloud_noise((p.xz-layer.xy + h*vec2(47,-28))/65.0);
    float top = 0.18 + mass*0.70 + texture_n*0.12;
    return mass * smoothstep(0.0,0.14,h) * (1.0-smoothstep(top-0.18,top,h));
}

float procedural_sun(vec4 layer, vec3 origin, vec3 toward) {
    if (layer.w <= 0.0 || toward.y <= 0.0 || origin.y >= layer.z+CLOUD_HEIGHT) return 1.0;
    vec2 span = cloud_bounds(layer,origin.y,toward.y,60000.0);
    if (span.y <= span.x) return 1.0;
    float stride = (span.y-span.x)/4.0;
    float depth = 0.0;
    for (int i=0; i<4; ++i) {
        depth += cloud_volume(layer,origin + toward*(span.x+(float(i)+0.5)*stride));
    }
    return exp(-0.012*depth*stride);
}

float cloud_sun(vec4 layer, vec3 origin, vec3 toward) {
    float light = procedural_sun(layer, origin, toward);
    if (scene.weather_at == 0u || toward.y <= 0.0) return light;
    float cached = projected_sun(origin, toward);
    if (cached >= 0.0) return light * cached;
    return light * exp(-weather_path(origin, toward, 1e30, true).x);
}
// Only the lunar share of NightSky::ambient_scale travels through the
// cloud toward the moon. Preserve twilight and the moonless sky floor.
float lunar_visibility(vec3 origin, float cached) {
    if (scene.night_at == 0u || scene.tail_at.w == 0u ||
        (scene.weather_at == 0u && scene.clouds.w <= 0.0)) return 1.0;
    float night = smoothstep(0.06, 0.22, scene_lamp(grid_word(scene.grid_at.z)).pos.y);
    vec4 moon = uintBitsToFloat(scene.tail[scene.night_at]);
    float lunar = night * 2.65 * moon.w * moon.w * max(0.0, moon.y);
    if (lunar <= 0.0) return 1.0;
    float base = mix(1.0, 0.35, night);
    float light = cached >= 0.0 ? cached : cloud_sun(scene.clouds, origin, moon.xyz);
    return (base + lunar * light) / (base + lunar);
}

float lunar_visibility(vec3 origin) {
    return lunar_visibility(origin,-1.0);
}
#endif
