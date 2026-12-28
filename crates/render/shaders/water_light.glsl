#include "atmosphere.glsl"
// RGB approximation for a homogeneous water column. All distances in metres.
// The light falls off vertically before it reaches a point in the column.
// The view ray then carries the remaining light and the scattered sunlight.
const vec3 EXTINCTION = vec3(0.51, 0.235, 0.176);
const vec3 DOWNWARD = vec3(0.295, 0.097, 0.065);

vec3 water_light(vec3 ray) {
    const float diffuse_sun = 0.205;
    const float forward_gain = 0.53;
    const float phase_exponent = 5.0;
    const float fill = 0.58;
    const float sky_gain = 0.78;
    const float grazing_fill = 0.20;
    const float up_gain = 0.41;
    float forward = pow(max(0.0, dot(ray, water.sun.xyz)), phase_exponent);
    float angle = fill + sky_gain * clamp(ray.y + grazing_fill, 0.0, 1.0);
    float direct = diffuse_sun + up_gain * max(ray.y, 0.0) + forward_gain * forward;
    return v_appearance.rgb * (water.ambient.rgb * angle + water.sunlight.rgb * direct * cloud_sun(water.clouds, water.eye.xyz + v_pos, water.sun.xyz));
}

// Analytic integral of exp(-extinction*t - downward*depth(t)) along
// a straight segment. DOWNWARD < EXTINCTION keeps the denominator positive
// even for a ray pointing vertically back up to the surface.
vec3 through_water(vec3 background, float distance, float start_depth, vec3 ray, vec3 light) {
    float end_depth = max(0.0, start_depth - distance * ray.y);
    float slope = (end_depth - start_depth) / max(distance, DEPTH_ALONG_EPS);
    float density = 1.0 / v_appearance.w;
    vec3 start = exp(-DOWNWARD * start_depth * density);
    vec3 end = exp((-DOWNWARD * end_depth - EXTINCTION * distance) * density);
    vec3 scatter = (start - end) / (1.0 + (DOWNWARD / EXTINCTION) * slope);
    return background * end + light * scatter;
}

// Approximate the bright horizon and the wider halo around the reflected
// sun. The wave and ripple normals already supply the changing direction.
vec3 sky_reflection(vec3 reflected) {
    if (water.sunlight.w > 0.0) {
        vec3 direct = water.sunlight.rgb / max(water.sun.y, 0.01);
        vec3 sky = sky_radiance(reflected, water.sun.xyz, direct, water.ambient.rgb, water.sunlight.w, true);
        vec3 point = water.eye.xyz + v_pos;
        vec3 target = cloud_view(water.clouds, point, reflected, 1e30, sky, direct, water.ambient.rgb, water.sun.xyz);
        if (scene.weather_at == 0u) return target;
        vec2 depth = weather_path(point, reflected, 1e30, false);
        vec3 air = sky_radiance(reflected, water.sun.xyz, direct, water.ambient.rgb, water.sunlight.w, false);
        return regional_radiance(depth, reflected, air, target, direct, water.ambient.rgb, water.sun.xyz);
    }
    const vec3 horizon = vec3(1.08, 0.94, 0.83);
    const vec3 zenith = vec3(0.46, 0.61, 0.86);
    const float halo_power = 14.0;
    const float glint_power = 320.0;
    const float halo_gain = 0.33;
    const float glint_gain = 9.0;
    float elevation = sqrt(clamp(reflected.y, 0.0, 1.0));
    float sun = clamp(dot(water.sun.xyz, reflected), 0.0, 1.0);
    vec3 sky = water.ambient.rgb * mix(horizon, zenith, elevation);
    return sky + water.sunlight.rgb * (halo_gain * pow(sun, halo_power)
                                     + glint_gain * pow(sun, glint_power));
}

// Thin, backlit wave tops show more of the short green-blue light path.
// Use the same area loss as the foam, including when whitecaps are off.
vec3 crest_light(vec3 incident, vec3 normal) {
    const float crest_max = 0.09;
    const float wrap = 0.56;
    const float overhead = 0.24;
    const vec3 tint = vec3(0.39130435, 0.65384615, 0.46122449);
    float crest = smoothstep(0.0, crest_max, v_uv.x);
    float alignment = max(0.0, dot(incident.xz, water.sun.xz));
    float side = max(0.0, dot(normal, water.sun.xyz));
    float grazing = mix(1.0, overhead, clamp(dot(normal, -incident), 0.0, 1.0));
    return v_appearance.rgb * tint * water.sunlight.rgb * cloud_sun(water.clouds, water.eye.xyz + v_pos, water.sun.xyz) * crest * grazing * (alignment + wrap * side);
}
