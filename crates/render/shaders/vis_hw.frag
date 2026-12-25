#version 450
#extension GL_GOOGLE_include_directive : require
#extension GL_EXT_shader_explicit_arithmetic_types_int64 : require
#extension GL_EXT_shader_atomic_int64 : require

// Phase 3 / Production Cutover: Hardware Visibility Buffer fragment pass.
// Packs reversed-Z depth (gl_FragCoord.z) and 32-bit visibility ID
// ((cluster_slot << 8) | tri_id) into a single 64-bit word and resolves depth
// via atomicMax into the unified VisibilityBuffer shared with SW micro-triangles
// and Foliage Voxels, respecting scope-circle masking.

#include "nanite_common.glsl"
#include "nanite_atlas.glsl"

layout(early_fragment_tests) in;

const uint MAT_TERRAIN = 1u << 24u;

layout(location = 0) flat in uint in_cluster_slot;
layout(location = 1) flat in uint in_is_viewmodel;
layout(location = 2) in vec3 in_world_pos;
layout(location = 3) in vec2 in_uv;
layout(location = 4) flat in uint in_mat_id;

layout(push_constant) uniform VisHwFragPush {
    layout(offset = 64) uint width;
    uint height;
    uint pad0;
    uint pad1;
    vec4 circle_mask;
} pc;

layout(std430, binding = 0) buffer VisibilityBuffer {
    uint64_t vis_buffer[];
};

layout(std140, binding = 6) uniform ShadeUniforms {
    mat4 view_proj;
    vec4 cam_pos_and_pad;
    uvec4 viewport_and_bin;
    uvec4 mesh_and_atlas;
    ivec4 atlas_grids;
    vec4 view_forward_and_ortho;
    uvec4 atlas_bases;
    vec4 world_origin_and_pad;
    vec4 scope_portal_a;
    vec4 scope_portal_b;
    vec4 scope_portal_c;
} shade_u;

layout(std430, binding = 8) readonly buffer Materials {
    NaniteMaterialDesc materials[];
};

layout(binding = 9) uniform sampler2D material_color;

void main() {
    if (nanite_scope_reject(gl_FragCoord.xy, pc.circle_mask)) {
        return;
    }
    if (nanite_scope_portal_cuts(
        in_world_pos + shade_u.world_origin_and_pad.xyz,
        in_is_viewmodel,
        pc.circle_mask,
        shade_u.scope_portal_a,
        shade_u.scope_portal_b,
        shade_u.scope_portal_c
    )) {
        return;
    }
    if (shade_u.cam_pos_and_pad.w > 0.0) {
        vec3 from_eye = in_world_pos - shade_u.cam_pos_and_pad.xyz;
        float dist_m = (shade_u.view_forward_and_ortho.w > 0.0)
            ? dot(from_eye, shade_u.view_forward_and_ortho.xyz)
            : length(from_eye);
        if (dist_m > shade_u.cam_pos_and_pad.w) {
            return;
        }
    }
    uvec2 px = uvec2(gl_FragCoord.xy);
    if (px.x < pc.width && px.y < pc.height && gl_FragCoord.z > 0.0 && gl_FragCoord.z <= 1.0) {
        uint tri_id = uint(gl_PrimitiveID) & 0x7Fu;
        uint in_vis_id = (in_cluster_slot << 8u) | tri_id;
        uint64_t packed = (uint64_t(floatBitsToUint(gl_FragCoord.z)) << 32ul) | uint64_t(in_vis_id);
        uint pixel_idx = px.y * pc.width + px.x;
        if (packed <= vis_buffer[pixel_idx]) {
            return;
        }
        uint mat_len = uint(materials.length());
        if (mat_len > 0u) {
            NaniteMaterialDesc mat = materials[min(in_mat_id, mat_len - 1u)];
            if ((mat.extra_flags.x & MAT_TERRAIN) != 0u && !gl_FrontFacing) {
                return;
            }
            if (mat.base_color_factor.a > 0.0 && nanite_alpha_clipped(
                material_color,
                shade_u.atlas_grids.xy,
                shade_u.mesh_and_atlas.z,
                shade_u.atlas_bases.x,
                shade_u.atlas_bases.z,
                mat.color_atlas_rect,
                mat.base_color_factor.a,
                in_uv
            )) {
                return;
            }
        }
        atomicMax(vis_buffer[pixel_idx], packed);
    }
}
