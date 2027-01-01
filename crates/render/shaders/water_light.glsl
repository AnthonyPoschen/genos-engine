#include "atmosphere.glsl"
// RGB approximation for a homogeneous water column. All distances in metres.
// The light falls off vertically before it reaches a point in the column.
// The view ray then carries the remaining light and the scattered sunlight.
const vec3 EXTINCTION = vec3(0.51, 0.235, 0.176);
const vec3 DOWNWARD = vec3(0.295, 0.097, 0.065);

// Share the integrated paths over distant sea. The normal, Fresnel
// response, celestial discs and wave animation remain per fragment.
bool sea_cached = false;

bool coastal_surface() {
    return water.grid.x > 0.0 && water.beach.z > 0.0 && v_shade < 0.0;
}
float near_sky_weight = 0.0;
vec4 sea_view, sea_view_light, sea_sky, sea_sky_light;
void sample_sea_air() {
    if (scene.weather_at == 0u || water.eye.y < 0.0 || water.clouds.w > 0.0) return;
    uint base = scene.tail[scene.weather_at-4u].x & SKY_INDEX_MASK;
    if (base == 0u) return;
    float radius = length(v_pos.xz);
    float level = water.eye.y + v_pos.y + water.sun.w*curve_drop(v_pos.xz);
    const float MIN_CACHE_RADIUS_M = 128.0;
    const float MAX_CACHE_RADIUS_M = 131072.0;
    const float MAX_WAVE_HEIGHT_M = 4.0;
    if (radius > MAX_CACHE_RADIUS_M || abs(level) > MAX_WAVE_HEIGHT_M) return;
    bool near_sea = radius < MIN_CACHE_RADIUS_M;
    float path_fraction = 1.0;
    if (near_sea) {
        if (water.sea.z >= 0.0 || abs(v_shade-water.sea.z) >= 0.5 || radius < 0.01 || sea_in_view_space()) return;
        // The polar grid starts at 128 m. A steep downward view may
        // leave the entire first ring outside the sky dispatch.
        vec2 offset = v_pos.xz*(MIN_CACHE_RADIUS_M/radius);
        vec3 leg = vec3(offset.x,-water.eye.y-water.sun.w*curve_drop(offset),offset.y);
        vec3 dir = normalize(leg);
        vec2 side = abs(vec2(dot(dir,scene.view_right.xyz),dot(dir,scene.view_up.xyz)));
        if (scene.scope_mask.w <= 1.0 && any(greaterThan(side,sky_scale()*dot(dir,sky_forward())))) return;
        path_fraction = min(1.0,length(v_pos)/length(leg));
        near_sky_weight = 1.0-smoothstep(0.5,1.0,path_fraction);
        radius = MIN_CACHE_RADIUS_M;
    }
    vec2 p = vec2(fract(atan(v_pos.z,v_pos.x)/6.28318530718)*float(SEA_DIMS.x),
                  (log2(radius)-7.0)*(float(SEA_DIMS.y-1u)/10.0));
    uvec2 cell = min(uvec2(p),SEA_DIMS-uvec2(1,2));
    uint row = base + SKY_DIMS.x*SKY_DIMS.y + cell.y*SEA_DIMS.x;
    uint a = row+cell.x, b = row+(cell.x+1u)%SEA_DIMS.x;
    uint offset = SEA_DIMS.x*SEA_DIMS.y;
    float unused;
    if (sea_in_view_space()) {
        float z = dot(v_pos,sky_forward());
        if (z <= 0.0) return;
        vec2 uv = vec2(dot(v_pos,scene.view_right.xyz),dot(v_pos,scene.view_up.xyz))/(z*sky_scale());
        if (any(greaterThan(abs(uv),vec2(1.0)))) return;
        vec2 q = (uv*0.5+0.5)*vec2(SEA_DIMS-1u);
        uvec2 c = min(uvec2(q),SEA_DIMS-2u);
        uint start = base + SKY_DIMS.x*SKY_DIMS.y + c.y*SEA_DIMS.x+c.x;
        sea_view = sky_filter(start,start+1u,SEA_DIMS.x,q-vec2(c),sea_view_light,unused);
    } else {
        sea_view = sky_filter(a,b,SEA_DIMS.x,p-vec2(cell),sea_view_light,unused);
        if (near_sea) {
            // Shorten the first cell at constant density. Scattering
            // weights carry opacity, not optical depth.
            float opacity = 1.0-exp(-sea_view.x);
            sea_view.xz *= path_fraction;
            float weight = opacity > 1e-5 ? (1.0-exp(-sea_view.x))/opacity : path_fraction;
            sea_view.y *= weight;
            sea_view_light *= weight;
        }
    }
    sea_sky = sky_filter(a+offset,b+offset,SEA_DIMS.x,p-vec2(cell),sea_sky_light,unused);
    sea_cached = true;
}

// These two paths depend on the surface point, not the direction of
// scattering. Share them across refraction, crests and the submerged view.
float water_sunlight, water_moonlight;
void sample_water_light() {
    vec3 point = water.eye.xyz + v_pos;
    if (coastal_surface() && !sea_cached) {
        float sun = scene.weather_at == 0u ? -1.0 : projected_sun(point, water.sun.xyz);
        water_sunlight = sun < 0.0 ? 1.0 : sun;
        water_moonlight = lunar_visibility(point, 1.0);
        return;
    }
    water_sunlight = sea_cached ? sea_sky.w : cloud_sun(water.clouds, point, water.sun.xyz);
    water_moonlight = lunar_visibility(point, sea_cached ? sea_sky.w : -1.0);
}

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
    return v_appearance.rgb * (water.ambient.rgb * water_moonlight * angle + water.sunlight.rgb * direct * water_sunlight);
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
        // A disc can be much narrower and brighter than an angular
        // interval. Keep its actual reflected path through a cloud edge.
        const float DISC_COSINE = 0.99995;
        const float NIGHT_SUN_Y = -0.06;
        bool disc = dot(reflected,water.sun.xyz) > DISC_COSINE;
        if (scene.night_at != 0u && water.sun.y < NIGHT_SUN_Y)
            disc = dot(reflected,uintBitsToFloat(scene.tail[scene.night_at].xyz)) > DISC_COSINE;
        if (sea_cached && !disc) {
            // In the surf the wave normal can steer a reflection far
            // from the polar ring's grazing sky ray.
            if (near_sky_weight > 0.0 && scene.scope_mask.w <= 1.0) {
                float z = dot(reflected,sky_forward());
                vec2 uv = vec2(dot(reflected,scene.view_right.xyz),dot(reflected,scene.view_up.xyz))
                          /(max(z,1e-5)*sky_scale());
                float edge = max(abs(uv.x),abs(uv.y));
                if (z > 0.0 && edge < 1.0) {
                    uint config = scene.tail[scene.weather_at-4u].x;
                    uvec2 dims = (config & SKY_LOW) != 0u ? LOW_SKY_DIMS : SKY_DIMS;
                    vec2 p = (uv*0.5+0.5)*vec2(dims-1u);
                    uvec2 c = min(uvec2(p),dims-2u);
                    uint start = (config & SKY_INDEX_MASK)+c.y*SKY_DIMS.x+c.x;
                    vec4 lighting;
                    float unused;
                    vec4 depth = sky_filter(start,start+1u,SKY_DIMS.x,p-vec2(c),lighting,unused);
                    float blend = near_sky_weight*(1.0-smoothstep(0.85,1.0,edge));
                    sea_sky = mix(sea_sky,depth,blend);
                    sea_sky_light = mix(sea_sky_light,lighting,blend);
                }
            }
            float y = water.eye.y+v_pos.y;
            vec3 air = sky_radiance(y,reflected,water.sun.xyz,direct,water.ambient.rgb,water.sunlight.w,false);
            vec3 sky = sky_radiance(y,reflected,water.sun.xyz,direct,water.ambient.rgb,water.sunlight.w,true);
            return regional_radiance(sea_sky,sea_sky_light,reflected,air,sky,direct,water.ambient.rgb,water.sun.xyz);
        }
        if (coastal_surface()) {
            return sky_radiance(water.eye.y+v_pos.y,reflected,water.sun.xyz,direct,
                                water.ambient.rgb,water.sunlight.w,true);
        }
        return reflected_air(water.eye.xyz + v_pos, reflected, water.sun.xyz, direct,
                             water.ambient.rgb, water.sunlight.w, water.clouds, 1.0);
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
    return v_appearance.rgb * tint * water.sunlight.rgb * water_sunlight * crest * grazing * (alignment + wrap * side);
}
