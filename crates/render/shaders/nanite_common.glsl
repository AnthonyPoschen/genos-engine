// Shared Nanite GPU structures and helpers (single source of truth across
// cluster_cull, cluster_task, cluster_mesh, cluster_sw_raster, vis_hw,
// vis_classify, and vis_shade). Matches Rust `GpuClusterRecord` (112 bytes).
#ifndef NANITE_COMMON_GLSL
#define NANITE_COMMON_GLSL

const uint NANITE_INVALID_ID = 0xFFFFFFFFu;
const uint NANITE_VOXEL_PRIM_FLAG = 0x80u;

// 112-byte std430 layout (7 x 16-byte aligned).
struct GpuClusterRecord {
    vec4 bounds_center_radius;            // xyz = tight cluster bounds center, w = radius (frustum/Hi-Z)
    vec4 self_group_bounds_center_radius; // xyz = shared group bounds for self_error cut, w = radius
    vec4 parent_bounds_center_radius;     // xyz = parent group bounds, w = parent radius
    vec4 cone_apex_self_error;            // xyz = backface cone apex, w = self_error
    vec4 cone_axis_cutoff;                // xyz = backface cone axis, w = cone_cutoff
    float parent_error;
    uint page_id;
    uint child_group_id;                  // NANITE_INVALID_ID for leaf clusters; indexes group_resident[]
    uint material_id;
    uint vertex_offset;
    uint index_offset;
    uint tri_and_vert_count;              // low 16 = triangle_count, high 16 = vertex_count
    uint asset_and_mip;                   // low 16 = mip_level, high 16 = asset_id / instance_id
};

uint cluster_tri_count(GpuClusterRecord r) {
    return r.tri_and_vert_count & 0xFFFFu;
}

uint cluster_vert_count(GpuClusterRecord r) {
    uint v = r.tri_and_vert_count >> 16u;
    return v == 0u ? 64u : v;
}

// 32-byte std430 per-instance transform (2 x 16-byte aligned).
struct GpuInstanceTransform {
    vec4 pos_scale; // xyz = world position, w = uniform scale
    vec4 rot_quat;  // xyzw = unit quaternion
};

vec3 nanite_quat_rotate(vec4 q, vec3 v) {
    return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}

vec3 nanite_transform_point(GpuInstanceTransform t, vec3 p) {
    return nanite_quat_rotate(t.rot_quat, p * t.pos_scale.w) + t.pos_scale.xyz;
}

vec3 nanite_transform_normal(GpuInstanceTransform t, vec3 n) {
    return normalize(nanite_quat_rotate(t.rot_quat, n));
}

// 64-byte std430 PBR material descriptor matching Genos Engine's material_atlas.glsl.
struct NaniteMaterialDesc {
    vec4 base_color_factor;  // rgb = linear base colour factor, a = alpha cutoff / flags
    vec4 emissive_rm;        // rgb = linear emissive, w = packed roughness (low 8) + metallic (bits 8..15) + flags (bits 16..23)
    vec4 color_atlas_rect;   // xy = origin px, zw = size px (<= 0 means untextured factor)
    vec4 normal_atlas_rect;  // xy = origin px, zw = size px (<= 0 means flat vertex normal)
};

#endif
