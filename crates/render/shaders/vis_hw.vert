#version 450
#extension GL_GOOGLE_include_directive : require

// Phase 3 / Production Cutover: Hardware Visibility Buffer vertex pass.
// Unpacks per-instance transform via VisibleClusters[gl_InstanceIndex], transforms
// cluster vertices into world space, projects with reversed-Z view-projection,
// and forwards vis_slot to the fragment pass.

#define NANITE_WIND_BINDING 3
#include "nanite_common.glsl"

layout(location = 0) in vec4 in_pos_u;
layout(location = 1) in uvec4 in_color_skin;
layout(location = 2) in float in_uv_v;

layout(location = 0) flat out uint out_cluster_slot;
layout(location = 1) flat out uint out_is_viewmodel;
layout(location = 2) out vec3 out_world_pos;
layout(location = 3) out vec2 out_uv;
layout(location = 4) flat out uint out_mat_id;

layout(push_constant) uniform VisHwPush {
    mat4 view_proj;
} pc;

layout(std430, binding = 1) readonly buffer InstanceTransforms {
    GpuInstanceTransform instances[];
};

layout(std430, binding = 2) readonly buffer VisibleClusters {
    uvec2 visible_clusters[];
};

layout(std430, binding = 4) readonly buffer SkinBones {
    NaniteBoneDq items[];
} nanite_skin_bones;

layout(std430, binding = 5) readonly buffer SkinTransforms {
    NaniteSkinTransform items[];
} nanite_skin_transforms;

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

layout(std430, binding = 7) readonly buffer Clusters {
    GpuClusterRecord clusters[];
};

layout(std430, binding = 8) readonly buffer Materials {
    NaniteMaterialDesc materials[];
};

#include "nanite_skin_dqs.glsl"

void main() {
    uint vis_slot = uint(gl_InstanceIndex);
    uvec2 vc = visible_clusters[vis_slot];
    uint inst_idx = vc.x;
    uint cluster_idx = vc.y;
    GpuInstanceTransform inst = instances[inst_idx];
    uint mat_id = nanite_resolve_material_id(inst, clusters[cluster_idx]);
    vec3 world_pos = in_pos_u.xyz;
    uint flags = nanite_inst_flags(inst);
    vec3 dummy_nrm = vec3(0.0, 1.0, 0.0);
    if (nanite_generated_plant(flags)) {
        nanite_transform_plant(inst, in_color_skin, world_pos, dummy_nrm);
    } else {
        if ((flags & NANITE_INST_FLAG_SKIN_DQS) != 0u) {
            nanite_apply_dqs_skin(inst, in_color_skin, world_pos, dummy_nrm);
        } else if ((flags & NANITE_INST_FLAG_WIND_MAT4) != 0u && nanite_inst_skin_count(inst) > 0u) {
            nanite_apply_wind_mat4_blend(inst, world_pos, dummy_nrm, in_color_skin);
        } else {
            uint mat_len = uint(materials.length());
            if (mat_len > 0u) {
                NaniteMaterialDesc mat = materials[min(mat_id, mat_len - 1u)];
                if ((mat.extra_flags.x & NANITE_MAT_TERRAIN) != 0u) {
                    float blend = -mat.normal_atlas_rect.w;
                    if (blend > 0.0) {
                        world_pos.y = (blend == 1.0) ? in_uv_v : fma(in_uv_v - world_pos.y, blend, world_pos.y);
                    }
                }
            }
        }
        world_pos = nanite_transform_point(inst, world_pos);
    }
    world_pos = nanite_projected_point(world_pos, shade_u.cam_pos_and_pad.xyz,
        shade_u.world_origin_and_pad.w, shade_u.view_forward_and_ortho.w);
    gl_Position = pc.view_proj * vec4(world_pos, 1.0);
    out_cluster_slot = vis_slot;
    out_is_viewmodel = ((flags & NANITE_INST_FLAG_VIEWMODEL) != 0u) ? 1u : 0u;
    out_world_pos = world_pos;
    out_uv = vec2(in_pos_u.w, in_uv_v);
    out_mat_id = mat_id;
}
