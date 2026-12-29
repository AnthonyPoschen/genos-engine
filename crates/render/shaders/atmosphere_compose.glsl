#include "atmosphere.glsl"
#include "weather_grid.glsl"

vec3 outdoor_radiance(uvec2 pixel, vec3 surface, float metres, bool background) {
    float extinction = scene.fire_color.w;
    if (scene.weather_at != 0u && scene.view_up.w <= 0.0) {
        vec3 eye = lighting_eye_origin(pixel);
        vec3 ray = lighting_eye_dir(pixel);
        float limit = background ? 1e30 : metres;
        if (scene.tail_at.w == 0u)
            return mix(scene.sky.rgb, surface, exp(-weather_depth(eye,ray,limit)));
        Lamp sun = scene_lamp(grid_word(scene.grid_at.z));
        vec4 lighting;
        vec4 depth = weather_path(eye, ray, limit, false, -sun.pos.xyz, lighting);
        vec3 air = sky_radiance(eye.y, ray, -sun.pos.xyz, sun.color.rgb, scene.sky.rgb, extinction, false);
        vec3 target = background
            ? sky_radiance(eye.y, ray, -sun.pos.xyz, sun.color.rgb, scene.sky.rgb, extinction, true)
            : surface;
        target = cloud_view(scene.clouds, eye, ray, limit, target, sun.color.rgb, scene.sky.rgb, -sun.pos.xyz);
        return regional_radiance(depth, lighting, ray, air, target, sun.color.rgb, scene.sky.rgb, -sun.pos.xyz);
    }
    if (extinction <= 0.0 || scene.view_up.w > 0.0 || scene.tail_at.w == 0u) {
        return surface;
    }
    Lamp sun = scene_lamp(grid_word(scene.grid_at.z));
    vec3 ray = lighting_eye_dir(pixel);
    vec3 sky = sky_radiance(lighting_eye_origin(pixel).y, ray, -sun.pos.xyz, sun.color.rgb, scene.sky.rgb, extinction, background);
    if (background) return cloud_view(scene.clouds, lighting_eye_origin(pixel), ray, 1e30, sky, sun.color.rgb, scene.sky.rgb, -sun.pos.xyz);
    // Integrate an exponential density along the finite segment. Use the
    // midpoint limit for horizontal rays to avoid subtractive cancellation.
    float altitude = lighting_eye_origin(pixel).y;
    float rise = clamp(ray.y * metres / 1500.0, -30.0, 30.0);
    float average = abs(rise) < 0.001 ? 1.0 - rise * 0.5 : (1.0 - exp(-rise)) / rise;
    float density = min(1.0, exp(-altitude / 1500.0) * average);
    float transmission = exp(-extinction * 0.001 * metres * density);
    vec3 lit = mix(sky, surface, transmission);
    return cloud_view(scene.clouds, lighting_eye_origin(pixel), ray, metres, lit, sun.color.rgb, scene.sky.rgb, -sun.pos.xyz);
}
