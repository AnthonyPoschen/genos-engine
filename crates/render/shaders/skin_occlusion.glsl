#define SKIN_OCCLUSION
#include "plant_occlusion.glsl"

bool skin_occluded(mat4 projection, vec3 eye, float relativeZ, uvec2 pixels,
                   vec3 center, vec3 extent) {
    mat4 rows=transpose(projection);
    return depth_occluded(rows[0],rows[1],rows[2],rows[3],vec4(center,1.),extent,
                          eye,relativeZ,pixels);
}
