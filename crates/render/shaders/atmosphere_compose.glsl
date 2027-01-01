#include "atmosphere.glsl"
#include "weather_grid.glsl"

#ifdef GENOS_HDR_COMPOSE

// Sample only distant surfaces with continuous depth and transmission.
// Keep the full trace on silhouettes, near objects and cloud boundaries.
bool surface_air(uvec2 pixel, float metres, out vec4 depth, out vec4 lighting) {
    const float AIR_CONTRAST_LIMIT = 0.04;
    const float AIR_RANGE_TOLERANCE = 0.002;
    const float AIR_TAP_TRANSMISSION_TOLERANCE = 0.025;
    const float AIR_TAP_RANGE_TOLERANCE = 0.05;
    uint base = scene.tail[scene.weather_at-4u].x;
    if ((base & 0x80000000u) == 0u || metres < MIN_SURFACE_AIR_RANGE_M ||
        scene.monitor_eye.w > 0.0 || scene.scope_mask.w > 1.0) return false;
    uint stride = air_stride(pc.dims.xy);
    uvec2 cell = min(pixel/stride,AIR_DIMS-2u);
    uint a = (base & SKY_INDEX_MASK) - (AIR_DIMS.y-cell.y)*AIR_DIMS.x + cell.x;
    uvec2 span = min(uvec2(stride),pc.dims.xy-1u-cell*stride);
    vec2 f = vec2(pixel-cell*stride)/vec2(max(span,uvec2(1)));
    float contrast;
    depth = sky_filter(a,a+1u,AIR_DIMS.x,f,lighting,contrast);
    if (contrast >= AIR_CONTRAST_LIMIT || abs(depth.w*AIR_RANGE_UNIT_M-metres) > AIR_RANGE_TOLERANCE*metres) return false;
    for (uint i=0u; i<4u; ++i) {
        uvec4 v = scene.tail[a+(i&1u)+(i>>1u)*AIR_DIMS.x];
        if (abs(unpackHalf2x16(v.y).y*AIR_RANGE_UNIT_M-metres) > metres*AIR_TAP_RANGE_TOLERANCE ||
            abs(unpackHalf2x16(v.x).x-exp(-depth.x)) > AIR_TAP_TRANSMISSION_TOLERANCE) return false;
    }
    return true;
}
#endif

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
#ifdef GENOS_HDR_COMPOSE
        if (background || !surface_air(pixel, metres, depth, lighting))
#endif
            depth = weather_path(eye, ray, limit, false, toward, lighting);
        if (!lit) return mix(scene.sky.rgb, surface, exp(-depth.x));
    }

    vec3 air = sky_radiance(eye.y, ray, toward, direct, scene.sky.rgb, extinction, false);
    vec3 target = surface;
    if (background) {
        target = sky_radiance(eye.y, ray, toward, direct, scene.sky.rgb, extinction, true);
        // Cosmetic detail uses only the nearby share of elevated cloud.
        if (scene.weather_at >= 16388u && scene.clouds.w == -1.0) {
            float rise = 2350.0 - eye.y;
            vec4 fade = smoothstep(vec4(250,0.08,0,0.001),vec4(900,0.32,0.1,0.055),
                                   vec4(rise,ray.y,toward.y,depth.w));
            float visible = fade.x*fade.y*fade.z*fade.w;
            if (visible > 0.0) {
                // Cut obliquely through the periodic volume so adjacent
                // horizontal tiles show different slices.
                target = mix(target,scene.sky.rgb+direct*0.27,
                             visible*smoothstep(0.59,1.1,cloud_texture(
                                 mat3(1,0.67,0, 0,1,0, 0,0.41,1)*(eye + ray*(rise/ray.y)),2.4)));
            }
        }
    } else if (!regional) {
        // Integrate an exponential density along the finite segment. Use the
        // midpoint limit for horizontal rays to avoid subtractive cancellation.
        float rise = clamp(ray.y * metres / 1500.0, -30.0, 30.0);
        float average = abs(rise) < SMALL_AIR_RISE ? 1.0 - rise * 0.5 : (1.0 - exp(-rise)) / rise;
        float density = min(1.0, exp(-eye.y / 1500.0) * average);
        target = mix(air, surface, exp(-extinction * 0.001 * metres * density));
    }
    target = cloud_view(scene.clouds, eye, ray, limit, target, direct, scene.sky.rgb, toward);
    if (!regional) return target;
    return regional_radiance(depth, lighting, ray, air, target, direct, scene.sky.rgb, toward);
}
