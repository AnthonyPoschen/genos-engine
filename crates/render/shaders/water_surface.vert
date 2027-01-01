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

// Collapse alternate edge vertices to join the next coarser ring.
vec2 coast_corner(int index) {
    vec4 tile = water.tiles[index/64];
    ivec2 corner = ivec2(index%8,(index/8)%8)+ivec2(in_pos.xz);
    int mask = int(tile.w);
    if ((corner.x==0 && (mask&1)!=0) || (corner.x==8 && (mask&2)!=0)) corner.y &= ~1;
    if ((corner.y==0 && (mask&4)!=0) || (corner.y==8 && (mask&8)!=0)) corner.x &= ~1;
    return tile.xy + tile.z*vec2(corner);
}

// Match Seabed::shoal on the physics surface. Only the lip folds over it.
OceanSample shore_wave(inout vec2 xz) {
    OceanSample wave = OceanSample(0.,vec3(0.,1.,0.),vec2(0.),0.);
    if (water.beach.z <= 0.0 || water.grid.z == 0.0) return ocean_sample(xz, int(water.grid.z), water.sea.y, water.grid.w);
    vec2 q = (xz-water.beach.xy)/water.beach.z;
    vec2 d = abs(q-32.0);
    float edge = max(d.x,d.y);
    if (edge >= 30.0) return ocean_sample(xz, int(water.grid.z), water.sea.y, water.grid.w);
    int i = int(q.x)+65*int(q.y);
    vec2 f = fract(q);
    vec2 dh = vec2(water.bed[i+1],water.bed[i+65])-water.bed[i];
    float twist = water.bed[i+66]-water.bed[i]-dh.x-dh.y;
    float bed = water.bed[i]+dot(dh,f)+twist*f.x*f.y;
    float depth = water.beach.w-bed;
    vec2 slope = (dh+twist*f.yx)/water.beach.z;
    float weight = (1.-smoothstep(1.,4.,depth))*(1.-smoothstep(21.,30.,edge))*smoothstep(0.002,0.012,length(slope));
    if (weight <= 0.) return ocean_sample(xz, int(water.grid.z), water.sea.y, water.grid.w);
    if (weight < 1.) wave = ocean_sample(xz, int(water.grid.z), water.sea.y, water.grid.w);
    vec2 p = water.eye.xz+xz;
    vec2 dir = normalize(slope);
    // Match the phase slowdown and shallow run-up in Seabed::shoal.
    float travel = clamp((depth-0.42)/0.44,0.,1.);
    float phaseBed = bed-max(0.42-depth,0.)-0.22*(1.-travel)*(1.-travel);
    float phase = phaseBed*10.+0.55*sin(dot(p,vec2(0.081,0.046)))+0.33*sin(dot(p,vec2(-0.025,0.143)))-water.surface.x*1.32;
    float s = sin(phase);
    float scale = min(water.sea.w,0.65)*(0.28+0.72*smoothstep(0.42,1.04,depth));
    float height = scale*(s-0.29*sin(2.*phase+0.8));
    float derivative = scale*(cos(phase)-0.58*cos(2.*phase+0.8));
    wave.height = mix(wave.height,height,weight);
    wave.normal = normalize(mix(wave.normal,vec3(-10.*slope.x*travel*derivative,1.,-10.*slope.y*travel*derivative),weight));
    wave.velocity = mix(wave.velocity,dir*(scale*s*1.6),weight);
    // One cross section follows the depth contour. A varying break depth
    // lets the lip tip progressively along a crest instead of all at once.
    float along = sin(dot(p,vec2(0.048,-0.093)))+0.5*sin(dot(p,vec2(0.157,0.061)));
    float age = 1.05 + 0.23*along - depth;
    float tip = smoothstep(-0.55,0.12,age);
    float spill = max(1.-travel,smoothstep(0.05,0.82,age));
    float crest = smoothstep(0.48,1.08,height/max(scale,0.001));
    float lip = weight * scale * tip * (1.-spill) * crest;
    float front = smoothstep(0.,0.66,-cos(phase));
    xz += dir * lip * (0.9+0.85*front);
    wave.height -= lip * front * (0.18+0.66*spill);
    float trail = smoothstep(-0.65,0.75,cos(phase-0.2));
    float foam = max(crest*tip,spill*(0.65*trail+0.24*crest));
    wave.compression = mix(wave.compression,0.14*crest*tip,weight);
    v_river.y = weight*foam;
    return wave;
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
        vec2 xz;
        if (water.beach.z > 0.) {
            xz = coast_corner(index);
        } else {
            ivec2 corner = ivec2(index%columns,index/columns)+ivec2(in_pos.xz);
            xz = vec2(water.axes[corner.x].x,water.axes[corner.y].y);
        }
        float range = length(vec3(xz,water.sea.x));
        OceanSample wave = OceanSample(0.,vec3(0.,1.,0.),vec2(0.),0.);
        if (range < 280. || water.beach.z <= 0.) {
            wave = shore_wave(xz);
            if (water.beach.z > 0.) wave.height *= 1.-smoothstep(130.,280.,range);
        }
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
