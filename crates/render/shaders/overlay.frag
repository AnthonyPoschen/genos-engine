#version 450
layout(location = 0) in vec3 v_pos;
layout(location = 1) in vec3 v_albedo;
layout(location = 2) in vec3 v_normal;
layout(location = 3) in float v_shade;
layout(location = 4) in vec2 v_uv;
layout(location = 0) out vec4 out_color;

#extension GL_GOOGLE_include_directive : require
layout(std430, set = 0, binding = 2) readonly buffer ParticleImage {
    uint width;
    uint height;
    uint pad0;
    uint pad1;
    uint texels[];
} particle_image;

layout(std430, set = 0, binding = 10) readonly buffer OverlayAtlas {
    uint width;
    uint height;
    uint pad0;
    uint pad1;
    uint texels[];
} overlay_atlas;

const float CHANNEL_MAX = 255.0;
const float TEXEL_CENTER = 0.5;
const float EDGE_COVERAGE = 0.5;
const float SPRITE_SHADE_LIMIT = -2.5;
const float SHAPE_SHADE_LIMIT = -0.5;
const float SPRITE_ALPHA_OFFSET = 3.0;
const float SPRITE_ALPHA_CUTOFF = 0.004;
const float SHAPE_ALPHA_CUTOFF = 0.002;

vec4 particle_texel_at(int x, int y) {
    int w = int(particle_image.width);
    int h = int(particle_image.height);
    x = clamp(x, 0, w - 1);
    y = clamp(y, 0, h - 1);
    uint packed = particle_image.texels[uint(y) * particle_image.width + uint(x)];
    float r = float(packed & 255u) / CHANNEL_MAX;
    float g = float((packed >> 8u) & 255u) / CHANNEL_MAX;
    float b = float((packed >> 16u) & 255u) / CHANNEL_MAX;
    float a = float((packed >> 24u) & 255u) / CHANNEL_MAX;
    return vec4(r, g, b, a);
}

vec4 particle_bilinear(vec2 uv) {
    float x = uv.x * float(particle_image.width) - TEXEL_CENTER;
    float y = uv.y * float(particle_image.height) - TEXEL_CENTER;
    int x0 = int(floor(x));
    int y0 = int(floor(y));
    float tx = x - float(x0);
    float ty = y - float(y0);
    vec4 c00 = particle_texel_at(x0, y0);
    vec4 c10 = particle_texel_at(x0 + 1, y0);
    vec4 c01 = particle_texel_at(x0, y0 + 1);
    vec4 c11 = particle_texel_at(x0 + 1, y0 + 1);
    return mix(mix(c00, c10, tx), mix(c01, c11, tx), ty);
}

vec4 particle_texel(vec2 uv) {
    if (uv.x < 0.0 || particle_image.width == 0u || particle_image.height == 0u) {
        return vec4(1.0);
    }
    // Spread the ember core so one screen pixel is not a bright ridge.
    vec2 step = 6.0 / vec2(float(particle_image.width), float(particle_image.height));
    vec4 sum = vec4(0.0);
    for (int dy = -1; dy <= 1; dy++) {
        for (int dx = -1; dx <= 1; dx++) {
            sum += particle_bilinear(uv + vec2(float(dx), float(dy)) * step);
        }
    }
    return sum / 9.0;
}

vec4 overlay_texel_at(int x, int y) {
    int w = int(overlay_atlas.width);
    int h = int(overlay_atlas.height);
    x = clamp(x, 0, w - 1);
    y = clamp(y, 0, h - 1);
    uint packed = overlay_atlas.texels[uint(y) * overlay_atlas.width + uint(x)];
    float r = float(packed & 255u) / CHANNEL_MAX;
    float g = float((packed >> 8u) & 255u) / CHANNEL_MAX;
    float b = float((packed >> 16u) & 255u) / CHANNEL_MAX;
    float a = float((packed >> 24u) & 255u) / CHANNEL_MAX;
    return vec4(r, g, b, a);
}

vec4 overlay_bilinear(vec2 uv) {
    if (overlay_atlas.width == 0u || overlay_atlas.height == 0u) {
        return vec4(0.0);
    }
    float x = uv.x * float(overlay_atlas.width) - TEXEL_CENTER;
    float y = uv.y * float(overlay_atlas.height) - TEXEL_CENTER;
    int x0 = int(floor(x));
    int y0 = int(floor(y));
    float tx = x - float(x0);
    float ty = y - float(y0);
    vec4 c00 = overlay_texel_at(x0, y0);
    vec4 c10 = overlay_texel_at(x0 + 1, y0);
    vec4 c01 = overlay_texel_at(x0, y0 + 1);
    vec4 c11 = overlay_texel_at(x0 + 1, y0 + 1);
    return mix(mix(c00, c10, tx), mix(c01, c11, tx), ty);
}

// Screen rectangles, lines, SDF rounded quads, and textured UI sprites.
// Premultiplied alpha output so opaque rects (a=1) replace and translucent UI blends smoothly.
void main() {
    if (v_shade <= SPRITE_SHADE_LIMIT) {
        float alpha = clamp(-(v_shade + SPRITE_ALPHA_OFFSET), 0.0, 1.0);
        vec4 texel = overlay_bilinear(v_uv);
        float a = texel.a * alpha;
        if (a < SPRITE_ALPHA_CUTOFF) {
            discard;
        }
        vec3 rgb = v_albedo * texel.rgb;
        out_color = vec4(rgb * a, a);
        return;
    }
    if (v_shade <= SHAPE_SHADE_LIMIT) {
        float alpha = clamp(-(v_shade + 1.0), 0.0, 1.0);
        float cov;
        if (v_normal.z < 0.0) {
            float r = length(v_uv / max(v_normal.xy, vec2(1.0)));
            cov = smoothstep(1.0, 0.0, r);
            cov = cov * cov;
        } else {
            float rad = min(v_normal.z, min(v_normal.x, v_normal.y));
            vec2 q = abs(v_uv) - (v_normal.xy - vec2(rad));
            float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - rad;
            cov = clamp(EDGE_COVERAGE - d, 0.0, 1.0);
        }
        float a = alpha * cov;
        if (a < SHAPE_ALPHA_CUTOFF) {
            discard;
        }
        out_color = vec4(v_albedo * a, a);
        return;
    }
    vec4 texel = particle_texel(v_uv);
    if (v_uv.x >= 0.0 && texel.a < 0.04) {
        discard;
    }
    if (v_shade >= 0.5) {
        discard;
    }
    vec3 albedo = v_albedo * texel.rgb;
    out_color = vec4(albedo * texel.a, texel.a);
}
