const uint CONE_GRAZING_LAMP_FLAG = 1u << 18u;
const uint CONE_CONTACT_SHADOW_FLAG = 1u << 20u;

// The contact ray resolves folds and narrow ledges over the first metre.
float cone_contact_visibility(vec3 from, vec3 dir, float dist, float facing) {
    float bias = cone_contact_bias();
    float reach = cone_contact_reach(dist);
    if (bias >= reach) {
        return 1.0;
    }
    SceneHit hit;
    hit.t = reach;
    float fade_start = CONE_CONTACT_FADE_START * reach;
    bool filter_contact = (pc.lamp.x & CONE_CONTACT_SHADOW_FLAG) != 0u && cone_resolve_folds();
    MfContact contact;
    bool blocked = mf_trace(from, dir, bias, hit, contact,
                            filter_contact ? max(facing, 0.0) : -1.0, vec2(fade_start, reach));
    // The first step can cross fabric even if the rest is clear. Fade
    // that contact too when the lamp comes within the starting distance.
    float visible = contact.visibility;
    if (bias > fade_start) {
        visible = max(visible, smoothstep(fade_start, reach, bias));
    }
    if (!blocked) {
        return visible;
    }
    float later = smoothstep(fade_start, reach, hit.t);
    // A whole first step spans three skins. Fading across that distance
    // lets light through a second fold just beyond the receiver.
    if (contact.thin_step > 0.0) {
        float width = cone_resolve_folds() ? contact.thin_step / MF_SURFACE_STEP : contact.thin_step;
        later = max(later, 1.0 - smoothstep(0.0, width, hit.t - bias));
    }
    return visible * later;
}

// Lamp `lamp`'s light on a pixel at `from` (lifted off its surface) of
// normal `n`: the pixel's own distance and angle to the lamp, by the share
// its map shows reaching the pixel; `blended` (the probes' shares) for a
// lamp with no map.
vec3 cone_lamp_on(uint lamp, vec3 from, vec3 n, vec3 surface_n, bool two_sided, float blended) {
    Lamp light = scene_lamp(lamp);
    if (light.pos.w < 0.0) return vec3(0.0);
    vec3 target;
    vec3 arrives = lamp_light(light, from, n, two_sided, target);
    if (arrives.r + arrives.g + arrives.b <= 0.0) {
        return vec3(0.0);
    }
    if (cone_shadow_off()) return arrives;
    if (lamp >= cone_map_lamps()) {
        return arrives * blended;
    }
    // The probe already holds the map visibility. As the map's soft
    // edge shrinks below one pixel, blend out the per-pixel refinement.
    // Keep intensity, falloff, normal response and highlights per pixel.
    float detail = 1.0;
    if (scene.scope_mask.w <= 1.0) {
        float half_height = scene.view_up.w > 0.0 ? scene.view_up.w
            : scene.view_right.w * dot(from - scene.eye.xyz, scene.view_forward.xyz);
        float pixels = CONE_MAP_SOFT * float(pc.dims.y) / max(CONE_HALVES * half_height, CONE_TINY);
        const float MIN_DETAIL_PIXELS = 0.25;
        detail = smoothstep(MIN_DETAIL_PIXELS, 1.0, pixels);
    }
    if (detail == 0.0) return arrives * blended;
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
    int level = cone_map_level(dist, from);
    // Project both outlines onto the actual floor or top face. Lifting
    // that plane moves the shadow away from the footprint at low angles.
    float height = from.y - CONE_SURFACE_LIFT;
    bool on_floor = abs(height) < SCENE_SEGMENT_START;
    cone_map_top = (pc.lamp.x & CONE_LAMP_OUTLINE_FLAG) != 0u && !back && surface_n.y > 1.0 - CONE_TINY
        && (on_floor ? light.pos.y > CONE_SURFACE_LIFT : scene.occ_count > 0u && light.pos.y > from.y);
    vec3 receiver = cone_map_top ? vec3(from.x, on_floor ? 0.0 : height, from.z) : from;
    float seen = cone_lamp_lit(lamp, light.pos.xyz, receiver, back, level, level, blended);
    // A tilted normal can see the lamp from under a ledge. Fade only
    // where it gets more than twice the light reaching the mesh face.
    if (!two_sided && mapped > 0.0 && facing < CONE_HALF * mapped) {
        seen *= smoothstep(0.0, CONE_HALF * mapped, facing);
    }
    // Keep the map's soft shadows and its rule for the back of a curtain.
    // Only a lit front can lose light to a nearby mesh.
    if (seen > 0.0 && !back && mf_count() > 0u) {
        seen *= cone_contact_visibility(from, dir, dist, facing);
    }
    // At grazing incidence a lamp map cell can straddle a wall top
    // and light the face below. Preserve the map's soft edge whenever
    // any part of the lamp can still be visible.
    if (seen > 0.0 && !back && facing < CONE_MAP_LEAN_LEAST && scene.occ_count > 0u
            && (pc.lamp.x & CONE_GRAZING_LAMP_FLAG) != 0u
            && cone_segment_blocked(from, target, uintBitsToFloat(cwork.w[CONE_MAP_HEAD + 8u]))) {
        seen *= smoothstep(CONE_HALF * CONE_MAP_LEAN_LEAST, CONE_MAP_LEAN_LEAST, facing);
    }
    return arrives * mix(blended, seen, detail);
}
