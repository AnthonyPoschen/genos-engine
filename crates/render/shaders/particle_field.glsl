// Two sun-aligned, world-snapped grids. Light travels toward decreasing z.
// Injection accumulates optical thickness and thickness-weighted sources.
// The column scan replaces them with transmission and local radiance.
struct AirCell {
    uint depth;
    uint red, green, blue;
    uint er, eg, eb;
    uint indirect;
};
layout(std430,set=1,binding=3) buffer ParticleField {
    uint occupied[2];
    uint upper[6], inverseLower[6];
    AirCell air[];
};
const int SIDE = 64;
const int CELLS = SIDE*SIDE*SIDE;

Lamp fieldSun() {
    if ((pc.volume.w & 1u) != 0u)
        for (uint i=0u;i<scene.lamp_count;i++) {
            Lamp l = scene_lamp(i);
            if (l.pos.w > .5) return l;
        }
    return Lamp(vec4(0,-1,0,1), vec4(0));
}

mat3 fieldBasis(vec3 toward) {
    const float vertical_alignment_limit = .95;
    vec3 x = normalize(cross(abs(toward.y)<vertical_alignment_limit ? vec3(0,1,0) : vec3(0,0,1),toward));
    return transpose(mat3(x,cross(toward,x),toward));
}
float fieldScale(int level) { return level==0 ? 4. : 1.; }
vec3 fieldCoord(vec3 p, mat3 basis, int level) {
    float s = fieldScale(level);
    return basis*p*s - floor(basis*scene.eye.xyz*s) + 31.5;
}
int fieldIndex(ivec3 p, int level) {
    return level*CELLS + p.x + SIDE*(p.y + SIDE*p.z);
}
float edgeDistance(vec3 c) {
    vec3 a = abs(c-31.5);
    return max(max(a.x,a.y),a.z);
}
vec4 fieldLight(vec3 p, mat3 basis) {
    vec4 result = vec4(0,0,0,1);
    for (int level=1;level>=0;level--) {
        vec3 q = fieldCoord(p,basis,level);
        float weight = 1.-smoothstep(26.,31.,edgeDistance(q));
        if (weight<=0. || occupied[level]==0u) continue;
        int off = level*3;
        const float padded_inverse_origin = 50.;
        if (q.x < padded_inverse_origin-float(inverseLower[off]) || q.x > float(upper[off])+13. ||
            q.y < padded_inverse_origin-float(inverseLower[off+1]) || q.y > float(upper[off+1])+13. ||
            q.z > float(upper[off+2])+13.) continue;
        vec4 value = vec4(0.);
        vec3 f = fract(q);
        for (int j=0;j<8;j++) {
            ivec3 d = ivec3(j&1,(j>>1)&1,j>>2);
            vec3 w = mix(1.-f,f,vec3(d));
            int k = fieldIndex(ivec3(q)+d, level);
            value += vec4(lighting_unpack_rgb9e5(air[k].indirect),uintBitsToFloat(air[k].depth))*w.x*w.y*w.z;
        }
        result = mix(result,value,weight);
    }
    return result;
}

// Henyey-Greenstein phase, relative to isotropic scattering.
float particlePhase(float cosine) {
    const float g = .34;
    return (1.-g*g)/pow(max(.01,1.+g*g-2.*g*cosine),1.5);
}
