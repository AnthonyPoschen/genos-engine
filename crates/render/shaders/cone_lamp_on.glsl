// The lamp map can miss a narrow ledge as the fitted edge moves between
// cells. Check the mesh field from the receiver for the first metre.
// Fade the extra shadow before the end of the segment to avoid a hard cut.
const float CONE_CONTACT_REACH = 1.0;
const float CONE_CONTACT_FADE_START = 0.65;
const uint CONE_GRAZING_LAMP_FLAG = 1u << 18u;

float cone_contact_visibility(vec3 from, vec3 dir, float dist) {
    float bias = mf_skin() * cone_map_lean + CONE_MAP_SLACK;
    float reach = min(dist - cone_size(CONE_FINEST), CONE_CONTACT_REACH);
    if (bias >= reach) {
        return 1.0;
    }
    SceneHit hit;
    hit.t = reach;
    MfContact contact;
    bool blocked = mf_trace(from, dir, bias, hit, contact);
    // The first step can cross fabric even if the rest is clear. Fade
    // that contact too when the lamp comes within the starting distance.
    float fade_start = CONE_CONTACT_FADE_START * reach;
    float visible = contact.start_visibility;
    if (bias > fade_start) {
        visible = max(visible, smoothstep(fade_start, reach, bias));
    }
    if (!blocked) {
        return visible;
    }
    float later = smoothstep(fade_start, reach, hit.t);
    // A hit within the first step can be the receiver's own skin.
    if (contact.thin_step > 0.0) {
        later = max(later, 1.0 - smoothstep(0.0, contact.thin_step, hit.t - bias));
    }
    return visible * later;
}

// Lamp `lamp`'s light on a pixel at `from` (lifted off its surface) of
// normal `n`: the pixel's own distance and angle to the lamp, by the share
// its map shows reaching the pixel; `blended` (the probes' shares) for a
// lamp with no map.
vec3 cone_lamp_on(uint lamp, vec3 from, vec3 n, vec3 surface_n, bool two_sided, float blended) {
    Lamp light = scene_lamp(lamp);
    vec3 target;
    vec3 arrives = lamp_light(light, from, n, two_sided, target);
    if (arrives.r + arrives.g + arrives.b <= 0.0) {
        return vec3(0.0);
    }
    if (lamp >= cone_map_lamps()) {
        return arrives * blended;
    }
    vec3 toward = light.pos.xyz - from;
    float dist = length(toward);
    vec3 dir = toward / max(dist, CONE_TINY);
    // Use the same surface for the lift and the distance through the
    // mesh field's shell. A groove in the normal map changes the light
    // response, including which side of a two-sided material is lit.
    float facing = dot(surface_n, dir);
    float mapped = dot(n, dir);
    bool back = mapped < 0.0;
    cone_map_lean = 1.0 / max(facing, CONE_MAP_LEAN_LEAST);
    float seen = cone_lamp_lit(lamp, light.pos.xyz, from, back, cone_map_level(dist, from), blended);
    // A tilted normal can see the lamp from under a ledge. Fade only
    // where it gets more than twice the light reaching the mesh face.
    if (!two_sided && mapped > 0.0 && facing < CONE_HALF * mapped) {
        seen *= smoothstep(0.0, CONE_HALF * mapped, facing);
    }
    // Keep the map's soft shadows and its rule for the back of a curtain.
    // Only a lit front can lose light to a nearby mesh.
    if (seen > 0.0 && !back && mf_count() > 0u) {
        seen *= cone_contact_visibility(from, dir, dist);
    }
    // At grazing incidence a lamp map cell can straddle a wall top
    // and light the face below. Preserve the map's soft edge whenever
    // any part of the lamp can still be visible.
    if (seen > 0.0 && !back && facing < CONE_MAP_LEAN_LEAST && scene.occ_count > 0u
            && (pc.lamp.x & CONE_GRAZING_LAMP_FLAG) != 0u
            && cone_segment_blocked(from, target, uintBitsToFloat(cwork.w[CONE_MAP_HEAD + 8u]))) {
        seen *= smoothstep(CONE_HALF * CONE_MAP_LEAN_LEAST, CONE_MAP_LEAN_LEAST, facing);
    }
    return arrives * seen;
}
