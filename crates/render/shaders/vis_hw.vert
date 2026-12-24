#version 450
#extension GL_GOOGLE_include_directive : require

// Phase 3 / Production Cutover: Hardware Visibility Buffer vertex pass.
// Unpacks per-instance transform via VisibleClusters[gl_InstanceIndex], transforms
// cluster vertices into world space, projects with reversed-Z view-projection,
// and forwards vis_slot to the fragment pass.

#include "nanite_common.glsl"

layout(location = 0) in vec3 in_pos;

layout(location = 0) flat out uint out_cluster_slot;

layout(push_constant) uniform VisHwPush {
    mat4 view_proj;
} pc;

layout(std430, binding = 1) readonly buffer InstanceTransforms {
    GpuInstanceTransform instances[];
};

layout(std430, binding = 2) readonly buffer VisibleClusters {
    uvec2 visible_clusters[];
};

void main() {
    uint vis_slot = uint(gl_InstanceIndex);
    uint inst_idx = visible_clusters[vis_slot].x;
    vec3 world_pos = nanite_transform_point(instances[inst_idx], in_pos);
    gl_Position = pc.view_proj * vec4(world_pos, 1.0);
    out_cluster_slot = vis_slot;
}
