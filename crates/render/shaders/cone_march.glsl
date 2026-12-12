// Prototype only. Estimate each lamp's importance to the eye
// from peak colour / distance squared. Use one decision for all its readers.
const float CONE_LAMP_MAP_NEAR = 4.0;
const float CONE_LAMP_MAP_FAR = 6.0;
float cone_lamp_probe_weight(Lamp lamp) {
    if (lamp.pos.w > CONE_SUN_MARK || !cone_direct_lamps_on() || !cone_bounce_on() || cone_view() != CONE_VIEW_LIGHT) {
        return 0.0;
    }
    float peak = max(lamp.color.r, max(lamp.color.g, lamp.color.b));
    float distance_scaled = distance(scene.eye.xyz, lamp.pos.xyz) * inversesqrt(max(peak, CONE_TINY));
    return smoothstep(CONE_LAMP_MAP_NEAR, CONE_LAMP_MAP_FAR, distance_scaled);
}

// Prototype B. Set false for the single-ray probe control. A set bit
// means this interval and direction contain that point emitter. Larger
// lists stay on the normal path rather than dropping any lamp.
const bool CONE_EMITTER_TRIAL = true;
const uint CONE_EMITTER_BITS = 32u;
uint cone_emitters = 0u;
float cone_emitter_weight(uint index, Lamp lamp) {
    return CONE_EMITTER_TRIAL && index < CONE_EMITTER_BITS ? cone_lamp_probe_weight(lamp) : 0.0;
}

// Deposit the energy once when the existing march reaches the lamp.
// A skipped empty stretch still crosses the emitters inside it. Use
// the covered fraction at the end of a step that meets a surface.
void cone_take_emitters(vec3 start, float reached, float visible, inout vec3 light) {
    uint remaining = cone_emitters;
    while (remaining != 0u) {
        uint index = uint(findLSB(remaining));
        uint bit = 1u << index;
        remaining &= ~bit;
        Lamp lamp = scene_lamp(index);
        vec3 v = lamp.pos.xyz - start;
        float d2 = dot(v, v);
        if (d2 <= reached * reached) {
            cone_emitters &= ~bit;
            float inv_solid_angle = float(cone_dirs(int(pc.params.x))) / CONE_SPHERE;
            float scale = LAMP_UNIT * inv_solid_angle / max(d2, LAMP_RADIUS * LAMP_RADIUS);
            light += lamp.color.rgb * (cone_emitter_weight(index, lamp) * visible * scale);
        }
    }
}

void cone_march_least(vec3 start, vec3 dir, float width, float least, float done, float end, inout float covered, inout vec3 light);
void cone_march(vec3 start, vec3 dir, float width, float done, float end, inout float covered, inout vec3 light) {
    cone_march_least(start, dir, width, cone_size(CONE_FINEST), done, end, covered, light);
}
// As cone_march, never reading finer than a cone `least` metres across: a
// coarse voxel's sun march walks at its own size.
float cone_field_exit_all(vec3 from, vec3 dir) {
    int k = CONE_WHOLE_FINEST - CONE_FINEST;
    ivec3 dims = ctab.lv[2 * k + 1].xyz;
    if (dims.x <= 0 || dims.y <= 0 || dims.z <= 0) {
        return 0.0;
    }
    float side = cone_size(CONE_WHOLE_FINEST) * float(CONE_BRICK);
    float pad = cone_size(cone_most_level);
    vec3 low = vec3(ctab.lv[2 * k].xyz) * side - vec3(pad);
    vec3 high = vec3(ctab.lv[2 * k].xyz + dims) * side + vec3(pad);
    vec3 edge = mix(low, high, step(vec3(0.0), dir));
    vec3 t = mix((edge - from) / dir, vec3(CONE_FAR), lessThan(abs(dir), vec3(CONE_TINY)));
    return max(min(t.x, min(t.y, t.z)), 0.0);
}
void cone_march_least(vec3 start, vec3 dir, float width, float least, float done, float end, inout float covered, inout vec3 light) {
    float finest = least;
    int least_level = clamp(int(ceil(log2(least / CONE_BASE))), CONE_FINEST, cone_most_level);
    end = min(end, cone_field_exit_all(start, dir));
    while (done < end && covered < CONE_FULL) {
        if (cone_emitters != 0u) {
            cone_take_emitters(start, done, 1.0 - covered, light);
        }
        float wide = max(width * done, finest);
        int level = clamp(int(ceil(log2(wide / CONE_BASE))), CONE_FINEST, cone_most_level);
        if (level < CONE_WHOLE_FINEST) {
            level = cone_held_level(level, start + dir * done);
        }
        float step = cone_size(level);
        float from = done;
        float to = done + step;
        cone_steps += 1.0;
        if (level <= CONE_REFINE) {
            int n = cone_crossed(level, start + dir * from, start + dir * to, dir);
            for (int i = 0; i < n && covered < CONE_FULL; i++) {
                cone_take(covered, light, cone_met[i]);
            }
            if (n == 0) {
                float skip = cone_clear_run(level, start + dir * to, dir);
                done = min(to + skip, end);
            } else {
                done = to;
            }
            continue;
        }
        // A clear step adds nothing. Skip it, and the clear steps after it
        // while the step size stays the one this sample used: the next read
        // is then a sample the unskipped march would have taken. A coarser
        // step would land somewhere else and miss a surface.
        if (cone_refine_depth <= 0 && level >= CONE_WHOLE_FINEST
            && cone_clear(level, start + dir * (from + CONE_HALF * step))) {
            done = to;
            for (int hop = 0; hop < 8; hop++) {
                if (done >= end || covered >= CONE_FULL) {
                    break;
                }
                float wide_h = max(width * done, finest);
                int level_h = clamp(int(ceil(log2(wide_h / CONE_BASE))), CONE_FINEST, cone_most_level);
                if (level_h != level) {
                    break;
                }
                float step_h = cone_size(level_h);
                if (!cone_clear(level, start + dir * (done + CONE_HALF * step_h))) {
                    break;
                }
                done = min(done + step_h, end);
            }
            continue;
        }
        float cov;
        vec3 li;
        float lc;
        vec3 ll;
        // No lamps: the cascade-0 probes aim at them (cone_lamp.comp).
        cone_coarse(level, start + dir * (from + CONE_HALF * step), dir, false, cov, li, lc, ll);
        if (lc > 0.0) {
            light += ll * min(lc, 1.0 - covered);
        }
        if (cone_refine_depth <= 0) {
            float seen = min(cov, 1.0 - covered);
            if (seen > 0.0) {
                light += li * seen;
                covered += seen;
            }
            if (cone_back_near && covered < CONE_FULL) {
                covered += min(cone_back_crossed(level, start + dir * from, start + dir * to, dir), 1.0 - covered);
            }
        } else if (cov > 0.0 || cone_back_near) {
            float u = from;
            while (u < to && covered < CONE_FULL) {
                int floor_level = max(max(least_level, cone_held_level(CONE_REFINE, start + dir * u)), level - cone_refine_depth);
                int l = max(level - 1, floor_level);
                while (l > floor_level && cone_occupied(l, start, dir, u, min(u + cone_size(l), to))) {
                    l--;
                }
                float next = min(u + cone_size(l), to);
                if (l <= CONE_REFINE) {
                    int n = cone_crossed(CONE_REFINE, start + dir * u, start + dir * next, dir);
                    for (int i = 0; i < n && covered < CONE_FULL; i++) {
                        cone_take(covered, light, cone_met[i]);
                    }
                } else if (l == floor_level) {
                    float fc;
                    vec3 fl;
                    float flc;
                    vec3 fll;
                    cone_coarse(l, start + dir * (CONE_HALF * (u + next)), dir, false, fc, fl, flc, fll);
                    float seen = min(fc, 1.0 - covered);
                    if (seen > 0.0) {
                        light += fl * seen;
                        covered += seen;
                    }
                    // What lies past a back the axis went through is not seen.
                    covered += min(cone_back_crossed(l, start + dir * u, start + dir * next, dir), 1.0 - covered);
                }
                u = next;
                cone_steps += 1.0;
            }
        }
        done = to;
    }
    if (cone_emitters != 0u && covered < CONE_FULL) {
        cone_take_emitters(start, done, 1.0 - covered, light);
    }
}
