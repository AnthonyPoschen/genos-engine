// Shared Nanite GPU structures and helpers (single source of truth across
// cluster_cull, cluster_task, cluster_mesh, cluster_sw_raster, vis_hw,
// vis_classify, and vis_shade). Matches Rust `GpuClusterRecord` (112 bytes),
// `GpuInstanceTransform` (80 bytes), `ClusterVertex` (48 bytes), and
// `NaniteMaterialDesc` (96 bytes).
#ifndef NANITE_COMMON_GLSL
#define NANITE_COMMON_GLSL

#include "curvature.glsl"

// Stay in the frame's rebased space. A scope or monitor can use another eye.
vec3 nanite_projected_point(vec3 p, vec3 eye, float relative_z, float ortho) {
    if (relative_z != 0.0 && ortho <= 0.0) {
        p.y -= curve_drop(p.xz - eye.xz);
    }
    return p;
}

const uint NANITE_INVALID_ID = 0xFFFFFFFFu;
const uint NANITE_SW_DEPTH_ONLY = 1u << 31u;
const uint NANITE_VOXEL_PRIM_FLAG = 0x80u;
const uint NANITE_INST_FLAG_TWO_SIDED = 1u;
const uint NANITE_INST_FLAG_WIND_MAT4 = 2u;
const uint NANITE_INST_FLAG_SKIN_DQS = 4u;
const uint NANITE_INST_FLAG_SKIN_CORRECTIVE = 8u;
const uint NANITE_INST_FLAG_STAT_TRACKED = 16u;
const uint NANITE_INST_FLAG_VIEWMODEL = 32u;
const uint NANITE_INST_FLAG_TERRAIN_BOUNDS = 64u;
const uint NANITE_INST_FLAG_WIND_BOUNDS = 128u; // meta.zw = rotation and midpoint shift bounds
const uint NANITE_INST_FLAG_LOD_SCALE = 256u; // rigid instances use col0.w as a scale
const uint NANITE_INST_FLAG_IMPOSTOR = 512u; // meta.zw = tile word offset and view + width
const uint NANITE_MAT_TERRAIN = 1u << 24u;
const float NANITE_SCOPE_PORTAL_EPS = 1.0e-5;

const float NANITE_SKIN_WEIGHT_EPS = 1e-6;
const float NANITE_SKIN_NORM_EPS = 1e-12;
const float NANITE_SKIN_DOUBLE = 2.0;

struct NaniteBoneDq {
    vec4 real;
    vec4 dual;
};

struct NaniteSkinTransform {
    vec4 rotation;
    vec4 translation;
};

void nanite_apply_skin_transform(NaniteSkinTransform skin, inout vec3 pos, inout vec3 norm) {
    vec4 qr = skin.rotation;
    pos = pos + NANITE_SKIN_DOUBLE * cross(qr.xyz, cross(qr.xyz, pos) + qr.w * pos) + skin.translation.xyz;
    norm = norm + NANITE_SKIN_DOUBLE * cross(qr.xyz, cross(qr.xyz, norm) + qr.w * norm);
}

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

// 80-byte std430 full-affine per-instance transform (5 x vec4).
struct GpuInstanceTransform {
    vec4 col0;  // xyz = basis X column, w = uintBitsToFloat(skin_base) or rigid LOD scale
    vec4 col1;  // xyz = basis Y column, w = uintBitsToFloat(skin_count_and_flags) (low 16 = skin_count, high 16 = flags: bit 0 = two_sided)
    vec4 col2;  // xyz = basis Z column, w = uintBitsToFloat(object_id) (NANITE_INVALID_ID means fallback inst_idx + 1u)
    vec4 col3;  // xyz = world translation, w = conservative max axis scale (> 0)
    uvec4 meta; // x = material_base, y = material_max_local, z = dyn_sphere_base (NANITE_INVALID_ID = none), w = skin_cluster_base
};

uint nanite_resolve_material_id(GpuInstanceTransform t, GpuClusterRecord r) {
    return t.meta.x + min(r.material_id, t.meta.y);
}

float nanite_inst_scale(GpuInstanceTransform t) {
    return max(abs(t.col3.w), 1e-4);
}

uint nanite_inst_object_id(GpuInstanceTransform t, uint inst_idx) {
    uint oid = floatBitsToUint(t.col2.w);
    return (oid == NANITE_INVALID_ID) ? (inst_idx + 1u) : oid;
}

uint nanite_inst_skin_base(GpuInstanceTransform t) {
    return (floatBitsToUint(t.col1.w) & (NANITE_INST_FLAG_LOD_SCALE << 16u)) == 0u ? floatBitsToUint(t.col0.w) : 0u;
}

uint nanite_inst_skin_count(GpuInstanceTransform t) {
    return floatBitsToUint(t.col1.w) & 0xFFFFu;
}

uint nanite_inst_flags(GpuInstanceTransform t) {
    return floatBitsToUint(t.col1.w) >> 16u;
}

vec3 nanite_transform_point(GpuInstanceTransform t, vec3 p) {
    return t.col0.xyz * p.x + t.col1.xyz * p.y + t.col2.xyz * p.z + t.col3.xyz;
}

vec3 nanite_transform_normal(GpuInstanceTransform t, vec3 n) {
    vec3 c0 = cross(t.col1.xyz, t.col2.xyz);
    vec3 c1 = cross(t.col2.xyz, t.col0.xyz);
    vec3 c2 = cross(t.col0.xyz, t.col1.xyz);
    float det = dot(t.col0.xyz, c0);
    vec3 wn = c0 * n.x + c1 * n.y + c2 * n.z;
    if (det < 0.0) {
        wn = -wn;
    }
    float len2 = dot(wn, wn);
    return (len2 > 1e-20) ? (wn * inversesqrt(len2)) : vec3(0.0, 1.0, 0.0);
}

// 48-byte std430 cluster vertex (3 x 16-byte aligned).
struct ClusterVertex {
    vec4 pos_u;       // xyz = local position, w = uv.x
    vec4 normal_v;    // xyz = local normal,   w = uv.y
    uvec4 color_skin; // x = packed RGBA8 vertex color (0xFFFFFFFFu = white), y = joints01, z = joints23, w = packed RGBA8 bone weights
};

vec3 nanite_vertex_color(ClusterVertex v) {
    return unpackUnorm4x8(v.color_skin.x).rgb;
}

void nanite_apply_terrain_morph(
    ClusterVertex v,
    float blend,
    inout vec3 local_pos,
    inout vec3 local_nrm,
    inout vec3 albedo
) {
    const float normal_scale_u16 = 2.0 / 65535.0;
    float coarse_y = v.normal_v.w;
    // Keep equal border heights bit-exact even across independent blends.
    local_pos.y = (blend == 1.0) ? coarse_y : fma(coarse_y - local_pos.y, blend, local_pos.y);
    uint nx = v.color_skin.y & 0xFFFFu;
    uint ny = v.color_skin.y >> 16u;
    uint nz = v.color_skin.z & 0xFFFFu;
    vec3 coarse_nrm = vec3(float(nx), float(ny), float(nz)) * normal_scale_u16 - 1.0;
    local_nrm = mix(local_nrm, coarse_nrm, blend);
    vec3 coarse_albedo = unpackUnorm4x8(v.color_skin.w).rgb;
    albedo = mix(albedo, coarse_albedo, blend);
}

#ifdef NANITE_WIND_BINDING
layout(std430, binding = NANITE_WIND_BINDING) readonly buffer BoneMatrices {
    mat4 bone_matrices[];
};

bool nanite_generated_plant(uint flags) {
    const uint plant = NANITE_INST_FLAG_WIND_BOUNDS | NANITE_INST_FLAG_WIND_MAT4;
    return (flags & (plant | NANITE_INST_FLAG_SKIN_DQS)) == plant;
}

mat4 nanite_blend_wind_bones(GpuInstanceTransform inst, uvec4 color_skin) {
    uint base = nanite_inst_skin_base(inst);
    uint count = nanite_inst_skin_count(inst);
    uint capacity = uint(bone_matrices.length());
    if (count == 0u || base >= capacity) return mat4(1.0);
    uint last_joint = min(count, capacity - base) - 1u;
    uint j0 = min(color_skin.y & 0xffffu, last_joint);
    uint j1 = min(color_skin.y >> 16u, last_joint);
    vec2 w = unpackUnorm4x8(color_skin.w).xy;
    float total = w.x + w.y;
    if (total == 0.0) return mat4(1.0);
    mat4 lower = bone_matrices[base + j0];
    if (w.y == 0.0) return lower;
    mat4 upper = bone_matrices[base + j1];
    return (w.x / total) * lower + (w.y / total) * upper;
}

// Generated plants have only uniform scale and yaw. Bend in world axes
// around the root, before adding its (potentially large) translation.
void nanite_transform_plant(
    GpuInstanceTransform inst,
    uvec4 color_skin,
    inout vec3 pos,
    inout vec3 nrm
) {
    mat2 yaw_scale = mat2(inst.col0.xz, inst.col2.xz);
    float height = inst.col1.y;
    pos.xz = yaw_scale * pos.xz;
    pos.y *= height;
    nrm.xz = yaw_scale * nrm.xz;
    nrm.y *= height;
    uint segment = color_skin.y & 0xffffu;
    uint weight = (color_skin.w >> 8u) & 255u;
    uint count = nanite_inst_skin_count(inst);
    if (count > 1u && (segment | weight) != 0u) {
        // append_wind_blends groups three 256-entry segments per phase.
        // A half-step can round both weights up. Preserve that exact ratio.
        mat4 m;
        uint base = nanite_inst_skin_base(inst);
        uint index = 64u + (((base >> 2u) * 3u + segment) << 8u) + weight;
        bool chain = count == 4u && (base & ~60u) == 0u;
        bool packed = (color_skin.w & 255u) + weight == 255u && segment < 3u;
        bool stored = index < uint(bone_matrices.length());
        if (chain && packed && stored) {
            m = bone_matrices[index];
        } else {
            m = nanite_blend_wind_bones(inst, color_skin);
        }
        pos = (m * vec4(pos, height)).xyz;
        nrm = mat3(m) * nrm;
    }
    pos += inst.col3.xyz;
    float len2 = dot(nrm, nrm);
    nrm = len2 > 1e-20 ? nrm * inversesqrt(len2) : vec3(0.0, 1.0, 0.0);
}

void nanite_apply_wind_mat4_blend(
    GpuInstanceTransform inst,
    inout vec3 pos,
    inout vec3 nrm,
    uvec4 color_skin
) {
    if ((color_skin.w & 0xffffu) == 0u) return;
    mat4 m = nanite_blend_wind_bones(inst, color_skin);
    // Bone rotations follow world wind even when clumps have different yaw.
    vec2 cs = normalize(inst.col0.xz);
    mat2 yaw = mat2(cs, vec2(-cs.y, cs.x));
    pos.xz = yaw * pos.xz;
    nrm.xz = yaw * nrm.xz;
    pos = (m * vec4(pos, 1.0)).xyz;
    vec3 wn = mat3(m) * nrm;
    pos.xz = transpose(yaw) * pos.xz;
    wn.xz = transpose(yaw) * wn.xz;
    float len2 = dot(wn, wn);
    nrm = (len2 > 1e-20) ? (wn * inversesqrt(len2)) : nrm;
}
#endif

bool nanite_scope_reject(vec2 px_center, vec4 circle_mask) {
    if (circle_mask.w == 0.0) {
        return false;
    }
    vec2 d = px_center - circle_mask.xy;
    float d2 = dot(d, d);
    if (circle_mask.w > 0.0) {
        return d2 < circle_mask.z;
    }
    return d2 > circle_mask.z;
}

bool nanite_scope_portal_cuts(
    vec3 world_abs,
    uint is_viewmodel,
    vec4 circle_mask,
    vec4 portal_a,
    vec4 portal_b,
    vec4 portal_c
) {
    if (is_viewmodel == 0u || circle_mask.w != 0.0 || !(portal_a.w > 0.0)) {
        return false;
    }
    vec3 centre = portal_a.xyz;
    vec3 axis = portal_b.xyz;
    vec3 eye = portal_c.xyz;
    float depth = dot(world_abs - centre, axis);
    if (depth < portal_b.w || depth > portal_c.w) {
        return false;
    }
    float to_lens = dot(centre - eye, axis);
    float to_point = dot(world_abs - eye, axis);
    if (to_point <= NANITE_SCOPE_PORTAL_EPS) {
        return false;
    }
    vec3 crossing = eye + (world_abs - eye) * (to_lens / to_point);
    return length(crossing - centre) < portal_a.w;
}

// 96-byte std430 PBR material descriptor matching Genos Engine's material_atlas.glsl.
struct NaniteMaterialDesc {
    vec4 base_color_factor;    // rgb = linear base colour factor, a = alpha cutoff (> 0 = masked)
    vec4 emissive_rm;          // rgb = linear emissive, w = packed roughness/metallic/flags
    vec4 color_atlas_rect;     // xy = origin px, zw = size px (<= 0 means untextured factor)
    vec4 normal_atlas_rect;    // xy = origin px, zw = size px (<= 0 means flat vertex normal)
    vec4 occlusion_atlas_rect; // xy = occlusion atlas origin px, zw = size px (<= 0 means no AO map)
    uvec4 extra_flags;         // x = world material_flags, y = plant detail and lighting bits
};

#endif
