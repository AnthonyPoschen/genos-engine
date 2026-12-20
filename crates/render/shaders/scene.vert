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
layout(location = 5) flat out vec4 v_atlas;
layout(location = 6) flat out vec4 v_normal_atlas;
layout(location = 7) flat out float v_cutoff;
layout(location = 8) flat out uint v_mat;
// The depth pass (gpu.rs make_depth_pipeline) and the shading pass draw the same
// shapes; both must land on the same depth.
invariant gl_Position;
// Below this determinant the model matrix has no inverse: normals keep mat3(model).
const float SHAPE_SHADE_LIMIT = -0.5;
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
    terrain_morph(item, in_uv, in_joints, in_weights, local_pos, local_normal, local_albedo);
    displace_detail(item, in_uv, local_normal, local_pos);
    deform_vertex(item, in_uv, in_joints, in_weights, local_pos, local_normal, local_albedo);
    // The inverse transpose: a weapon squeezed for a zoomed optic (scope.rs
    // viewmodel_pose) keeps its true normals.
    mat3 linear = mat3(item.model);
    mat3 normal_matrix = abs(determinant(linear)) > SINGULAR_DET ? transpose(inverse(linear)) : linear;
    vec3 spun = normal_matrix * local_normal;
    float len = length(spun);
#ifdef MIRROR_VIEW
    v_pos = mat3(item.model) * local_pos + (item.model[3].xyz - scene.eye.xyz);
    gl_Position = pc.view_proj * vec4(v_pos, 1.0);
#else
    gl_Position = scene_project(pc.view_proj, item.model, local_pos, v_pos);
#endif
    v_albedo = local_albedo * item.color.rgb;
    v_normal = (in_shade <= SHAPE_SHADE_LIMIT || len <= 1e-6) ? spun : spun / len;
    v_shade = in_shade;
    v_uv = in_uv;
    v_atlas = item.atlas;
    v_normal_atlas = item.normal_atlas;
    v_cutoff = item.extra.x;
    v_mat = floatBitsToUint(item.extra.w);
}
