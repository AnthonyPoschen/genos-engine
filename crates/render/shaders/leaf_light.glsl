// Scale the shadowed, cosine-weighted incoming light before the diffuse
// multiply. The front reflects a broad, neutral wax highlight. The back
// transmits most strongly when looking into the light through a thin blade.
vec3 leaf_light(uint material, vec3 base, vec3 n, vec3 view, vec3 toward, vec3 incoming) {
    float thin = lighting_leaf(material);
    if (thin == 0.) return incoming;
    vec3 front = dot(n,view) < 0. ? -n : n;
    if (dot(front,toward) < 0.) {
        float forward = pow(max(dot(-view,toward),0.),4.);
        return incoming * (vec3(0.48,0.55,0.39) + vec3(1.12,0.95,0.35) * thin * (0.85 + forward));
    }
    float rough = min(0.68, float(material & 255u) / 255.);
    vec3 h = normalize(view + toward);
    float gloss = pow(max(0.,dot(front,h)),mix(78.,12.,rough));
    float fresnel = pow(1. - clamp(dot(view,h),0.,1.),5.);
    float coat = (0.054 + 0.38 * fresnel) * gloss * (1.35 - rough);
    return incoming * (0.93 + coat / max(base,vec3(0.035)));
}

// Under diffuse skies the opposite hemisphere lights the back of
// the blade. The wax layer reflects the hemisphere visible in the leaf.
vec3 leaf_sky(uint material, vec3 base, vec3 fill, vec3 sky, vec3 ground, vec3 n, vec3 view) {
    float thin = lighting_leaf(material);
    if (thin == 0.) return fill;
    float facing = clamp(dot(n,view),0.,1.);
    vec3 reflected = mix(ground,sky,0.5 + 0.5 * reflect(-view,n).y);
    vec3 through = mix(sky,ground,0.5 + 0.5 * n.y);
    float wax = 0.009 + 0.047 * pow(1.-facing,3.);
    return fill * 0.74 + through * vec3(0.59,0.48,0.20) * thin
         + reflected * wax / max(base,vec3(0.045));
}
