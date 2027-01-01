// In crowded landscapes the probes' target lists can be full of lamps
// inside a different building. Rank at each bounce probe and
// each direct sample independently, before tracing shadows.
bool landscape_rank_lamps() {
    return mesh_field.words[4] != 0u && scene.lamp_count > CONE_TARGETS;
}

uvec4 landscape_lamp_candidates(vec3 from, vec3 normal, bool two_sided, bool allow_retry, out uint reserve) {
    reserve = 0u;
    float reserve_score = 0.0;
    uvec2 cell = lamp_cell_at(from);
    vec4 scores = vec4(0.0);
    uvec4 ids = uvec4(0u);
    [[dont_unroll]] for (uint i = 0u; i < cell.y; ++i) {
        uint id = grid_word(cell.x + i);
        Lamp lamp = scene_lamp(id);
        // Vehicle beams have their own per-pixel pass.
        if (lamp.pos.w < 0.0) continue;
        vec3 delta = lamp.pos.xyz - from;
        float d2 = dot(delta, delta);
        if (d2 > lamp.color.w * lamp.color.w) continue;
        float facing = dot(normal, delta) * inversesqrt(max(d2, CONE_TINY));
        float score = dot(lamp.color.rgb, CONE_LUMA) * (two_sided ? abs(facing) : max(facing, 0.0))
            / max(d2, LAMP_RADIUS * LAMP_RADIUS);
        if (score <= (allow_retry ? reserve_score : scores.w)) continue;
        // Equal scores keep the grid's scene order.
        uint candidate = id + 1u;
        if (score > scores.w) {
            [[unroll]] for (int k = 0; k < int(CONE_PIXEL_LAMPS); ++k) {
                if (score > scores[k]) {
                    float other = scores[k];
                    uint prev = ids[k];
                    scores[k] = score;
                    ids[k] = candidate;
                    score = other;
                    candidate = prev;
                }
            }
        }
        // A displaced lamp can be the best one outside the four slots.
        // Keep the earlier ID on a tie, including the displaced fourth.
        if (allow_retry && score >= reserve_score && candidate != 0u) {
            reserve_score = score;
            reserve = candidate;
        }
    }
    return ids;
}

uvec4 landscape_lamp_ids(vec3 from, vec3 normal, bool two_sided) {
    uint unused;
    return landscape_lamp_candidates(from, normal, two_sided, false, unused);
}
