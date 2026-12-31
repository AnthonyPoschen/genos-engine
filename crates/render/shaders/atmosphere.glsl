#include "night_sky.glsl"
#define SMALL_AIR_RISE 0.001

// Directional sky in scene-linear units. The ambient input is diffuse sky
// radiance. Only camera and reflection rays see the solar disk.
vec3 sky_radiance(float altitude, vec3 ray, vec3 sun, vec3 direct, vec3 ambient, float extinction, bool disk) {
    const float NIGHT_SKY_SUN_Y = -0.06;
    float elevation = clamp(ray.y, 0.0, 1.0);
    float mu = clamp(dot(ray, sun), -1.0, 1.0);
    const float HORIZON_FALLOFF = 12.5;
    float air = exp(-elevation * HORIZON_FALLOFF);
    // Remaining molecular and aerosol columns above the ray origin.
    // Fade back to ground lighting for descending rays through valley air.
    float height = max(altitude, 0.0) * smoothstep(-0.08, 0.0, ray.y);
    vec2 above = exp(-height / vec2(8000.0, 350.0));
    float haze = clamp(extinction * 0.7, 0.0, 0.85) * above.y;
    vec3 zenith = ambient * vec3(0.34, 0.69, 1.35);
    vec3 horizon = ambient * vec3(2.4, 2.0, 1.65);
    vec3 molecular = mix(zenith, horizon, air) * (0.85 + 0.35 * mu * mu);
    vec3 scattered = mix(molecular * above.x, horizon, haze);
    float facing = max(mu, 0.0);
    float forward = pow(facing, 9.0) * (0.05 * above.x + haze * 0.28) + pow(facing, 160.0) * 0.24 * above.y;
    // 0.53 degree diameter, with a narrow soft edge for subpixel coverage.
    float solar = disk ? 120.0 * smoothstep(0.999983, 0.999994, mu) : 0.0;
    vec3 sky = scattered + direct * (forward + solar);
    if (disk && scene.night_at != 0u && sun.y < NIGHT_SKY_SUN_Y && ray.y > 0.0)
        sky += night_radiance(ray, sun, extinction);
    return sky;
}

#include "clouds.glsl"
vec3 cloud_integral(vec4 layer, vec3 eye, vec3 ray, float limit, vec3 sky, vec3 direct, vec3 ambient, vec3 sun, out float trans) {
    const float CLOUD_STEP_GROWTH = 1.125;
    const float CLOUD_FIRST_STEP_M = 28.0;
    const float CLOUD_EDGE_SCALE_M = 224.0;
    const float MIN_CLOUD_TRANSMISSION = 0.008;
    trans = 1.0;
    if (layer.w <= 0.0) return sky;
    vec2 span = cloud_bounds(layer,eye.y,ray.y,min(limit,60000.0));
    if (span.y <= span.x) return sky;
    float t = span.x;
    vec3 radiance = vec3(0.0);
    float rim = pow(max(dot(ray,sun),0.0),8.0);
    // All directions share the same distances. Starting at the nearest
    // possible cloud keeps vertical rays detailed even from high above.
    float start = abs(eye.y - clamp(eye.y,layer.z,layer.z+CLOUD_HEIGHT));
    // Edges are 28 * (1.125^i - 1) / 0.125 metres from start. Skip
    // intervals before entry without shifting the samples along the ray.
    float index = floor(log2(1.0 + max(t-start,0.0)/CLOUD_EDGE_SCALE_M) / log2(CLOUD_STEP_GROWTH));
    float edge = CLOUD_EDGE_SCALE_M * (exp2(index * log2(CLOUD_STEP_GROWTH)) - 1.0);
    for (int i=0; i<49 && t<span.y && trans>MIN_CLOUD_TRANSMISSION; ++i) {
        edge = edge * CLOUD_STEP_GROWTH + CLOUD_FIRST_STEP_M;
        float stride = max(0.0,min(span.y,start+edge)-t);
        vec3 p = eye+ray*(t+0.5*stride);
        float density = cloud_volume(layer,p);
        if (density<=0.0) {
            t += stride;
            continue;
        }
        float opacity = 1.0-exp(-0.012*density*stride);
        float light = cloud_sun(layer,p,sun);
        vec3 lit = ambient*(0.68+0.45*light)+direct*(0.055+light*(0.27+0.25*rim));
        radiance += trans*opacity*mix(lit,sky,smoothstep(12000.0,60000.0,t));
        trans *= 1.0-opacity;
        t += stride;
    }
    return radiance + trans*sky;
}

vec3 cloud_view(vec4 layer, vec3 eye, vec3 ray, float limit, vec3 sky, vec3 direct, vec3 ambient, vec3 sun) {
    float trans;
    return cloud_integral(layer,eye,ray,limit,sky,direct,ambient,sun,trans);
}

// Use a single scattering estimate for the elevated part of the column.
// A thick layer predominantly receives diffuse skylight. Light travelling
// nearly along the sun direction also sees the forward scattering lobe.
vec3 regional_radiance(vec4 depth, vec4 lighting, vec3 ray, vec3 air, vec3 target, vec3 direct, vec3 ambient, vec3 sun) {
    float sunward = pow(max(0.0, dot(ray,sun)), 8.0);
    float trans = exp(-depth.x);
    float cloud_weight = clamp(depth.y / max(1e-6,1.0-trans),0.0,1.0);
    float light = sqrt(max(0.0,1.0-depth.y));
    vec3 cloud = ambient * (0.68 + 0.45*light) + direct * (0.055 + light * (0.27 + 0.25*sunward));
    // Near a dark surface, a short path through dense low particles
    // receives less diffuse fill than the unobstructed horizon. Restore
    // the full horizon as the path becomes opaque. Keep direct contrast
    // at exp(-depth.x) for both the camera and reflections.
    float veil = (1.0-exp(-depth.z))*trans;
    if (lighting.w > 0.0) {
        // Each contribution was lit at its own position before blending.
        vec3 response = lighting.xyz / lighting.w;
        float visible = smoothstep(0.0,0.65,depth.y);
        vec3 lit = ambient * response.x + direct * response.y;
        float detail = clamp(lighting.w / max(depth.y,1e-6),0.0,1.0);
        cloud = mix(cloud,lit,detail*visible*0.84);
        cloud_weight *= mix(1.0,response.z,0.35*detail*(1.0-smoothstep(0.6,1.0,depth.y)));
    }
    vec3 source = mix(air,cloud,cloud_weight);
    return mix(source,target,trans) - air * (0.9 * veil * (1.0-cloud_weight));
}

// Shared by the water and pane passes. Fog on the eye leg is separate
// from fog encountered after the ray reflects away from the surface.
vec3 reflected_air(vec3 point, vec3 ray, vec3 sun, vec3 direct, vec3 ambient,
                   float extinction, vec4 layer, float sharpness) {
    vec3 air = sky_radiance(point.y, ray, sun, direct, ambient, extinction, false);
    vec3 sky = mix(air, sky_radiance(point.y, ray, sun, direct, ambient, extinction, true), sharpness);
    vec3 target = cloud_view(layer, point, ray, 1e30, sky, direct, ambient, sun);
    if (scene.weather_at == 0u) return target;
    vec4 lighting;
    vec4 depth = weather_path(point, ray, 1e30, false, sun, lighting);
    return regional_radiance(depth, lighting, ray, air, target, direct, ambient, sun);
}

float air_transmission(vec3 eye, vec3 ray, float range, float extinction) {
    if (scene.weather_at != 0u) return exp(-weather_depth(eye, ray, range));
    float rise = clamp(ray.y * range / 1500.0, -30.0, 30.0);
    float average = abs(rise) < SMALL_AIR_RISE ? 1.0 - 0.5*rise : (1.0-exp(-rise))/rise;
    float density = min(1.0, exp(-eye.y/1500.0) * average);
    return exp(-extinction * 0.001 * range * density);
}
