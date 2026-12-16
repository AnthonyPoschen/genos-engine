#include "scene_data.glsl"

vec4 scene_project(mat4 vp, mat4 model, vec3 local, out vec3 position) {
    // The overlay shares scene.vert and supplies a pixel matrix.
    bool perspective = any(notEqual(vec3(vp[0].w, vp[1].w, vp[2].w), vec3(0)));
    if (perspective && scene.relative_z != 0.0) {
        position = mat3(model) * local + (model[3].xyz - scene.eye.xyz);
        vec4 clip = vp * vec4(position, 0.0);
        clip.z += scene.relative_z;
        return clip;
    }
    vec4 world = model * vec4(local, 1.0);
    position = world.xyz;
    return vp * world;
}
