// G-buffer record. header, then GBUF_STRIDE uints per pixel:
//   0 distance (float bits; all ones = nothing)
//   1 octahedral normal
//   2 albedo rgb and a flags byte (bit 0 two-sided, bits 1..7 ambient occlusion)
//   3 emission, then the direct pass overwrites it with direct light
//   4 roughness and metallic (unorm8), material flags in bits 24-25,
//     For foliage x=0 and y>0 encode transmission instead of the
//     mesh normal for mapped surfaces in bits 16-23 and 26-31. Flag bit 0:
//     rgb is base colour, and readers scale it by (1 - metallic). Without
//     bit 0 the metallic byte holds the recess below the shadow caster. Bit 1:
//     glTF PBR surface (exact 1 / pi diffuse BRDF instead of 0.8 / pi).
//   5 object / transform id (0 = none). Skinned meshes store the top-weight
//     bone id so mover texels attach like GIBS §1.5.
#ifndef GBUFFER_LAYOUT_GLSL
#define GBUFFER_LAYOUT_GLSL

const uint GBUF_STRIDE = 6u;

layout(std430, set = 0, binding = 6) buffer GBuffer {
    uvec4 header;
    uint words[];
} gbuf;

uint gbuf_word(uint pixel, uint comp) {
    return gbuf.words[pixel * GBUF_STRIDE + comp];
}

const float GBUF_OCCLUSION_MAX = 127.0;
uint gbuf_pack_occlusion(float blocked) {
    return uint(round(blocked * GBUF_OCCLUSION_MAX)) << 25u;
}

float gbuf_ambient_visibility(uint pixel) {
    return 1.0 - float(gbuf_word(pixel, 2u) >> 25u) / GBUF_OCCLUSION_MAX;
}

uvec4 gbuf_load4(uint pixel) {
    return uvec4(
        gbuf.words[pixel * GBUF_STRIDE],
        gbuf.words[pixel * GBUF_STRIDE + 1u],
        gbuf.words[pixel * GBUF_STRIDE + 2u],
        gbuf.words[pixel * GBUF_STRIDE + 3u]);
}

uint gbuf_object_id(uint pixel) {
    return gbuf.words[pixel * GBUF_STRIDE + 5u];
}

void gbuf_clear_pixel(uint pixel) {
    gbuf.words[pixel * GBUF_STRIDE] = ~0u;
    gbuf.words[pixel * GBUF_STRIDE + 1u] = ~0u;
    gbuf.words[pixel * GBUF_STRIDE + 2u] = ~0u;
    gbuf.words[pixel * GBUF_STRIDE + 3u] = ~0u;
    gbuf.words[pixel * GBUF_STRIDE + 4u] = ~0u;
    gbuf.words[pixel * GBUF_STRIDE + 5u] = 0u;
}

// base, roughness, metallic. Flag bit 0 off forces metallic to 0: the rgb
// slot is already the diffuse albedo (analytic shapes).
const float GBUF_UNORM_BYTE = 255.0;
const float GBUF_UNORM_ROUND = 0.5;
const uint GBUF_FLAG_BASE = 1u;
const uint GBUF_FLAG_PBR = 2u;
const float GBUF_RECESS_RANGE = 1.0 / 3.0;

float gbuf_recess(uint pixel) {
    uint material = gbuf_word(pixel, 4u);
    if (((material >> 24u) & GBUF_FLAG_BASE) != 0u) return 0.0;
    return float((material >> 8u) & 255u) * (GBUF_RECESS_RANGE / GBUF_UNORM_BYTE);
}

void gbuf_material(uint pixel, out vec3 base, out float rough, out float metal) {
    vec4 albedo = unpackUnorm4x8(gbuf.words[pixel * GBUF_STRIDE + 2u]);
    vec4 mr = unpackUnorm4x8(gbuf.words[pixel * GBUF_STRIDE + 4u]);
    base = albedo.rgb;
    rough = mr.r;
    metal = mr.g;
    if ((uint(mr.a * GBUF_UNORM_BYTE + GBUF_UNORM_ROUND) & 1u) == 0u) {
        metal = 0.0;
    }
}

#endif
