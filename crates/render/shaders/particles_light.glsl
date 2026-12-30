#include "particle_field.glsl"
#include "media.glsl"
#include "froxel_common.glsl"
layout(local_size_x=8, local_size_y=4) in;
struct Compact {
    vec4 sphere;
    vec4 motion;
    vec4 color;
};
layout(std430, set=1, binding=0) readonly buffer Effects { Compact fx[]; };
layout(std430, set=1, binding=1) writeonly buffer VolumeLight { vec4 radiance[]; };

vec3 bounce_at(vec3 p, vec3 n) {
#ifdef PARTICLE_CONE
    cone_check_walls = scene.occ_count != 0u;
    cone_horizon_on = false;
    cone_most_level = CONE_COARSEST;
    cone_refine_depth = 1;
    float covered = 0.;
    vec3 light = vec3(0.);
    cone_march(p,n,1.,0.,64.,covered,light);
    if (cone_sky_on()) light += scene.sky.rgb*(1.-covered);
    return light * 3.14159265;
#else
    if (!lighting_gi_on() || pc.volume.y == 0u) return vec3(0);
    return max(lighting_sh_compose_lattice(p,n,false).rgb,vec3(0));
#endif
}

#include "froxel_compose.glsl"

vec3 foreground(vec3 value, vec3 offset) {
    if (scene.pad0 == 0u) return value;
    float z = dot(offset,fog.forward.xyz);
    if (z <= 0.) return value;
    vec2 ndc = vec2(dot(offset,fog.right.xyz)/fog.forward.w,
                    -dot(offset,fog.up.xyz)/fog.right.w)/z;
    return froxel_lookup(value, ndc * .5 + .5, length(offset));
}

// At Low, the eight corners of one card share diffuse bounce. Each
// of six lanes traces one direction. Direct shadows stay per corner.
shared vec3 incident[4][6];

void main() {
    uint id = gl_GlobalInvocationID.y + gl_GlobalInvocationID.z*gl_NumWorkGroups.y*4u;
    uint i = gl_LocalInvocationID.x;
    uint row = gl_LocalInvocationID.y;
    uint quality = pc.volume.w >> 4u;
    Compact item = fx[min(id, pc.volume.x - 1u)];
    bool valid = id < pc.volume.x && item.sphere.w > 0.;
    mat3 basis = mat3(scene.view_right.xyz, scene.view_up.xyz, scene.view_forward.xyz);
    if (pc.volume.z != 0u && quality == 0u) {
        if (valid && i < 6u) {
            vec3 n = vec3(0.);
            n[i/2u] = (i & 1u) == 0u ? 1. : -1.;
            incident[row][i] = bounce_at(scene.eye.xyz + basis*item.sphere.xyz,n);
        }
        barrier();
    }
    if (!valid) return;
    vec3 corner = vec3(i&1u,(i>>1u)&1u,i>>2u)*2.-1.;
    vec3 offset = basis*(item.sphere.xyz+corner*item.sphere.w*.58);
    vec3 p = scene.eye.xyz + offset;
    vec3 view = normalize(offset);
    vec3 light = vec3(0.);
    if ((gstats.ctrl_bits & 4096u) != 0u)
        light += vec3(gstats.ctrl_ambient_r, gstats.ctrl_ambient_g, gstats.ctrl_ambient_b)*gstats.ctrl_ambient_i;
    if (pc.volume.z != 0u) {
        // Antipodal hemispheres integrate the local irradiance field.
        for (int axis=0;axis<6;axis++) {
            vec3 n = vec3(0.);
            n[axis/2] = (axis&1)==0 ? 1. : -1.;
            light += (quality == 0u ? incident[row][axis] : bounce_at(p,n))*(1./(6.*3.14159265));
        }
    }
    vec4 field = vec4(0,0,0,1);
    if (quality>0u) {
        mat3 axes = fieldBasis(-normalize(fieldSun().pos.xyz));
        field = fieldLight(p,axes);
        if (quality==3u) light += field.rgb;
    }
    if ((pc.volume.w & 3u) != 0u) {
        for (uint j=0u; j<scene.lamp_count; j++) {
            Lamp lamp = scene_lamp(j);
            if (!lamp_reaches(lamp,p)) continue;
            bool sun = lamp.pos.w > .5;
            if ((pc.volume.w & (sun ? 1u : 2u)) == 0u) continue;
            vec3 toward = normalize(sun ? -lamp.pos.xyz : lamp.pos.xyz-p);
            vec3 target;
            vec3 incoming = lamp_light(lamp,p,toward,false,target);
#ifdef PARTICLE_CONE
            if (sun) {
                bool edge;
                incoming = cone_sun(p,toward,false,true,edge);
            } else
#endif
            if (scene_occluded(p,target)) continue;
            if (sun) incoming *= field.a;
            float phase = particlePhase(dot(view,toward));
            light += incoming * phase / (4.*3.14159265);
        }
    }
    vec3 value = item.color.rgb*(max(light,vec3(0.))+item.motion.w);
    radiance[id*8u+i] = vec4(foreground(value,offset),1.);
}
