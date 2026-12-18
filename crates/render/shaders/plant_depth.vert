#version 450
#extension GL_GOOGLE_include_directive : require
#include "instance_ssbo.glsl"
#include "scene_projection.glsl"
#include "skin_dqs.glsl"
#include "strands.glsl"

layout(location = 0) in vec3 in_pos;
layout(push_constant) uniform Push { mat4 view_proj; } pc;
layout(std430, set = 0, binding = 3) readonly buffer Instances { Instance items[]; } instances;
invariant gl_Position;

// Opaque instances need only position in the depth pass. Share the actual
// deformation and projection with the equal-depth G-buffer pass.
void main() {
    Instance item = instances.items[uint(gl_InstanceIndex) >> 16u];
    item.ids.w |= 0x80000000u;
    vec3 pos = in_pos, normal = vec3(0), albedo = vec3(0), world;
    deform_vertex(item, vec2(0), uvec4(0), vec4(0), pos, normal, albedo);
    gl_Position = scene_project(pc.view_proj, item.model, pos, world);
}
