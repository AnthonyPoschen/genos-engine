#version 450

// Phase 3: Hardware Visibility Buffer fragment pass.
// Writes packed 32-bit visibility ID ((cluster_slot << 8) | tri_id) alongside
// reversed-Z D32_SFLOAT depth (gl_FragCoord.z with GREATER_OR_EQUAL depth test).

layout(location = 0) flat in uint in_cluster_slot;

layout(location = 0) out uint out_vis_id;

void main() {
    uint tri_id = uint(gl_PrimitiveID) & 0xFFu;
    out_vis_id = (in_cluster_slot << 8u) | tri_id;
}
