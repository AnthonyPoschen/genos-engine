#version 450
#extension GL_GOOGLE_include_directive : require
#include "instance_ssbo.glsl"
#include "scene_projection.glsl"
#include "skin_dqs.glsl"
#include "strands.glsl"
#include "terrain_morph.glsl"
#define HEIGHT_VERTEX
#include "material_atlas.glsl"
#include "detail_height.glsl"
// GI G-buffer vertices (lighting_gpu.rs): scene.vert's positions, colour and normal,
// computed the same way so the depth prepass's depth holds, plus the instance's
// emitted light (instance colour w, shared-exponent RGB bits; 0 for none).
layout(location = 0) in vec3 in_pos;
layout(location = 1) in vec3 in_albedo;
layout(location = 2) in vec3 in_normal;
layout(location = 3) in float in_shade;
layout(location = 4) in vec2 in_uv;
layout(location = 5) in uvec4 in_joints;
layout(location = 6) in vec4 in_weights;
layout(location = 0) out vec3 v_pos;
layout(location = 1) out vec3 v_albedo;
layout(location = 2) out vec3 v_normal;
layout(location = 3) out float v_shade;
layout(location = 4) out vec2 v_uv;
layout(location = 5) flat out uint v_emit;
layout(location = 6) flat out vec4 v_atlas;
layout(location = 7) flat out vec4 v_normal_atlas;
layout(location = 8) flat out float v_cutoff;
layout(location = 9) flat out float v_rough;
layout(location = 10) flat out float v_metal;
layout(location = 11) flat out uint v_mat;
layout(location = 12) flat out uint v_object_id;
layout(location = 13) flat out uint v_grass_cover;
layout(location = 14) out vec2 v_occlusion_uv;
layout(location = 15) flat out vec4 v_occlusion_rect;
layout(location = 16) out vec3 v_displacement;
invariant gl_Position;
// Below this determinant the model matrix has no inverse: normals keep mat3(model).
const float SINGULAR_DET = 1.0e-12;
layout(push_constant) uniform Push {
    mat4 view_proj;
} pc;
layout(std430, set = 0, binding = 3) readonly buffer Instances {
    Instance items[];
} instances;
void main() {
    Instance item = instances.items[raster_instance(uint(gl_InstanceIndex))];
    vec3 local_pos = in_pos;
    vec3 local_normal = in_normal;
    vec3 local_albedo = in_albedo;
#ifdef PLANT_DRAW
    item.ids.w |= 0x80000000u;
    v_displacement = vec3(0);
    deform_vertex(item, in_uv, in_joints, in_weights, local_pos, local_normal, local_albedo);
    vec3 spun = local_normal;
#else
    terrain_morph(item, in_uv, in_joints, in_weights, local_pos, local_normal, local_albedo);
    vec3 base_pos = local_pos;
    displace_detail(item, in_uv, local_normal, local_pos);
    v_displacement = mat3(item.model) * (local_pos - base_pos);
    deform_vertex(item, in_uv, in_joints, in_weights, local_pos, local_normal, local_albedo);
    // The inverse transpose: a weapon squeezed for a zoomed optic (scope.rs
    // viewmodel_pose) keeps its true normals.
    mat3 linear = mat3(item.model);
    mat3 normal_matrix = abs(determinant(linear)) > SINGULAR_DET ? transpose(inverse(linear)) : linear;
    vec3 spun = normal_matrix * local_normal;
#endif
    float len = length(spun);
    gl_Position = scene_project(pc.view_proj, item.model, local_pos, v_pos);
    v_albedo = local_albedo * item.color.rgb;
    v_normal = len > 1e-6 ? spun / len : spun;
    v_shade = in_shade;
    v_uv = in_uv;
    v_emit = floatBitsToUint(item.color.w);
    v_atlas = item.atlas;
    v_normal_atlas = item.normal_atlas;
    v_cutoff = item.extra.x;
    // extra.y 0 is an unset record (identity instance). Negative is roughness 0.
    float rough = item.extra.y;
    if (rough == 0.0) {
        rough = 1.0;
    } else if (rough < 0.0) {
        rough = 0.0;
    }
    v_rough = rough;
    v_metal = item.extra.z;
    v_mat = floatBitsToUint(item.extra.w);
    const uint MAT_OCCLUSION = 1u << 26u;
    v_occlusion_rect = vec4(0.0);
    v_occlusion_uv = vec2(0.0);
    if ((v_mat & MAT_OCCLUSION) != 0u) {
        v_occlusion_rect = vec4(in_joints);
        v_occlusion_uv = uintBitsToFloat(uvec2(packUnorm2x16(in_weights.xy), packUnorm2x16(in_weights.zw)));
    }
    v_grass_cover = item.ids.w == 0u ? item.ids.z : 0u;
    // Object id 0 = not a mover (compose uses world cells). A non-zero id must
    // match MoverCache (occluder index + 1). Never fall back to instance index:
    // that collided with mover keys and painted static geometry from the pool.
    // GIBS §1.5: skinned meshes attach to the top-weight bone id when set.
    v_object_id = item.ids.y != 0u ? item.ids.y : item.ids.x;
}
