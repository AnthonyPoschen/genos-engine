// UVs follow a connected blade before the wind palette moves its vertices.
// Keep the centre rib supplied by the artist. The lateral veins sweep
// toward the tip, and the finest forks fade first as the blade recedes.
float blade_finish(vec3 p, vec2 uv, vec2 dx, vec2 dy, float span, mat3 basis,
                   inout vec3 pigment, inout vec3 normal, inout float rough) {
    bool grass = uv.y > 1.5;
    float t = grass ? uv.y - 2. : uv.y;
    float width = abs(uv.x);
    float near = 1. - smoothstep(0.006, 0.025, span);
    float fine = 1. - smoothstep(0.0005, 0.0035, span);
    vec4 stain = nanite_terrain_noise(p * 24.);
    vec4 cells = nanite_terrain_noise(p * 132. + 0.43 * stain.w);
    vec4 pores = nanite_terrain_noise(p * 510.);
    vec2 rate = grass ? vec2(3.,0.) : vec2(-2.0 - width, 8.);
    float phase = grass ? uv.x * 3. : t * 8. - width * (2. + 0.5 * width);
    rate.x *= grass ? 1. : sign(uv.x);
    float footprint = max(abs(dot(dx,rate)),abs(dot(dy,rate)));
    float visible = 1. - smoothstep(0.12,0.48,footprint);
    phase += 0.16 * stain.w + 0.045 * cells.w;
    float rib = abs(fract(phase + 0.5) - 0.5);
    float veins = (1. - smoothstep(0.,0.085 + footprint * 0.4,rib)) * visible;
    float branch = abs(fract(width * 6. + rib * 1.7 + cells.w * 0.18) - 0.5);
    veins += 0.25 * fine * (1. - smoothstep(0.,0.11,branch)) * visible;
    float flecks = smoothstep(0.51,0.88,cells.w + 0.33 * stain.w);
    float age = clamp(0.4 + 0.55 * stain.w + 0.27 * cells.w,0.,1.);
    float tone = 0.18 * stain.w + 0.105 * cells.w + 0.065 * pores.w * fine;
    pigment *= mix(vec3(1.),vec3(0.83,0.93,1.12) + vec3(0.29,0.09,-0.13) * age
                  + tone + vec3(0.24,0.17,0.09) * veins + vec3(0.26,-0.13,-0.22)*flecks,near);
    if (grass) pigment *= mix(0.61,1.06,smoothstep(0.,0.88,t));
    vec3 relief = basis * (stain.xyz*0.046 + cells.xyz*0.066 + pores.xyz*0.07*fine);
    normal = normalize(normal + near * (relief - normal * dot(normal,relief)));
    rough = clamp(0.55 + 0.14 * stain.w + 0.08 * cells.w + 0.09 * veins,0.38,0.82);
    return clamp((grass ? 0.86 : 0.72) - near * (0.32 * veins + 0.15 * cells.w),0.18,1.);
}
