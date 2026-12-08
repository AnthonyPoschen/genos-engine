// Material atlases (gpu.rs). Binding 4 is the device-local base colour image.
// Binding 7 is the tangent-space normal. The source path stores sRGB bytes in
// an RGBA8 unorm image. The cooked path (ADR 0035) stores BC7 sRGB and BC5.
// Binding 1 says which: color_linear is 1 when a texel fetch is already linear
// (BC7 sRGB). color_lod and normal_lod are the resident mip. A rect with
// z <= 0, or a negative uv, keeps the vertex colour and the vertex normal.
layout(std140, set = 0, binding = 1) uniform AtlasMode {
    uint color_linear;
    uint color_lod;
    uint normal_lod;
    uint pad_atlas;
} atlas_mode;
layout(set = 0, binding = 4) uniform sampler2D material_color;
layout(set = 0, binding = 7) uniform sampler2D material_normal;

// A bilinear sample of the material's own rect at mip `lod`: the four texels
// round the point, each held inside the rect (scaled to that level), so a
// neighbour in the atlas never bleeds in at full size.
vec4 material_bilinear_color(vec4 rect, vec2 uv, int lod) {
    ivec2 size = textureSize(material_color, lod);
    float s = exp2(float(lod));
    vec2 lo = floor(rect.xy / s);
    vec2 hi = max(lo, ceil((rect.xy + rect.zw) / s) - 1.0);
    vec2 p = (rect.xy + fract(uv) * rect.zw) / s - 0.5;
    vec2 f = fract(p);
    vec2 b = floor(p);
    ivec2 c00 = clamp(ivec2(clamp(b, lo, hi)), ivec2(0), size - 1);
    ivec2 c11 = clamp(ivec2(clamp(b + 1.0, lo, hi)), ivec2(0), size - 1);
    vec4 t00 = texelFetch(material_color, c00, lod);
    vec4 t10 = texelFetch(material_color, ivec2(c11.x, c00.y), lod);
    vec4 t01 = texelFetch(material_color, ivec2(c00.x, c11.y), lod);
    vec4 t11 = texelFetch(material_color, c11, lod);
    return mix(mix(t00, t10, f.x), mix(t01, t11, f.x), f.y);
}

vec4 material_bilinear_normal(vec4 rect, vec2 uv, int lod) {
    ivec2 size = textureSize(material_normal, lod);
    float s = exp2(float(lod));
    vec2 lo = floor(rect.xy / s);
    vec2 hi = max(lo, ceil((rect.xy + rect.zw) / s) - 1.0);
    vec2 p = (rect.xy + fract(uv) * rect.zw) / s - 0.5;
    vec2 f = fract(p);
    vec2 b = floor(p);
    ivec2 c00 = clamp(ivec2(clamp(b, lo, hi)), ivec2(0), size - 1);
    ivec2 c11 = clamp(ivec2(clamp(b + 1.0, lo, hi)), ivec2(0), size - 1);
    vec4 t00 = texelFetch(material_normal, c00, lod);
    vec4 t10 = texelFetch(material_normal, ivec2(c11.x, c00.y), lod);
    vec4 t01 = texelFetch(material_normal, ivec2(c00.x, c11.y), lod);
    vec4 t11 = texelFetch(material_normal, c11, lod);
    return mix(mix(t00, t10, f.x), mix(t01, t11, f.x), f.y);
}

// The mip level a pixel covers: log2 of the larger texel step across the
// pixel (the UV derivatives, taken in uniform control flow by the caller),
// never finer than the resident level, never past the last level.
float material_lod(vec4 rect, vec2 duv_dx, vec2 duv_dy, uint resident, int levels) {
    vec2 tx = duv_dx * rect.zw;
    vec2 ty = duv_dy * rect.zw;
    float rho2 = max(dot(tx, tx), dot(ty, ty));
    float lod = 0.5 * log2(max(rho2, 1.0e-12));
    return clamp(lod, float(resident), float(max(levels - 1, int(resident))));
}

// Trilinear: bilinear on the two levels round the pixel's level, blended.
// The atlas used to be read with one texelFetch at the resident level:
// nearest texels up close (hard squares on every worn edge) and aliasing far off.
vec4 material_fetch(vec4 rect, vec2 uv, vec2 duv_dx, vec2 duv_dy) {
    ivec2 size = textureSize(material_color, 0);
    if (uv.x < 0.0 || rect.z <= 0.5 || size.x <= 0 || size.y <= 0) {
        return vec4(1.0);
    }
    int levels = textureQueryLevels(material_color);
    float lod = material_lod(rect, duv_dx, duv_dy, atlas_mode.color_lod, levels);
    int l0 = int(floor(lod));
    vec4 a = material_bilinear_color(rect, uv, l0);
    float t = lod - float(l0);
    if (t > 0.001 && l0 + 1 < levels) {
        a = mix(a, material_bilinear_color(rect, uv, l0 + 1), t);
    }
    return a;
}

vec4 material_normal_fetch(vec4 rect, vec2 uv, vec2 duv_dx, vec2 duv_dy) {
    ivec2 size = textureSize(material_normal, 0);
    const float material_rect_present = 0.5;
    if (uv.x < 0.0 || rect.z <= material_rect_present || size.x <= 0 || size.y <= 0) {
        return vec4(material_rect_present, material_rect_present, 1.0, 1.0);
    }
    int levels = textureQueryLevels(material_normal);
    float lod = material_lod(rect, duv_dx, duv_dy, atlas_mode.normal_lod, levels);
    int l0 = int(floor(lod));
    vec4 a = material_bilinear_normal(rect, uv, l0);
    float t = lod - float(l0);
    if (t > 0.001 && l0 + 1 < levels) {
        a = mix(a, material_bilinear_normal(rect, uv, l0 + 1), t);
    }
    return a;
}

float material_normal_alpha(vec4 rect, vec2 uv, vec2 duv_dx, vec2 duv_dy) {
    return material_normal_fetch(rect, uv, duv_dx, duv_dy).a;
}

vec3 material_normal_at(vec4 rect, vec2 uv, vec2 duv_dx, vec2 duv_dy) {
    return material_normal_fetch(rect, uv, duv_dx, duv_dy).rgb;
}

float material_linear(float c) {
    return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4);
}
