#include "atmosphere.glsl"

vec3 outdoor_radiance(uvec2 pixel, vec3 surface, float metres, bool background) {
    float extinction = scene.fire_color.w;
    if (extinction <= 0.0 || scene.view_up.w > 0.0 || scene.tail_at.w == 0u) {
        return surface;
    }
    Lamp sun = scene_lamp(grid_word(scene.grid_at.z));
    vec3 ray = lighting_eye_dir(pixel);
    vec3 sky = sky_radiance(ray, -sun.pos.xyz, sun.color.rgb, scene.sky.rgb, extinction, background);
    if (background) return cloud_view(scene.clouds, lighting_eye_origin(pixel), ray, 1e30, sky, sun.color.rgb, scene.sky.rgb);
    // Integrate an exponential density along the finite segment. Use the
    // midpoint limit for horizontal rays to avoid subtractive cancellation.
    float altitude = lighting_eye_origin(pixel).y;
    float rise = clamp(ray.y * metres / 1500.0, -30.0, 30.0);
    float average = abs(rise) < 0.001 ? 1.0 - rise * 0.5 : (1.0 - exp(-rise)) / rise;
    float density = min(1.0, exp(-altitude / 1500.0) * average);
    float transmission = exp(-extinction * 0.001 * metres * density);
    vec3 lit = mix(sky, surface, transmission);
    return cloud_view(scene.clouds, lighting_eye_origin(pixel), ray, metres, lit, sun.color.rgb, scene.sky.rgb);
}
