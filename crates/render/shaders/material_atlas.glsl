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
    uint normal_last_lod;
    uint anisotropy;
    uint color_base;
    uint normal_base;
    ivec2 color_grid;
    ivec2 normal_grid;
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

// Map each tap separately. A material can cross a strip boundary.
ivec2 atlas_texel(ivec2 p, ivec2 tile, ivec2 grid) {
    if (grid.x > 1) return ivec2(p.x + (p.y / tile.y) * tile.x, p.y % tile.y);
    if (grid.y > 1) return ivec2(p.x % tile.x, p.y + (p.x / tile.x) * tile.y);
    return p;
}

// Every anisotropic tap at a mip shares the same atlas layout and clamp.
struct MaterialLevel {
    int lod;
    ivec2 tile;
    ivec2 limit;
    vec2 scale;
    vec2 lo;
    vec2 hi;
};

MaterialLevel material_level(sampler2D atlas, ivec2 grid, uint last_lod, vec4 rect, int lod) {
    ivec2 physical = textureSize(atlas, lod);
    ivec2 tile = max(physical / grid, ivec2(1));
    ivec2 size = tile * grid.yx;
    vec2 scale = vec2(exp2(-float(lod)));
    vec2 lo = floor(rect.xy * scale);
    vec2 hi = max(lo, ceil((rect.xy + rect.zw) * scale) - kTexelStep);
    if (lod > 0 && last_lod > 0u) {
        // Odd dimensions require whole texels inside the scaled rectangle.
        scale = vec2(size) / vec2(textureSize(atlas, 0) / grid * grid.yx);
        lo = ceil(rect.xy * scale);
        hi = max(lo, floor((rect.xy + rect.zw) * scale) - kTexelStep);
    }
    vec2 edge = vec2(size - 1);
    return MaterialLevel(lod, tile, physical - 1, scale, clamp(lo, vec2(0), edge), clamp(hi, vec2(0), edge));
}

vec4 material_tap(sampler2D atlas, ivec2 grid, vec4 rect, vec2 uv, MaterialLevel mip) {
    vec2 p = (rect.xy + fract(uv) * rect.zw) * mip.scale - kTexelCentre;
    vec2 f = fract(p);
    vec2 b = floor(p);
    ivec2 c00 = ivec2(clamp(b, mip.lo, mip.hi));
    ivec2 c11 = ivec2(clamp(b + kTexelStep, mip.lo, mip.hi));
    // A folded strip preserves steps along its unwrapped axis. Map both
    // rows (or columns) independently in case the sample crosses a fold.
    ivec2 a = atlas_texel(c00, mip.tile, grid);
    ivec2 d = atlas_texel(c11, mip.tile, grid);
    ivec2 step_x = ivec2(c11.x - c00.x, 0);
    ivec2 step_y = ivec2(0, c11.y - c00.y);
    bool vertical = grid.x <= 1 && grid.y > 1;
    ivec2 right = vertical ? d - step_y : a + step_x;
    ivec2 down = vertical ? a + step_y : d - step_x;
    vec4 t00 = texelFetch(atlas, min(a, mip.limit), mip.lod);
    vec4 t10 = texelFetch(atlas, min(right, mip.limit), mip.lod);
    vec4 t01 = texelFetch(atlas, min(down, mip.limit), mip.lod);
    vec4 t11 = texelFetch(atlas, min(d, mip.limit), mip.lod);
    return mix(mix(t00, t10, f.x), mix(t01, t11, f.x), f.y);
}

vec4 material_bilinear(sampler2D atlas, ivec2 grid, uint last_lod, vec4 rect, vec2 uv, int lod) {
    return material_tap(atlas, grid, rect, uv, material_level(atlas, grid, last_lod, rect, lod));
}

vec4 material_fetch(vec4 rect, vec2 uv) {
    ivec2 size = textureSize(material_color, 0);
    if (uv.x < 0.0 || rect.z <= 0.5 || size.x <= 0 || size.y <= 0) {
        return vec4(1.0);
    }
    return material_bilinear(material_color, atlas_mode.color_grid, atlas_mode.color_last_lod, rect * exp2(-float(atlas_mode.color_base)), uv, int(atlas_mode.color_lod));
}

vec4 material_normal_fetch(vec4 rect, vec2 uv) {
    ivec2 size = textureSize(material_normal, 0);
    const float material_rect_present = 0.5;
    if (uv.x < 0.0 || rect.z <= material_rect_present || size.x <= 0 || size.y <= 0) {
        return vec4(material_rect_present, material_rect_present, 1.0, 1.0);
    }
    return material_bilinear(material_normal, atlas_mode.normal_grid, atlas_mode.normal_last_lod, rect * exp2(-float(atlas_mode.normal_base)), uv, int(atlas_mode.normal_lod));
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
