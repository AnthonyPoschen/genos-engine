#version 450
#extension GL_GOOGLE_include_directive : require

// Phase 3: Hardware Visibility Buffer vertex pass.
// Unpacks per-instance transform from vis_slot = gl_InstanceIndex, transforms
// cluster vertices into world space, projects with reversed-Z view-projection,
// and forwards vis_slot to the fragment pass.

#include "nanite_common.glsl"

layout(location = 0) in vec3 in_pos;

layout(location = 0) flat out uint out_cluster_slot;

layout(push_constant) uniform VisHwPush {
    mat4 view_proj;
    uint clusters_per_mesh;
    uint pad0;
    uint pad1;
    uint pad2;
} pc;

layout(std430, binding = 1) readonly buffer InstanceTransforms {
    GpuInstanceTransform instances[];
};

void main() {
    uint vis_slot = uint(gl_InstanceIndex);
    uint cpm = max(pc.clusters_per_mesh, 1u);
    uint inst_idx = vis_slot / cpm;
    vec3 world_pos = nanite_transform_point(instances[inst_idx], in_pos);
    gl_Position = pc.view_proj * vec4(world_pos, 1.0);
    out_cluster_slot = vis_slot;
}
