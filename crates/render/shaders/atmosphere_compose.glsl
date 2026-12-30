#include "atmosphere.glsl"
#include "weather_grid.glsl"

vec3 outdoor_radiance(uvec2 pixel, vec3 surface, float metres, bool background) {
    float extinction = scene.fire_color.w;
    bool regional = scene.weather_at != 0u;
    bool lit = scene.tail_at.w != 0u;
    if (scene.view_up.w > 0.0 || (!regional && (extinction <= 0.0 || !lit))) return surface;

    vec3 eye = lighting_eye_origin(pixel);
    vec3 ray = lighting_eye_dir(pixel);
    float limit = background ? 1e30 : metres;
    vec3 toward = vec3(0.0);
    vec3 direct = vec3(0.0);
    if (lit) {
        Lamp sun = scene_lamp(grid_word(scene.grid_at.z));
        toward = -sun.pos.xyz;
        direct = sun.color.rgb;
    }

    // A single trace serves both sunlit and unlit scenes. Without a sun
    // only optical depth contributes, and there is no lamp to read.
    vec4 lighting;
    vec4 depth;
    if (regional) {
        depth = weather_path(eye, ray, limit, false, toward, lighting);
        if (!lit) return mix(scene.sky.rgb, surface, exp(-depth.x));
    }

    vec3 air = sky_radiance(eye.y, ray, toward, direct, scene.sky.rgb, extinction, false);
    vec3 target = surface;
    if (background) {
        target = sky_radiance(eye.y, ray, toward, direct, scene.sky.rgb, extinction, true);
    } else if (!regional) {
        // Integrate an exponential density along the finite segment. Use the
        // midpoint limit for horizontal rays to avoid subtractive cancellation.
        float rise = clamp(ray.y * metres / 1500.0, -30.0, 30.0);
        float average = abs(rise) < 0.001 ? 1.0 - rise * 0.5 : (1.0 - exp(-rise)) / rise;
        float density = min(1.0, exp(-eye.y / 1500.0) * average);
        target = mix(air, surface, exp(-extinction * 0.001 * metres * density));
    }
    target = cloud_view(scene.clouds, eye, ray, limit, target, direct, scene.sky.rgb, toward);
    if (!regional) return target;
    return regional_radiance(depth, lighting, ray, air, target, direct, scene.sky.rgb, toward);
}
