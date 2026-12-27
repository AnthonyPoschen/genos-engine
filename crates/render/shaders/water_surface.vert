#version 450
#extension GL_GOOGLE_include_directive : require
#include "water_data.glsl"
#include "curvature.glsl"
#include "ocean_motion.glsl"

layout(location = 0) in vec3 in_pos;
layout(location = 1) in vec3 in_albedo;
layout(location = 2) in vec3 in_normal;
layout(location = 3) in float in_shade;
layout(location = 4) in vec2 in_uv;
layout(location = 6) in vec4 in_weights;
layout(location = 5) flat out vec4 v_appearance;
layout(location = 6) out vec2 v_river;
layout(location = 7) flat out int v_zoom;
layout(location = 0) out vec3 v_pos;
layout(location = 1) out vec3 v_albedo;
layout(location = 2) out vec3 v_normal;
layout(location = 3) out float v_shade;
layout(location = 4) out vec2 v_uv;
layout(push_constant) uniform Push {
    mat4 view_proj;
} pc;

OceanWave ocean_wave(int i) {
    return OceanWave(water.wave_data[2*i], water.wave_data[2*i+1]);
}

void main() {
    int columns = int(water.grid.x);
    int cells = in_shade < 0.0 ? max(1, columns * int(water.grid.y)) : 1;
    v_zoom = int(gl_InstanceIndex >= cells);
    v_shade = in_shade;
    v_river = vec2(in_weights.w, in_weights.w * in_uv.x);
    v_appearance = vec4(in_weights.rgb, in_uv.y);
    // The underwater triangle and legacy planar reflectors share the pass.
    if (columns == 0 || in_shade >= 0.0) {
        v_pos = in_pos;
        v_albedo = in_albedo;
        v_normal = in_normal;
        v_uv = in_uv;
    } else {
        int index = gl_InstanceIndex - v_zoom * cells;
        ivec2 cell = ivec2(index % columns, index / columns);
        ivec2 corner = cell + ivec2(in_pos.xz);
        vec2 xz = vec2(water.axes[corner.x].x, water.axes[corner.y].y);
        OceanSample wave = ocean_sample(xz, int(water.grid.z), water.sea.y, water.grid.w);
        v_pos = vec3(xz.x, water.sea.x + wave.height, xz.y);
        v_normal = wave.normal;
        v_albedo = vec3(wave.velocity, water.sea.y + wave.height);
        v_uv = vec2(wave.compression, in_uv.y);
    }
    // Sample waves, banks and flow in map coordinates before projecting.
    // The lens triangle and legacy reflector quads are not relative surfaces.
    if (in_shade < 0.0 && water.sun.w > 0.0) {
        v_pos = curve_relative(v_pos);
    }
    gl_Position = pc.view_proj * vec4(v_pos, 1.0);
    if (v_zoom != 0) {
        gl_Position.xy = gl_Position.xy * water.scope_mask.w + water.scope_offset.xy * gl_Position.w;
    }
}
