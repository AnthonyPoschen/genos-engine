const ivec2 BLADE_GRID = ivec2(9, 3);

ivec2 blade_origin(ivec2 tile, int band, int level) {
    ivec2 origin = ivec2(band * tile.x, 0);
    if (level != 0) origin += ivec2(tile.x - (tile.x >> (level - 1)), tile.y);
    return origin;
}

#ifndef BLADE_BAKE
layout(binding = 19) uniform sampler2D blade_templates;

vec2 blade_sample_at(ivec2 tile, int band, int level, vec2 at) {
    vec2 size = vec2(tile >> level);
    vec2 pixel = clamp(at * size, vec2(0.5), size - 0.5);
    return (vec2(blade_origin(tile, band, level)) + pixel) / vec2(tile * BLADE_GRID);
}

float blade_finish(int band, vec2 uv, vec2 dx, vec2 dy, float span, mat3 basis,
                   inout vec3 pigment, inout vec3 normal, inout float rough) {
    vec2 at = vec2(uv.x * 0.5 + 0.5, uv.y - float(band * 2));
    bool grass = band % 3 == 1;
    if (grass) pigment *= mix(0.61, 1.06, smoothstep(0., 0.88, at.y));
    float transmission = grass ? 0.86 : 0.72;
    float near = 1. - smoothstep(0.006, 0.025, span);
    if (near == 0.) {
        rough = 0.55;
        return transmission;
    }
    ivec2 tile = textureSize(blade_templates, 0) / BLADE_GRID;
    vec2 rate = vec2(tile) * vec2(0.5, 1.);
    vec2 x = dx * rate, y = dy * rate;
    int last = findMSB(tile.x);
    float lod = min(float(last), 0.5 * log2(max(1., max(dot(x,x), dot(y,y)))));
    int level = int(lod);
    vec2 a = blade_sample_at(tile, band, level, at);
    vec2 b = blade_sample_at(tile, band, min(level + 1, last), at);
    vec4 color = mix(textureLod(blade_templates, a, 0.), textureLod(blade_templates, b, 0.), fract(lod));
    const vec2 surface_offset = vec2(0., 0.5);
    vec4 surface = mix(textureLod(blade_templates, a + surface_offset, 0.),
                       textureLod(blade_templates, b + surface_offset, 0.), fract(lod));
    pigment *= mix(vec3(1.), color.rgb * 2., near);
    vec3 relief = basis * (surface.rgb - 0.5);
    normal = normalize(normal + near * (relief - normal * dot(normal, relief)));
    rough = mix(0.55, surface.a, near);
    return mix(transmission, color.a, near);
}
#endif
