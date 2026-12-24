#version 450
#extension GL_EXT_shader_explicit_arithmetic_types_int64 : require
#extension GL_EXT_shader_atomic_int64 : require

// Phase 3: Hardware Visibility Buffer fragment pass.
// Packs reversed-Z depth (gl_FragCoord.z) and 32-bit visibility ID
// ((cluster_slot << 8) | tri_id) into a single 64-bit word and resolves depth
// via atomicMax into the unified VisibilityBuffer shared with SW micro-triangles
// and Foliage Voxels.

layout(early_fragment_tests) in;

layout(location = 0) flat in uint in_cluster_slot;

layout(push_constant) uniform VisHwPush {
    uint width;
    uint height;
} pc;

layout(std430, binding = 0) buffer VisibilityBuffer {
    uint64_t vis_buffer[];
};

void main() {
    uvec2 px = uvec2(gl_FragCoord.xy);
    if (px.x < pc.width && px.y < pc.height && gl_FragCoord.z > 0.0 && gl_FragCoord.z <= 1.0) {
        uint tri_id = uint(gl_PrimitiveID) & 0x7Fu;
        uint in_vis_id = (in_cluster_slot << 8u) | tri_id;
        uint64_t packed = (uint64_t(floatBitsToUint(gl_FragCoord.z)) << 32ul) | uint64_t(in_vis_id);
        atomicMax(vis_buffer[px.y * pc.width + px.x], packed);
    }
}
