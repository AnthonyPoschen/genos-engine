#include "night_sky.glsl"
// Directional sky in scene-linear units. The ambient input is diffuse sky
// radiance. Only camera and reflection rays see the solar disk.
vec3 sky_radiance(float altitude, vec3 ray, vec3 sun, vec3 direct, vec3 ambient, float extinction, bool disk) {
    float elevation = clamp(ray.y, 0.0, 1.0);
    float mu = clamp(dot(ray, sun), -1.0, 1.0);
    float air = exp(-elevation * 4.5);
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
    if (disk && scene.night_at != 0u && sun.y < -0.06 && ray.y > 0.0)
        sky += night_radiance(ray, sun, extinction);
    return sky;
}

#include "clouds.glsl"
vec3 cloud_integral(vec4 layer, vec3 eye, vec3 ray, float limit, vec3 sky, vec3 direct, vec3 ambient, vec3 sun, out float trans) {
    trans = 1.0;
    if (layer.w <= 0.0) return sky;
    vec2 span = cloud_bounds(layer,eye.y,ray.y,min(limit,60000.0));
    if (span.y <= span.x) return sky;
    float t = span.x;
    vec3 radiance = vec3(0.0);
    float rim = pow(max(dot(ray,sun),0.0),8.0);
    for (int i=0; i<20 && t<span.y && trans>0.008; ++i) {
        float stride = min(span.y-t,max(28.0,(span.y-t)/float(20-i)));
        vec3 p = eye+ray*(t+0.5*stride);
        float density = cloud_volume(layer,p);
        if (density<=0.0) {
            t += max(stride,min(120.0,2.0*stride));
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

// 64 cubed periodic Perlin-Worley field directly before the three map headers.
float billow_texel(ivec3 cell) {
    uvec3 p = uvec3(cell) & uvec3(63u);
    uint i = p.x + 64u*p.y + 4096u*p.z;
    uint bits = scene.tail[scene.weather_at-3u-16384u+(i>>4u)][(i>>2u)&3u];
    return float((bits >> (8u*(i&3u))) & 255u) / 255.0;
}

float billow(vec3 p) {
    ivec3 a = ivec3(floor(p));
    vec3 w = fract(p);
    vec4 x = mix(vec4(billow_texel(a),billow_texel(a+ivec3(0,1,0)),
                      billow_texel(a+ivec3(0,0,1)),billow_texel(a+ivec3(0,1,1))),
                 vec4(billow_texel(a+ivec3(1,0,0)),billow_texel(a+ivec3(1,1,0)),
                      billow_texel(a+ivec3(1,0,1)),billow_texel(a+ivec3(1,1,1))),w.x);
    vec2 y = mix(x.xz,x.yw,w.y);
    return mix(y.x,y.y,w.z);
}

// Follow the upper wind. Overlap two advection intervals to stop wind
// changes from dragging fine structure kilometres after a long session.
float cloud_texture(vec3 point, float scale) {
    float t = fract(scene.clouds.z / 120.0);
    vec3 velocity = vec3(scene.clouds.x,0.0,scene.clouds.y);
    vec3 a = (point - velocity*(120.0*t))/32.0;
    vec3 b = (point - velocity*(120.0*fract(t+0.5)))/32.0;
    float w = smoothstep(0.0,0.5,abs(t-0.5));
    return mix(billow(a*scale),billow(b*scale),w);
}

// Use a single scattering estimate for the elevated part of the column.
// A thick layer predominantly receives diffuse skylight. Light travelling
// nearly along the sun direction also sees the forward scattering lobe.
vec3 regional_radiance(vec4 depth, vec3 eye, vec3 ray, vec3 air, vec3 target, vec3 direct, vec3 ambient, vec3 sun) {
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
    if (scene.clouds.w == -1.0 && scene.weather_at >= 16387u && depth.y > 0.0001) {
        float distance_m = depth.w / depth.y;
        vec3 p = eye + ray * distance_m;
        // Shape the scattered light without changing the integrated
        // transmission used for aircraft visibility and target contrast.
        // Keep the trilinear fetch loop compact even in shaders that
        // compose several reflected rays.
        vec4 taps;
        [[dont_unroll]] for (int i=0;i<4;++i) {
            float scale = i==1 ? 3.8 : i==2 ? 10.5 : 1.35;
            taps[i] = cloud_texture(i==3 ? p+80.0*sun : p,scale);
        }
        float body = taps.x;
        float n = dot(taps.xyz,vec3(0.60,0.28,0.12));
        float toward = taps.w;
        float rim = smoothstep(0.05,0.55,body-toward);
        float edge = smoothstep(0.36,0.68,n + 0.48*cloud_weight - 0.20);
        float detail = smoothstep(100.0,450.0,distance_m)*(1.0-smoothstep(14000.0,40000.0,distance_m));
        float visible = smoothstep(0.0,0.65,depth.y);
        float relief = clamp(0.5 + 0.92*(body-toward) + 1.1*(n-0.5),0.0,1.0);
        vec3 lit = ambient*(0.66+0.52*relief) + direct*(0.049+relief*(0.26+0.2*sunward)+0.09*rim);
        cloud = mix(cloud,lit,detail*visible*0.84);
        cloud_weight *= mix(1.0,edge,0.35*detail*(1.0-smoothstep(0.6,1.0,depth.y)));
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
    vec4 depth = weather_path(point, ray, 1e30, false);
    return regional_radiance(depth, point, ray, air, target, direct, ambient, sun);
}

float air_transmission(vec3 eye, vec3 ray, float range, float extinction) {
    if (scene.weather_at != 0u) return exp(-weather_depth(eye, ray, range));
    float rise = clamp(ray.y * range / 1500.0, -30.0, 30.0);
    float average = abs(rise) < 0.001 ? 1.0 - 0.5*rise : (1.0-exp(-rise))/rise;
    float density = min(1.0, exp(-eye.y/1500.0) * average);
    return exp(-extinction * 0.001 * range * density);
}
