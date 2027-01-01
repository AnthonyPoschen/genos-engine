// Metre-space mineral grain follows a rigid placement. Attenuate each
// band before the footprint spans its ridges, especially through a scope.
void rock_finish(vec3 p, float footprint, inout vec3 color, inout vec3 n, inout float roughness) {
    const float coarse_end = 0.15;
    if (footprint >= coarse_end) return;
    float coarse = 1. - smoothstep(0.04, coarse_end, footprint);
    float medium = 1. - smoothstep(0.009, 0.04, footprint);
    float fine = 1. - smoothstep(0.002, 0.012, footprint);
    vec4 bed = nanite_terrain_noise(p * vec3(2.5, 5., 2.5));
    vec4 chip = nanite_terrain_noise(p * 13. + bed.w);
    vec4 grit = medium > 0. ? nanite_terrain_noise(p * 56. + chip.w) : vec4(0.);
    vec4 sand = fine > 0. ? nanite_terrain_noise(p * 186. + grit.w) : vec4(0.);
    float crack = 1. - smoothstep(0., 0.14, abs(bed.w + 0.22*chip.w));
    float oxide = smoothstep(0.08, 0.7, bed.w + 0.26*medium*grit.w);
    float quartz = smoothstep(0.38, 0.8, grit.w + 0.42*sand.w);
    color *= mix(vec3(1.), vec3(1.44, 0.86, 0.57), oxide * coarse);
    color *= max(0.22, 1. + coarse*(0.38*chip.w - 0.5*crack)
                       + medium*0.57*grit.w + fine*0.58*sand.w);
    color += fine*quartz*vec3(0.24, 0.21, 0.17);
    vec3 g = coarse*(0.12*chip.xyz - 0.18*crack*bed.xyz) + medium*0.24*grit.xyz + fine*0.19*sand.xyz;
    n = normalize(n - (g - n*dot(n,g)));
    roughness = mix(roughness, clamp(0.92 + 0.05*chip.w - fine*0.16*quartz, 0.75, 1.), coarse);
}
