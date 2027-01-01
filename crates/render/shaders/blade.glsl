// UVs follow a connected blade before the wind palette moves its vertices.
// Keep the centre rib supplied by the artist. The lateral veins sweep
// toward the tip, and the finest forks fade first as the blade recedes.
float blade_finish(vec3 p, vec2 uv, vec2 dx, vec2 dy, float span, mat3 basis,
                   inout vec3 pigment, inout vec3 normal, inout float rough) {
    const float folded_uv_threshold = 3.5;
    bool folded = uv.y > folded_uv_threshold;
    const float grass_uv_threshold = 1.5;
    bool grass = !folded && uv.y > grass_uv_threshold;
    float t = uv.y - (folded ? 4. : grass ? 2. : 0.);
    float width = abs(uv.x);
    float near = 1. - smoothstep(0.006, 0.025, span);
    float fine = 1. - smoothstep(0.0005, 0.0035, span);
    vec4 stain = nanite_terrain_noise(p * 24.);
    const float cell_frequency = 132.;
    const float stain_warp = 0.43;
    vec4 cells = nanite_terrain_noise(p * cell_frequency + stain_warp * stain.w);
    vec4 pores = fine > 0. ? nanite_terrain_noise(p * 510.) : vec4(0.);
    // Slightly stagger the two sides. The main veins turn toward the tip,
    // thinning at the margin. A fork joins its parent part way across.
    float side = sign(uv.x);
    float sweep = 1.05 + 1.25 * width;
    float phase = t * (6.4 + 1.1*t) - width*sweep + side*0.09;
    vec2 rate = vec2(-side*(1.05 + 2.5*width), 6.4 + 2.2*t);
    if (grass) {
        phase = uv.x * 3.;
        rate = vec2(3.,0.);
    }
    float footprint = max(abs(dot(dx,rate)),abs(dot(dy,rate)));
    float visible = 1. - smoothstep(0.12,0.48,footprint);
    phase += 0.10 * stain.w + 0.035 * cells.w;
    float rib = fract(phase + 0.5) - 0.5;
    float radius = grass ? 0.085 : mix(0.095,0.023,width);
    float veins = (1. - smoothstep(0.,radius + footprint*0.42,abs(rib))) * visible;
    if (!grass) {
        float fork = max(0.,width - 0.32 - 0.12*stain.w);
        float split = abs(rib + fork*0.62);
        veins += 0.47 * smoothstep(0.,0.12,fork) * visible *
                 (1. - smoothstep(0.,0.046 + footprint*0.35,split));
        veins *= smoothstep(0.,0.16,t) * (1.-smoothstep(0.76,1.,width));
        if (folded) {
            float pixel = max(abs(dx.x),abs(dy.x));
            float mid = mix(0.057,0.009,t);
            float mainRib = (1.-smoothstep(0.,mid+pixel*0.55,width)) *
                            (1.-smoothstep(0.018,0.14,pixel));
            float rim = smoothstep(0.95-pixel*0.4,1.,width) * (1.-smoothstep(0.02,0.11,pixel));
            veins = max(veins, 1.55*mainRib + 0.57*rim);
        }
    }
    float flecks = smoothstep(0.51,0.88,cells.w + 0.33 * stain.w);
    float age = clamp(0.4 + 0.55 * stain.w + 0.27 * cells.w,0.,1.);
    float tone = 0.18 * stain.w + 0.105 * cells.w + 0.065 * pores.w * fine;
    pigment *= mix(vec3(1.),vec3(0.83,0.93,1.12) + vec3(0.29,0.09,-0.13) * age
                  + tone + vec3(0.38,0.27,0.12) * veins + vec3(0.26,-0.13,-0.22)*flecks,near);
    if (grass) pigment *= mix(0.61,1.06,smoothstep(0.,0.88,t));
    vec3 relief = basis * (stain.xyz*0.046 + cells.xyz*0.066 + pores.xyz*0.07*fine);
    normal = normalize(normal + near * (relief - normal * dot(normal,relief)));
    rough = clamp(0.55 + 0.14 * stain.w + 0.08 * cells.w + 0.09 * veins,0.38,0.82);
    return clamp((grass ? 0.86 : 0.72) - near * (0.32 * veins + 0.15 * cells.w),0.18,1.);
}
