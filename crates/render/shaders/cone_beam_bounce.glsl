// One diffuse exchange per hit, independent of the cached multi-bounce solve.
vec3 beam_bounce(vec3 pos, vec3 n, vec3 surface_n, bool two_sided) {
    const float max_r2 = 64.0;
    const float min_r2 = 0.0001;
    uint count = beam_count();
    BeamCell cell = beam_cell(pos, count);
    vec3 from = pos + surface_n * CONE_SURFACE_LIFT;
    vec3 result = vec3(0);
    for (uint w = 0u; w < cell.words; ++w) {
        uint mask = beam_mask(cell, w, count);
        while (mask != 0u) {
            uint index = w * 32u + uint(findLSB(mask));
            mask &= mask - 1u;
            for (uint j = 0u; j < BEAM_SAMPLES; ++j) {
                uint at = beam_hit_at(index * BEAM_SAMPLES + j);
                uint flux = cwork.w[at + 6u];
                if (flux == 0u) continue;
                vec3 source = cone_word3(at);
                vec3 d = source - from;
                float r2 = dot(d,d);
                if (r2 >= max_r2 || r2 < min_r2) continue;
                float r = sqrt(r2);
                vec3 dir = d / r;
                float incident = dot(n,dir);
                float geometry = max(two_sided ? abs(incident) : incident, 0.0) * max(dot(cone_word3(at + 3u), -dir), 0.0);
                if (geometry <= 0.0) continue;
                if (!cone_shadow_off()) {
                    if (scene.occ_count > 0u && cone_segment_blocked(from,source)) continue;
                    if (landscape_lamp_visibility(from,source,true) == 0.0) continue;
                    geometry *= cone_moving_visibility(from,surface_n,dir,true,r);
                }
                float footprint = uintBitsToFloat(cwork.w[at + 7u]);
                result += lighting_unpack_rgb9e5(flux) * (geometry * (1.0 - smoothstep(6.0,8.0,r)) / (r2 + footprint));
            }
        }
    }
    return result;
}
