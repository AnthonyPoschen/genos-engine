// Shared Nanite material atlas sampling and alpha-cutoff helpers.
// Matches `material_atlas.glsl` (`material_level`, `material_tap`, `material_bilinear`,
// `material_fetch`, `material_normal_fetch`) for exact parity across `vis_hw.frag`,
// `cluster_sw_raster.comp`, and `vis_shade.comp`.
#ifndef NANITE_ATLAS_GLSL
#define NANITE_ATLAS_GLSL

const float NANITE_TEXEL_CENTRE = 0.5;
const float NANITE_TEXEL_STEP = 1.0;

ivec2 nanite_atlas_texel(ivec2 p, ivec2 tile, ivec2 grid) {
    if (grid.x > 1) {
        return ivec2(p.x + (p.y / tile.y) * tile.x, p.y % tile.y);
    }
    if (grid.y > 1) {
        return ivec2(p.x % tile.x, p.y + (p.x / tile.x) * tile.y);
    }
    return p;
}

struct NaniteMaterialLevel {
    int lod;
    ivec2 tile;
    ivec2 limit;
    vec2 scale;
    vec2 lo;
    vec2 hi;
};

NaniteMaterialLevel nanite_material_level(sampler2D atlas, ivec2 raw_grid, uint last_lod, vec4 rect, int lod) {
    ivec2 grid = max(raw_grid, ivec2(1));
    int max_mip = max(textureQueryLevels(atlas) - 1, 0);
    int clamped_lod = clamp(lod, 0, max_mip);
    ivec2 physical = textureSize(atlas, clamped_lod);
    ivec2 tile = max(physical / grid, ivec2(1));
    ivec2 size = tile * grid.yx;
    vec2 scale = vec2(exp2(-float(clamped_lod)));
    vec2 lo = floor(rect.xy * scale);
    vec2 hi = max(lo, ceil((rect.xy + rect.zw) * scale) - NANITE_TEXEL_STEP);
    if (clamped_lod > 0 && last_lod > 0u) {
        ivec2 base_phys = max(textureSize(atlas, 0) / grid * grid.yx, ivec2(1));
        scale = vec2(size) / vec2(base_phys);
        lo = ceil(rect.xy * scale);
        hi = max(lo, floor((rect.xy + rect.zw) * scale) - NANITE_TEXEL_STEP);
    }
    vec2 edge = vec2(max(size - 1, ivec2(0)));
    return NaniteMaterialLevel(
        clamped_lod,
        tile,
        max(physical - 1, ivec2(0)),
        scale,
        clamp(lo, vec2(0.0), edge),
        clamp(hi, vec2(0.0), edge)
    );
}

vec4 nanite_material_tap(sampler2D atlas, ivec2 raw_grid, vec4 rect, vec2 uv, NaniteMaterialLevel mip, bool filtered) {
    ivec2 grid = max(raw_grid, ivec2(1));
    vec2 p = (rect.xy + fract(uv) * rect.zw) * mip.scale - NANITE_TEXEL_CENTRE;
    if (filtered && grid == ivec2(1)) {
        vec2 at = clamp(p, mip.lo, mip.hi) + NANITE_TEXEL_CENTRE;
        return textureLod(atlas, at / vec2(mip.limit + 1), float(mip.lod));
    }
    vec2 f = fract(p);
    vec2 b = floor(p);
    ivec2 c00 = ivec2(clamp(b, mip.lo, mip.hi));
    ivec2 c11 = ivec2(clamp(b + NANITE_TEXEL_STEP, mip.lo, mip.hi));
    ivec2 a = nanite_atlas_texel(c00, mip.tile, grid);
    ivec2 d = nanite_atlas_texel(c11, mip.tile, grid);
    if (filtered && d - a == c11 - c00) {
        vec2 at = mix(vec2(a), vec2(d), f) + NANITE_TEXEL_CENTRE;
        return textureLod(atlas, at / vec2(mip.limit + 1), float(mip.lod));
    }
    ivec2 step_x = ivec2(c11.x - c00.x, 0);
    ivec2 step_y = ivec2(0, c11.y - c00.y);
    bool vertical = grid.x <= 1 && grid.y > 1;
    ivec2 right = vertical ? (d - step_y) : (a + step_x);
    ivec2 down = vertical ? (a + step_y) : (d - step_x);
    vec4 t00 = texelFetch(atlas, min(a, mip.limit), mip.lod);
    vec4 t10 = texelFetch(atlas, min(right, mip.limit), mip.lod);
    vec4 t01 = texelFetch(atlas, min(down, mip.limit), mip.lod);
    vec4 t11 = texelFetch(atlas, min(d, mip.limit), mip.lod);
    return mix(mix(t00, t10, f.x), mix(t01, t11, f.x), f.y);
}

vec4 nanite_material_bilinear(sampler2D atlas, ivec2 grid, uint last_lod, vec4 rect, vec2 uv, int lod) {
    return nanite_material_tap(atlas, grid, rect, uv, nanite_material_level(atlas, grid, last_lod, rect, lod), false);
}

vec4 nanite_material_fetch(
    sampler2D atlas,
    ivec2 grid,
    uint resident_lod,
    uint base_shift,
    uint last_lod,
    vec4 raw_rect,
    vec2 uv
) {
    ivec2 size0 = textureSize(atlas, 0);
    if (uv.x < 0.0 || raw_rect.z <= 0.5 || size0.x <= 0 || size0.y <= 0) {
        return vec4(1.0);
    }
    vec4 rect = raw_rect * exp2(-float(base_shift));
    return nanite_material_bilinear(atlas, grid, last_lod, rect, uv, int(resident_lod));
}

bool nanite_alpha_clipped(
    sampler2D color_atlas,
    ivec2 color_grid,
    uint color_lod,
    uint color_base,
    uint color_last_lod,
    vec4 raw_color_rect,
    float alpha_cutoff,
    vec2 uv
) {
    if (alpha_cutoff <= 0.0 || uv.x < 0.0 || raw_color_rect.z <= 0.5) {
        return false;
    }
    vec4 texel = nanite_material_fetch(
        color_atlas, color_grid, color_lod, color_base, color_last_lod, raw_color_rect, uv
    );
    return texel.a < alpha_cutoff;
}

#endif
