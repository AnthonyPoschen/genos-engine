#version 450

// Phase 3: Hardware Visibility Buffer vertex pass.
// Projects cluster vertices with reversed-Z view-projection and forwards the
// visible cluster slot from gl_InstanceIndex (set via VkDrawIndexedIndirectCommand::first_instance).

layout(location = 0) in vec3 in_pos;

layout(location = 0) flat out uint out_cluster_slot;

layout(push_constant) uniform VisHwPush {
    mat4 view_proj;
} pc;

void main() {
    gl_Position = pc.view_proj * vec4(in_pos, 1.0);
    out_cluster_slot = uint(gl_InstanceIndex);
}
