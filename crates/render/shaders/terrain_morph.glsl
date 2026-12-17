// A terrain patch has no normal map. Its negative rectangle height carries
// the coarse weight. Other draws have a nonnegative rectangle height.
void terrain_morph(Instance item, vec2 uv, uvec4 joints, vec4 weights,
                   inout vec3 position, inout vec3 normal, inout vec3 albedo) {
    float blend = -item.normal_atlas.w;
    if (blend > 0.0) {
        const float normal_scale_u16 = 2.0 / 65535.0;
        // Keep equal border heights bit-exact even across independent blends.
        position.y = blend == 1.0 ? uv.y : fma(uv.y - position.y, blend, position.y);
        normal = mix(normal, vec3(joints.xyz) * normal_scale_u16 - 1.0, blend);
        albedo = mix(albedo, weights.xyz, blend);
    }
}
