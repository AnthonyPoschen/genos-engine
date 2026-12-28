// Directional sky in scene-linear units. The ambient input is diffuse sky
// radiance. Only camera and reflection rays see the solar disk.
vec3 sky_radiance(vec3 ray, vec3 sun, vec3 direct, vec3 ambient, float extinction, bool disk) {
    float elevation = clamp(ray.y, 0.0, 1.0);
    float mu = clamp(dot(ray, sun), -1.0, 1.0);
    float air = exp(-elevation * 4.5);
    float haze = clamp(extinction * 0.7, 0.0, 0.85);
    vec3 zenith = ambient * vec3(0.34, 0.69, 1.35);
    vec3 horizon = ambient * vec3(2.4, 2.0, 1.65);
    vec3 molecular = mix(zenith, horizon, air) * (0.85 + 0.35 * mu * mu);
    vec3 scattered = mix(molecular, horizon, haze);
    float facing = max(mu, 0.0);
    float forward = pow(facing, 9.0) * (0.05 + haze * 0.28) + pow(facing, 160.0) * 0.24;
    // 0.53 degree diameter, with a narrow soft edge for subpixel coverage.
    float solar = disk ? 120.0 * smoothstep(0.999983, 0.999994, mu) : 0.0;
    return scattered + direct * (forward + solar);
}

#include "clouds.glsl"
vec3 cloud_view(vec4 layer, vec3 eye, vec3 ray, float limit, vec3 sky, vec3 direct, vec3 ambient) {
    if (layer.w <= 0.0 || abs(ray.y) < 0.0001) return sky;
    float t = (layer.z-eye.y)/ray.y;
    if (t <= 0.0 || t >= limit) return sky;
    vec2 pos = eye.xz + t*ray.xz;
    float density = cloud_density(layer, pos);
    float detail = cloud_noise((pos - layer.xy) * 0.025);
    float alpha = (1.0-exp(-density*(3.0+detail))) * exp(-t*0.000025);
    vec3 lit = ambient * (1.1-0.55*density) + direct * (0.34-0.22*density+0.06*detail);
    return mix(sky,lit,alpha);
}
