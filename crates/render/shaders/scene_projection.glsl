#include "curvature.glsl"
#include "scene_data.glsl"

vec4 scene_project(mat4 vp, mat4 model, vec3 local, out vec3 position) {
    // A monitor projection uses its own origin and near plane. Keep the
    // interpolated position in the same space as the regular world pass.
    if (isinf(vp[3].w)) {
        vec3 offset = mat3(model) * local;
        position = offset + (model[3].xyz - (scene.relative_z != 0. ? scene.eye.xyz : vec3(0)));
        vec3 ray = offset + (model[3].xyz - scene.monitor_eye.xyz);
        if (scene.relative_z != 0.) ray = curve_relative(ray);
        return vp[0]*ray.x + vp[1]*ray.y + vp[2]*ray.z + vec4(0.,0.,vp[3].z,0.);
    }
    // The overlay shares scene.vert and supplies a pixel matrix.
    bool perspective = any(notEqual(vec3(vp[0].w, vp[1].w, vp[2].w), vec3(0)));
    if (perspective && scene.relative_z != 0.0) {
        position = mat3(model) * local + (model[3].xyz - scene.eye.xyz);
        vec4 clip = vp * vec4(curve_relative(position), 0.0);
        clip.z += scene.relative_z;
        return clip;
    }
    vec4 world = model * vec4(local, 1.0);
    position = world.xyz;
    return vp * world;
}
