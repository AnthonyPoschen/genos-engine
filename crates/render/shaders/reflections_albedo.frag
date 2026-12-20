#version 450
#ifdef MIRROR_VIEW
#extension GL_GOOGLE_include_directive : require
#include "material_atlas.glsl"
const float ATLAS_THRESHOLD = 0.5;
const float DISPLAY_EXPONENT = 1.0 / 2.2;
layout(location = 5) flat in vec4 v_atlas;
layout(location = 7) flat in float v_cutoff;
layout(location = 8) flat in uint v_mat;
#endif
layout(location = 0) in vec3 v_pos;
layout(location = 1) in vec3 v_albedo;
layout(location = 2) in vec3 v_normal;
layout(location = 3) in float v_shade;
layout(location = 4) in vec2 v_uv;
layout(location = 0) out vec4 out_color;

void main() {
    out_color = vec4(v_albedo, 1.0);
#ifdef MIRROR_VIEW
    if (v_uv.x >= 0.0 && v_atlas.z > ATLAS_THRESHOLD && (v_mat & MAT_TERRAIN) == 0u) {
        vec4 texel = material_fetch(v_atlas, v_uv);
        if (texel.a < v_cutoff) discard;
        out_color.rgb *= atlas_mode.color_linear == 0u ? texel.rgb : pow(texel.rgb, vec3(DISPLAY_EXPONENT));
    }
#endif
}
