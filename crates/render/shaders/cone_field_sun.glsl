// The third word of the landscape directory belongs to this field. A
// direction stays marked until the field is replaced. A stale mark only
// costs a lookup, including during a staggered sun turn.
uint field_shadow_mask() {
    return ctab.head.x * ctab.head.y * ctab.head.z * CONE_VOXEL + 2u;
}

// Interpolate the same face shares cone_light.comp uses for bounce.
// Use the finest level with a matching face among the eight neighbours.
// An empty field contributes no shadow. Landscape and mover tests still run.
float field_sun(vec3 pos, vec3 n) {
    if (ctab.info.z == 0u && ctab.info.w == 0u) return 1.0;
    int face = cone_face(n);
    if ((ccoarse.cw[field_shadow_mask()] & (1u << uint(face))) == 0u) return 1.0;
    int start = ctab.info.z == 0u ? CONE_REFINE + 1 : CONE_FINEST;
    for (int level = cone_held_level(start, pos); level <= CONE_COARSEST; level++) {
        float s = cone_size(level);
        vec3 g = (pos - n * (CONE_BEHIND * min(s, CONE_BEHIND))) / s - CONE_HALF;
        vec3 base = floor(g);
        // A fine brick records whether the complete interpolation block
        // has any geometry, including across brick boundaries.
        bool fine = level <= CONE_REFINE;
        if (fine && cone_block_empty(level, ivec3(base))) continue;
        ivec3 local = ivec3(base) & ivec3(CONE_BRICK - 1);
        bool inside = !fine && all(lessThan(local, ivec3(CONE_BRICK - 1)));
        uint first = inside ? cone_entry(level, ivec3(base)) : CONE_NO_BRICK;
        if (inside && first == CONE_NO_BRICK) continue;
        vec3 f = g - base;
        float sum = 0.0;
        float weight = 0.0;
        for (int k = 0; k < 8; k++) {
            ivec3 o = ivec3(k & 1, (k >> 1) & 1, (k >> 2) & 1);
            vec3 wv = mix(vec3(1.0) - f, f, vec3(o));
            float wt = wv.x * wv.y * wv.z;
            if (wt <= 0.0) continue;
            ivec3 cell = ivec3(base) + o;
            float share;
            if (fine) {
                uint at = cone_record(level, cell);
                if (at == CONE_NO_BRICK || unpackHalf2x16(crec.fv[at + uint(2 * face + 1)]).y <= 0.0) continue;
                share = cone_sun_share_at(crec.fv[at + CONE_RECORD_SUN + uint(face / 4)], face);
            } else {
                // Inside a brick all eight taps share a single lookup.
                // At a seam read each owner, even during incremental relight.
                uint brick = inside ? first : cone_entry(level, cell);
                if (brick == CONE_NO_BRICK) continue;
                uint at = cone_coarse_voxel(brick, (cell & ivec3(CONE_BRICK - 1)) + 1);
                if (unpackHalf2x16(ccoarse.cw[at + uint(2 * face + 1)]).y <= 0.0) continue;
                share = cone_sun_share_at(ccoarse.cw[at + CONE_VOXEL_SUN + uint(face / 4)], face);
            }
            sum += wt * share;
            weight += wt;
        }
        if (weight > 0.0) {
            return sum / weight;
        }
    }
    return 1.0;
}
