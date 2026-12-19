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
    uint color_last_lod;
} atlas_mode;
layout(set = 0, binding = 4) uniform sampler2D material_color;
layout(set = 0, binding = 7) uniform sampler2D material_normal;

// Heightfield triangles wind upwards. Use the same side for depth and colour
// even when both sides of a distant ridge round to the same depth.
const uint MAT_TERRAIN = 1u << 24u;
#ifndef HEIGHT_VERTEX
bool terrain_back_face(uint flags) {
    return (flags & MAT_TERRAIN) != 0u && !gl_FrontFacing;
}

#endif

// Half a texel: a texel's centre sits half a texel in from its corner.
const float kTexelCentre = 0.5;
// One texel step, in the level's own texels.
const float kTexelStep = 1.0;

// A bilinear sample of the material's own rect at mip `lod`: the four texels
// round the point, each held inside the rect (scaled to that level), so a
// neighbour in the atlas never bleeds in at full size.
vec4 material_bilinear_color(vec4 rect, vec2 uv, int lod) {
    ivec2 size = textureSize(material_color, lod);
    float s = exp2(float(lod));
    vec2 lo = floor(rect.xy / s);
    vec2 hi = max(lo, ceil((rect.xy + rect.zw) / s) - kTexelStep);
    vec2 p = (rect.xy + fract(uv) * rect.zw) / s - kTexelCentre;
    if (lod > 0 && atlas_mode.color_last_lod > 0u) {
        // A chain can have odd dimensions. Only use whole texels inside
        // the scaled material rectangle, even next to a bright neighbour.
        vec2 scale = vec2(size) / vec2(textureSize(material_color, 0));
        lo = ceil(rect.xy * scale);
        hi = max(lo, floor((rect.xy + rect.zw) * scale) - kTexelStep);
        p = (rect.xy + fract(uv) * rect.zw) * scale - kTexelCentre;
    }
    vec2 f = fract(p);
    vec2 b = floor(p);
    ivec2 c00 = clamp(ivec2(clamp(b, lo, hi)), ivec2(0), size - 1);
    ivec2 c11 = clamp(ivec2(clamp(b + kTexelStep, lo, hi)), ivec2(0), size - 1);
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
    vec2 hi = max(lo, ceil((rect.xy + rect.zw) / s) - kTexelStep);
    vec2 p = (rect.xy + fract(uv) * rect.zw) / s - kTexelCentre;
    vec2 f = fract(p);
    vec2 b = floor(p);
    ivec2 c00 = clamp(ivec2(clamp(b, lo, hi)), ivec2(0), size - 1);
    ivec2 c11 = clamp(ivec2(clamp(b + kTexelStep, lo, hi)), ivec2(0), size - 1);
    vec4 t00 = texelFetch(material_normal, c00, lod);
    vec4 t10 = texelFetch(material_normal, ivec2(c11.x, c00.y), lod);
    vec4 t01 = texelFetch(material_normal, ivec2(c00.x, c11.y), lod);
    vec4 t11 = texelFetch(material_normal, c11, lod);
    return mix(mix(t00, t10, f.x), mix(t01, t11, f.x), f.y);
}

// Bilinear at the resident level. Only that level of the device atlas holds
// texels: the RGBA path blits the resident mip up into level 0 and the block
// path copies it into its own level, and no coarser level is filled. The atlas
// used to be read with one texelFetch (nearest): a baked map drew hard squares
// on every worn edge. Trilinear filtering waits on the renderer filling the
// atlas's mip chain on the GPU.
vec4 material_fetch(vec4 rect, vec2 uv) {
    ivec2 size = textureSize(material_color, 0);
    if (uv.x < 0.0 || rect.z <= 0.5 || size.x <= 0 || size.y <= 0) {
        return vec4(1.0);
    }
    return material_bilinear_color(rect, uv, int(atlas_mode.color_lod));
}

vec4 material_normal_fetch(vec4 rect, vec2 uv) {
    ivec2 size = textureSize(material_normal, 0);
    const float material_rect_present = 0.5;
    if (uv.x < 0.0 || rect.z <= material_rect_present || size.x <= 0 || size.y <= 0) {
        return vec4(material_rect_present, material_rect_present, 1.0, 1.0);
    }
    return material_bilinear_normal(rect, uv, int(atlas_mode.normal_lod));
}

float material_normal_alpha(vec4 rect, vec2 uv) {
    return material_normal_fetch(rect, uv).a;
}

vec3 material_normal_at(vec4 rect, vec2 uv) {
    return material_normal_fetch(rect, uv).rgb;
}

float material_linear(float c) {
    return c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4);
}
