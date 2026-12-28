#ifndef GENOS_CLOUDS
#define GENOS_CLOUDS
float cloud_hash(vec2 lattice) {
    uvec2 v = uvec2(ivec2(lattice));
    uint h = v.x * 0x9e3779b9u ^ v.y * 0x85ebca6bu;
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

float cloud_sun(vec4 layer, vec3 origin, vec3 toward) {
    if (layer.w <= 0.0 || toward.y <= 0.0 || origin.y >= layer.z) return 1.0;
    vec2 hit = origin.xz + toward.xz * ((layer.z-origin.y)/max(toward.y,0.02));
    return exp(-1.6 * cloud_density(layer,hit) / max(toward.y,0.35));
}
#endif
