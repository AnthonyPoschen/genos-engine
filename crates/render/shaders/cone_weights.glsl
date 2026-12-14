// The probes of cascade c at level `lod` and `face` around `at`, trilinear, at most 8,
// each weighted by the share that passes from `from` to its seat when `see`.
// A probe the field had no seat for (seated at its cell's centre: a pixel on
// something the field does not hold) is read only as the cell `own`: whether
// it exists follows what is on screen, so no other probe or pixel leans on it.
// The least share a probe in the hash is weighed by, whatever passes to it.
// In a fold of cloth every probe about a pixel can lie past another layer:
// each passed 0, the pixel read no probe and was black, and it popped as the
// camera changed the level it read (Anthony, 25 Nov 2026: the notches down
// Sponza's curtains; cone_pick showed four lit, seated probes, each passed
// 0). With the floor such a pixel reads them by their trilinear weights
// alone. Keep these weights for direct lamp candidates and mesh skins.
// For bounce, discard any weight blocked by a solid before normalizing.
const float CONE_PASS_FLOOR = 0.001;
// Where cone_weights writes the pixel pick's level block (0: no pick).
uint cone_pick_at = 0u;
// Bits follow the compacted list. The pixel gather still needs every
// lamp candidate, but indirect light must not cross an analytic solid.
uint cone_hidden_probes = 0u;
// Last cone_weights call's sight-test counts, for CONE_VIEW_SIGHT_FAIL.
float cone_sight_tested = 0.0;
float cone_sight_blocked = 0.0;
int cone_weights(int c, int lod, int face, vec3 at, bool see, vec3 from, ivec3 own, out uint probes[8], out float weights[8]) {
    float s = cone_spacing(lod, c);
    vec3 g = at / s - CONE_HALF;
    vec3 base = floor(g);
    vec3 f = g - base;
    int n = 0;
    cone_sight_solid = 0.0;
    cone_hidden_probes = 0u;
    cone_sight_tested = 0.0;
    cone_sight_blocked = 0.0;
    for (int k = 0; k < 8; k++) {
        probes[k] = CONE_NO_BRICK;
        weights[k] = 0.0;
    }
    // What passes to a probe is not blocked by the surface the reader stands
    // on (cone_horizon_on): its way is the probes' own.
    cone_horizon_on = see;
    cone_horizon_at = from;
    cone_horizon_n = cone_axis(face);
    for (int k = 0; k < 8; k++) {
        ivec3 o = ivec3(k & 1, (k >> 1) & 1, (k >> 2) & 1);
        vec3 wv = mix(vec3(1.0) - f, f, vec3(o));
        float wt = wv.x * wv.y * wv.z;
        if (wt <= 0.0) {
            continue;
        }
        ivec3 cell = ivec3(base) + o;
        uint probe = cone_find(c, cone_key(lod, cell, c, face));
        // The pick's record of this candidate: flags (1 in the hash, 2
        // seated, 4 the pixel's own cell, 8 the field has a surface that
        // way), the probe, its trilinear weight, the share that passed.
        uint pick = cone_pick_at == 0u ? 0u : cone_pick_at + 8u + uint(k) * CONE_PICK_PROBE;
        if (pick != 0u) {
            cwork.w[pick] = (probe != CONE_NO_BRICK ? 1u : 0u) | (cell == own ? 4u : 0u) | (cone_probe_wanted(lod, c, cell, face) ? 8u : 0u);
            cwork.w[pick + 1u] = probe;
            cwork.w[pick + 2u] = floatBitsToUint(wt);
            cwork.w[pick + 3u] = floatBitsToUint(-1.0);
        }
        if (probe == CONE_NO_BRICK) {
            continue;
        }
        bool seated_probe = (cwork.w[cone_probe(c, probe) + CONE_PROBE_SEATED] & CONE_FLAG_SEATED) != 0u;
        if (pick != 0u) {
            cwork.w[pick] |= seated_probe ? 2u : 0u;
            cone_put3(pick + 6u, cone_word3(cone_probe(c, probe) + 8u));
        }
        if (see) {
            float before = cone_sight_solid;
            float passed = cone_passing(from, cone_word3(cone_probe(c, probe) + 8u));
            if (cone_sight_solid > before) {
                cone_hidden_probes |= 1u << n;
            }
            cone_sight_tested += 1.0;
            if (passed <= CONE_PASS_FLOOR) {
                cone_sight_blocked += 1.0;
            }
            if (pick != 0u) {
                cwork.w[pick + 3u] = floatBitsToUint(passed);
            }
            wt *= max(passed, CONE_PASS_FLOOR);
        }
        if (wt > 0.0) {
            probes[n] = probe;
            weights[n] = wt;
            n++;
        }
    }
    cone_horizon_on = false;
    // The own probe unseated while seated ones stand about it: read those.
    // A fold of a curtain turns a pixel a way the field filed no surface for
    // in its own voxel; that probe sat at the voxel's centre, in or behind
    // the cloth, and the pixels on it went dark in streaks (Anthony,
    // 25 Nov 2026). A pixel with no seated probe about it (a mover) keeps it.
    int seated = 0;
    for (int k = 0; k < n; k++) {
        if ((cwork.w[cone_probe(c, probes[k]) + CONE_PROBE_SEATED] & CONE_FLAG_SEATED) != 0u) {
            seated++;
        }
    }
    if (seated > 0 && seated < n) {
        int kept = 0;
        uint kept_hidden = 0u;
        for (int k = 0; k < n; k++) {
            if ((cwork.w[cone_probe(c, probes[k]) + CONE_PROBE_SEATED] & CONE_FLAG_SEATED) != 0u) {
                kept_hidden |= ((cone_hidden_probes >> k) & 1u) << kept;
                probes[kept] = probes[k];
                weights[kept] = weights[k];
                kept++;
            }
        }
        for (int k = kept; k < 8; k++) {
            probes[k] = CONE_NO_BRICK;
            weights[k] = 0.0;
        }
        cone_hidden_probes = kept_hidden;
        n = kept;
    }
    return n;
}
