#include "cone_landscape_lamps.glsl"
#define CONE_GATHER_STARTS
#include "landscape_sun.glsl"
#include "cone_beams.glsl"
#include "cone_beam_bounce.glsl"
// Cone-traced cascades: the probe light a pixel gathers. Included by the
// gather pass (cone_shade.comp, a share of the pixels) and the fill pass
// (cone_fill.comp, the pixels the resolve found no match for), after
// lighting_common.glsl and cone_common.glsl.

// The irradiance a pixel at `pos` facing `n` reads from the voxel-layer
// probes of level `lod` around it.
// The debug views' red and grey.
const float CONE_VIEW_RED = 4.0;
const float CONE_VIEW_GREY = 0.25;

// What the last level_irradiance read, for the debug views: its probes'
// total weight, and the share of the directions facing the pixel that held
// no light.
// First derivative of irradiance luminance with respect to the shading
// normal. The fill pass consumes only the exact integral and drops this.
vec3 shade_gradient = vec3(0.0);
float shade_weight = 0.0;
float shade_dark = 0.0;
float shade_sight_ratio = 0.0;
const float CONE_SIGHT_GOOD = 0.25;
const float CONE_SIGHT_BAD = 2.0;

// The pick's record of the probes of one level: for each candidate in the
// hash, its directions with no light, its lit ones and its mean radiance.
void pick_probes(uint at, int lod, ivec3 own, int count) {
    cwork.w[at] = uint(lod);
    cwork.w[at + 1u] = uint(count);
    cwork.w[at + 2u] = uint(own.x);
    cwork.w[at + 3u] = uint(own.y);
    cwork.w[at + 4u] = uint(own.z);
    cwork.w[at + 6u] = 1u;
    uint dirs = cone_dirs(0);
    for (uint k = 0u; k < 8u; k++) {
        uint r = at + 8u + k * CONE_PICK_PROBE;
        uint probe = cwork.w[r + 1u];
        if ((cwork.w[r] & 1u) == 0u || probe >= cone_cap(0)) {
            continue;
        }
        uint dark = 0u;
        uint lit = 0u;
        float luma = 0.0;
        float open = 0.0;
        float out_luma = 0.0;
        float out_dirs = 0.0;
        vec3 way = cone_axis(cone_key_face(cwork.w[cone_probe(0, probe)]));
        for (uint bin = 0u; bin < dirs; bin++) {
            vec3 l;
            float th;
            vec3 m;
            bool filled = cone_get(cone_merged_at(0, probe, bin), l, th, m);
            float y = dot(l, CONE_LUMA);
            open += filled ? th : 0.0;
            if (dot(cone_bin_dir(bin, cone_theta(0)), way) > 0.0) {
                out_luma += filled ? y : 0.0;
                out_dirs += 1.0;
            }
            if (filled && y > 0.0) {
                lit++;
                luma += y;
            } else {
                dark++;
            }
        }
        // The pixel's own probe: each of its first CONE_PICK_DIRS cones'
        // way, light and share that passes (cone_pick's own_dirs).
        if ((cwork.w[r] & 4u) != 0u) {
            uint up = CONE_PICK_UP_AT + (at == CONE_PICK + CONE_PICK_HEAD ? 0u : 32u);
            uint pr = cone_probe(0, probe);
            for (uint j = 0u; j < 8u; j++) {
                uint q = cwork.w[pr + 20u + j];
                bool real = q != CONE_NO_BRICK && q < cone_cap(1);
                vec2 pair = unpackHalf2x16(cwork.w[pr + 28u + j / 2u]);
                vec3 s = real ? cone_word3(cone_probe(1, q) + 8u) : vec3(0.0);
                cwork.w[up + 4u * j] = floatBitsToUint(s.x);
                cwork.w[up + 4u * j + 1u] = floatBitsToUint(s.y);
                cwork.w[up + 4u * j + 2u] = floatBitsToUint(s.z);
                cwork.w[up + 4u * j + 3u] = floatBitsToUint(real ? ((j % 2u) == 0u ? pair.x : pair.y) : -1.0);
            }
            uint block = CONE_PICK_DIRS_AT + (at == CONE_PICK + CONE_PICK_HEAD ? 0u : 2u * CONE_PICK_DIRS);
            for (uint bin = 0u; bin < min(dirs, CONE_PICK_DIRS); bin++) {
                vec3 l;
                float th;
                vec3 m;
                bool filled = cone_get(cone_merged_at(0, probe, bin), l, th, m);
                cwork.w[block + 2u * bin] = packHalf2x16(vec2(filled ? dot(l, CONE_LUMA) : -1.0, th));
                cwork.w[block + 2u * bin + 1u] = packSnorm4x8(vec4(cone_bin_dir(bin, cone_theta(0)), 0.0));
            }
        }
        cwork.w[r + 4u] = dark;
        cwork.w[r + 5u] = floatBitsToUint(luma / float(dirs));
        cwork.w[r + 9u] = lit;
        cwork.w[r + 10u] = floatBitsToUint(open / float(dirs));
        cwork.w[r + 11u] = floatBitsToUint(out_luma / max(out_dirs, 1.0));
    }
}

// The lamps a compact scene takes from its probes: each lamp's
// index plus one and the share of it they see (their rays' shares,
// cone_lamp.comp, by the probes' weights). The first CONE_PIXEL_LAMPS met.
uint gather_lamp[CONE_PIXEL_LAMPS];
float gather_seen[CONE_PIXEL_LAMPS];
void gather_lamps_clear() {
    for (uint k = 0u; k < CONE_PIXEL_LAMPS; k++) {
        gather_lamp[k] = 0u;
        gather_seen[k] = 0.0;
    }
}
void gather_lamp_add(uint id, float share) {
    for (uint k = 0u; k < CONE_PIXEL_LAMPS; k++) {
        if (gather_lamp[k] == 0u || gather_lamp[k] == id) {
            gather_lamp[k] = id;
            gather_seen[k] += share;
            return;
        }
    }
}

void gather_landscape_lamps(vec3 from, vec3 normal, bool two_sided) {
    uint reserve;
    uvec4 ids = landscape_lamp_candidates(from, normal, two_sided, true, reserve);
    uint next = 0u;
    // Only spend a fifth ray if all four stronger lamps failed visibility.
    // The fallback uses today's lamp grid, geometry and moving blockers.
    for (uint k = 0u; k <= CONE_PIXEL_LAMPS; ++k) {
        bool retry = k == CONE_PIXEL_LAMPS;
        if (retry && next != 0u) break;
        uint id = retry ? reserve : ids[k];
        if (id == 0u) break;
        Lamp lamp = scene_lamp(id - 1u);
        float seen = 1.0;
        if (!cone_shadow_off()) {
            vec3 target = lamp.pos.xyz;
            if (scene.occ_count != 0u && cone_segment_blocked(from, target)) continue;
            vec3 ray = target - from;
            float dist = max(length(ray), CONE_TINY);
            vec3 dir = ray / dist;
            vec3 receiver = from;
            // Sample just inside the visible edge of a raised strip. A ray
            // on its very tip can clear the next strip by less than a pixel.
            const float WALL_MAX_UP = 0.5;
            const float WALL_MIN_FACING = 0.25;
            const float WALL_MAX_INSET = 0.015;
            const float WALL_SIDE_BLEND_PER_METRE = 4.0;
            if (abs(normal.y) < WALL_MAX_UP && dot(normal, dir) > WALL_MIN_FACING) {
                vec3 across = vec3(normal.z, 0.0, -normal.x);
                vec3 view = from - scene.eye.xyz;
                // A thin ridge can occlude just one sample of the coarse
                // shadow grid and darken a whole column as the camera moves.
                // Move the visibility test beyond shallow relief once the
                // grid can no longer resolve it. Keep close contacts intact.
                const float RELIEF_START = 0.02;
                const float RELIEF_END = 0.08;
                const float RELIEF_LIFT = 0.04;
                float half_pixel = length(view) * scene.view_right.w / float(pc.dims.y);
                float footprint = pc.lamp.w > 1u ? CONE_HALVES * half_pixel * float(pc.lamp.w) : 0.0;
                float coarse = smoothstep(RELIEF_START, RELIEF_END, footprint);
                receiver += normal * (RELIEF_LIFT * coarse);
                // A side face narrower than the sample spacing should
                // not alternate between seeing a bulb and the next rib.
                const float COARSE_MAX_INSET = 0.065;
                const float FRONT_MAX_INSET = 0.045;
                const float SIDE_START = 0.15;
                const float SIDE_FULL = 0.35;
                float side = smoothstep(SIDE_START, SIDE_FULL, abs(dot(across, normalize(view))));
                float inset = mix(min(CONE_HALF * footprint, FRONT_MAX_INSET),
                                  min(footprint, COARSE_MAX_INSET), side);
                float radius = mix(min(half_pixel, WALL_MAX_INSET), inset, coarse);
                float offset = clamp(dot(across, view) * WALL_SIDE_BLEND_PER_METRE, -1.0, 1.0) * radius;
                if (offset * dot(across, dir) >= 0.0) receiver += across * offset;
            }
            seen = cone_moving_visibility(from, normal, dir, true, dist);
            if (seen <= 0.0) continue;
            seen *= landscape_lamp_visibility(id - 1u, receiver, target, id - 1u < cone_map_lamps());
            if (seen <= 0.0) continue;
        }
        gather_lamp[next] = id;
        gather_seen[next++] = seen;
    }
}

// `share` is this level's part of the pixel's light (its blend weight).
vec3 level_irradiance(int lod, vec3 pos, vec3 n, float share) {
    uint probes[8];
    float weights[8];
    ivec3 own = cone_cell(pos, n, cone_spacing(lod, 0));
    int count = cone_weights(0, lod, cone_face(n), pos, (pc.lamp.x & 2u) != 0u, pos + n * CONE_SURFACE_LIFT, own, probes, weights);
    shade_sight_ratio = cone_sight_tested > 0.0 ? cone_sight_blocked / cone_sight_tested : 0.0;
    if (cone_pick_at != 0u) {
        pick_probes(cone_pick_at, lod, own, count);
    }
    shade_weight = 0.0;
    for (int k = 0; k < count; k++) {
        shade_weight += weights[k];
    }
    // Each lamp's share seen, over the probes read.
    float inv_shade_w = shade_weight > 0.0 ? share / shade_weight : 0.0;
    for (int k = 0; k < count && inv_shade_w > 0.0 && !landscape_rank_lamps(); k++) {
        uint list = cone_targets_of(0, probes[k]);
        uint seen = cone_seen_of(probes[k]);
        float pw = inv_shade_w * weights[k];
        for (uint t = 0u; t < CONE_TARGETS; t++) {
            uint id = cwork.w[list + t];
            if (id == 0u) {
                break;
            }
            gather_lamp_add(id, pw * uintBitsToFloat(cwork.w[seen + t]));
        }
    }
    // Keep the lamp list for direct lighting. If a solid blocks every
    // path, normalizing the tiny fallback weights gives the hidden probes
    // full strength again. Only the mesh skin needs that fallback.
    if (cone_sight_tested > 0.0 && cone_sight_solid == cone_sight_tested) {
        shade_dark = 1.0;
        return vec3(0.0);
    }
    // The small fallback for the mesh skin also gave blocked floor
    // probes a vote at wall seams, even when other probes were visible.
    if (cone_hidden_probes != 0u) {
        for (int k = 0; k < count; k++) {
            if ((cone_hidden_probes & (1u << k)) != 0u) {
                weights[k] = 0.0;
            }
        }
    }
    float faced = 0.0;
    float unlit = 0.0;
    uint theta = cone_theta(0);
    uint dirs = cone_dirs(0);
    uint merged_base = cwork.w[CONE_MERGED_LAYOUT];
    vec3 sum = vec3(0.0);
    vec3 incident = vec3(0.0);
    vec3 support = vec3(0.0);
    float weight = 0.0;
    for (uint bin = 0u; bin < dirs; bin++) {
        vec3 d = cone_bin_dir(bin, theta);
        float cosine = dot(d, n);
        if (cosine <= 0.0) {
            continue;
        }
        vec3 v = vec3(0.0);
        vec3 m = vec3(0.0);
        float wsum = 0.0;
        for (int k = 0; k < count; k++) {
            vec3 l;
            float th;
            vec3 mm;
            if (cone_get(merged_base + (probes[k] * dirs + bin) * CONE_CONE_WORDS, l, th, mm)) {
                v += l * weights[k];
                m += mm * weights[k];
                wsum += weights[k];
            }
        }
        faced += 1.0;
        if (wsum <= 0.0 || dot(v, CONE_LUMA) <= 0.0) {
            unlit += 1.0;
        }
        if (wsum <= 0.0) {
            continue;
        }
        v /= wsum;
        m /= wsum;
        // The light's own cosine when it is known (the bin mean cosine).
        float held = length(m);
        float y = dot(v, CONE_LUMA);
        float lit = cosine;
        vec3 axis = d;
        if (held > CONE_TINIER && y > CONE_TINIER) {
            float spread = min(held / y, 1.0);
            vec3 mean = m / held;
            float facing = dot(mean, n);
            lit = max(facing, 0.0) * spread + cosine * (1.0 - spread);
            axis = (facing > 0.0 ? mean * spread : vec3(0.0)) + d * (1.0 - spread);
        }
        incident += y * axis;
        support += d;
        sum += v * lit;
        weight += cosine;
    }
    shade_dark = faced > 0.0 ? unlit / faced : 1.0;
    if (weight <= 0.0) return vec3(0.0);
    // Differentiate the denominator too. Uniform illumination must be
    // independent of normal and the gradient tangent to the sample.
    shade_gradient += (incident - support * (dot(sum, CONE_LUMA) / weight)) * (share * CONE_PI / weight);
    return sum * (CONE_PI / weight);
}

#include "cone_landscape.glsl"

vec4 land_read(vec3 local, vec3 pos, vec3 n, int ax) {
    vec2 uv = land_uv(local,ax) / land_step() - CONE_HALF;
    ivec2 base = ivec2(floor(uv));
    vec2 f = fract(uv);
    vec3 sum = vec3(0.0);
    float weight = 0.0;
    for (int i=0;i<4;i++) {
        ivec2 offset = ivec2(i&1,i>>1);
        uint id = land_match(base+offset,ax,pos,n);
        if (id != 0u) {
            vec2 w = mix(1.0-f,f,vec2(offset));
            weight += w.x*w.y;
            sum += w.x*w.y*lighting_unpack_rgb9e5(land_word(land_values(id)+3u));
        }
    }
    return vec4(sum,weight);
}

// A narrow trim may not cover a sample centre. Look up the light on
// surfaces bordering the same patch of air. A sample facing away from
// that point or separated by a clipping plane cannot contribute.
vec4 land_detail(vec3 local, vec3 pos, vec3 n) {
    const float DETAIL_LIFT_STEPS = 0.25;
    const float DETAIL_RADIUS_SQUARED_STEPS = 2.0;
    const float DETAIL_MIN_WEIGHT = 0.25;
    float lift_distance = DETAIL_LIFT_STEPS * land_step();
    float radius_squared = DETAIL_RADIUS_SQUARED_STEPS * land_step() * land_step();
    vec3 lift = n * lift_distance;
    vec4 light = vec4(0.0);
    for (uint side=0u; side<6u; ++side) {
        vec2 cell = land_uv(local+lift,int(side/2u))/land_step();
        ivec2 base = ivec2(floor(cell-CONE_HALF));
        for (int corner=0;corner<4;corner++) {
            uint id = land_column(base+ivec2(corner&1,corner>>1),side);
            while (id != 0u) {
                uint point = land_point(id);
                vec3 d = pos-land_vec(point)+lift;
                vec3 face = land_vec(point+3u);
                float weight = 1.0 - dot(d,d)/radius_squared;
                // The side of flush trim can round just behind the adjoining wall.
                bool tangent = abs(dot(n,face)) < LAND_SIDE_TOLERANCE;
                float behind = tangent ? LAND_PLANE_TOLERANCE : 0.0;
                if (weight > 0.0 && dot(d,face) > -behind && land_connected(id,d)) {
                    float align = max(dot(n,face),0.0);
                    vec3 incident = lighting_unpack_rgb9e5(land_word(land_values(id)+3u));
                    light += vec4(incident,1.0)*weight*(DETAIL_MIN_WEIGHT+align);
                }
                id = land_next(point);
            }
        }
    }
    return light;
}

vec4 land_sample(vec3 pos, vec3 n, float near_weight) {
    if (land_base() == 0u) return vec4(0.0);
    vec3 local = pos - land_vec(land_base());
    float width = float(land_side()) * land_step();
    vec3 edge = min(local, vec3(width) - local);
    float radius = uintBitsToFloat(land_word(land_base()+6u));
    // Negative values encode the legacy inset of the retained box.
    edge += min(radius, 0.0);
    float margin = min(edge.x, min(edge.y, edge.z));
    const float LAND_FADE = 6.0;
    float fade = smoothstep(0.0, LAND_FADE, margin);
    if (radius > 0.0) {
        // A crowded local grid keeps the nearest surfaces. Tie the broad
        // blend to the eye so replacing the grid cannot move it across
        // the receiver. Leave room for two filter taps and interpolation.
        const float FILTER_MARGIN_STEPS = 3.0;
        margin = min(margin, radius - length(local - vec3(width * CONE_HALF)));
        fade = min(near_weight, smoothstep(0.0, FILTER_MARGIN_STEPS * land_step(), margin));
    }
    if (fade == 0.0) return vec4(0.0);
    int ax = land_axis(n);
    vec4 light = land_read(local,pos,n,ax);
    int alternate = land_alternate(n,ax);
    if (alternate != ax && light.w == 0.0) light = land_read(local,pos,n,alternate);
    if (light.w == 0.0) light = land_detail(local,pos,n);
    return light.w > 0.0 ? vec4(light.rgb/light.w,fade) : vec4(0.0);
}

vec4 landscape_irradiance(vec3 pos, vec3 n) {
    if ((pc.lamp.x & (1u << 25u)) == 0u || !cone_bounce_on()) return vec4(0.0);
    land_level = 0u;
    vec3 delta = abs(scene.eye.xyz-pos);
    float distance_to_eye = max(delta.x,max(delta.y,delta.z));
    const float NEAR_FADE_START = 6.0;
    const float NEAR_FADE_END = 12.0;
    float near_weight = 1.0-smoothstep(NEAR_FADE_START,NEAR_FADE_END,distance_to_eye);
    vec4 detail = land_sample(pos, n, near_weight);
    if (detail.w == 1.0 && near_weight == 1.0) return detail;
    uint table = land_regions();
    uint count = ccoarse.cw[table];
    const float REGION_HALF_EXTENT = 128.0;
    float nearest = REGION_HALF_EXTENT;
    uint selected = 0u;
    for (uint level=1u;level<=count;level++) {
        uint at = ccoarse.cw[table+level];
        land_level = level;
        vec3 offset = abs(pos-land_vec(at)-vec3(REGION_HALF_EXTENT));
        float extent = max(offset.x,max(offset.y,offset.z));
        if (extent < nearest) {
            nearest = extent;
            selected = level;
        }
    }
    land_level = selected;
    vec4 distant = selected == 0u ? vec4(0.0) : land_sample(pos, n, 1.0);
    float weight = mix(detail.w,min(near_weight,detail.w),distant.w);
    return mix(vec4(distant.rgb * distant.w, distant.w), vec4(detail.rgb, 1.0), weight);
}

// The probe light of the surface at `pixel` (`pos`, facing `n`): the
// irradiance of the voxel-layer probes about it, at its level and, in a
// blend band, the one under it; or, with a debug view on
// (cone_cascades.view), that view's colour. When `pick` and the pixel is the
// picked one (push dims.w, its index plus one), what it reads goes to the
// work buffer for cone_pick.
vec3 cone_pixel_gather(uint pixel, vec3 pos, vec3 n, vec3 surface_n, bool two_sided, bool pick) {
    int lo;
    int hi;
    float w_hi;
    bool picked = pick && pc.dims.w != 0u && pixel + 1u == pc.dims.w;
    vec4 landscape = landscape_irradiance(pos, surface_n);
    bool probes = landscape.w < 1.0 || !landscape_rank_lamps() || picked || cone_probe_view();
    if (probes) cone_pixel_levels(pos, lo, hi, w_hi);
    if (picked) {
        for (uint k = 1u; k < CONE_PICK_HEAD + 2u * CONE_PICK_LEVEL; k++) {
            cwork.w[CONE_PICK + k] = 0u;
        }
        cwork.w[CONE_PICK + 1u] = uint(lo);
        cwork.w[CONE_PICK + 2u] = uint(hi);
        cwork.w[CONE_PICK + 3u] = floatBitsToUint(w_hi);
        cone_put3(CONE_PICK + 4u, pos);
        cone_put3(CONE_PICK + 7u, n);
        cwork.w[CONE_PICK + 10u] = uint(cone_face(n));
        cone_pick_at = CONE_PICK + CONE_PICK_HEAD;
    }
    bool two = probes && lo != hi && w_hi < 1.0;
    gather_lamps_clear();
    vec3 irradiance = probes ? level_irradiance(hi, pos, n, two ? w_hi : 1.0) : vec3(0.0);
    float read_weight = shade_weight;
    float least_weight = shade_weight;
    float dark = shade_dark;
    float sight_ratio = shade_sight_ratio;
    if (probes && two) {
        if (picked) {
            cone_pick_at = CONE_PICK + CONE_PICK_HEAD + CONE_PICK_LEVEL;
        }
        irradiance = mix(level_irradiance(lo, pos, n, 1.0 - w_hi), irradiance, w_hi);
        read_weight = mix(shade_weight, read_weight, w_hi);
        least_weight = min(least_weight, shade_weight);
        dark = mix(shade_dark, dark, w_hi);
        sight_ratio = mix(shade_sight_ratio, sight_ratio, w_hi);
    }
    // Keep the wall test at the shared gather sample. Probes alone may
    // straddle the wall, and a lamp map can restore a zero visibility.
    if (landscape_rank_lamps() && cone_direct_lamps_on()) {
        gather_landscape_lamps(pos + surface_n * CONE_SURFACE_LIFT, surface_n, two_sided);
    } else if (mesh_field.words[4] != 0u && cone_direct_lamps_on() && !cone_shadow_off()) {
        vec3 from = pos + surface_n * CONE_SURFACE_LIFT;
        uint next = 0u;
        for (uint k = 0u; k < CONE_PIXEL_LAMPS && gather_lamp[k] != 0u; ++k) {
            uint id = gather_lamp[k];
            Lamp lamp = scene_lamp(id - 1u);
            bool mapped = id - 1u < cone_map_lamps();
            if ((!mapped && gather_seen[k] <= 0.0) || !lamp_reaches(lamp, from)) continue;
            float visibility = landscape_lamp_visibility(from, lamp.pos.xyz, mapped);
            if (visibility <= 0.0) continue;
            gather_lamp[next] = id;
            gather_seen[next++] = gather_seen[k] * visibility;
        }
        if (next < CONE_PIXEL_LAMPS) gather_lamp[next] = 0u;
    }
    shade_gradient *= 1.0 - landscape.w;
    irradiance = landscape.rgb + irradiance * (1.0 - landscape.w);
    if (cone_bounce_on() && beam_count() != 0u && cone_view() != CONE_VIEW_DIRECT) {
        irradiance += beam_bounce(pos, n, surface_n, two_sided);
    }
    cone_pick_at = 0u;
    if (picked) {
        cone_put3(CONE_PICK + 12u, irradiance);
        cwork.w[CONE_PICK + 11u] = floatBitsToUint(field_sun(pos, n));
        cwork.w[CONE_PICK] = pixel + 1u;
    }
    uint view = cone_view();
    if (view == CONE_VIEW_COVERAGE) {
        return least_weight <= 0.0 ? vec3(CONE_VIEW_RED, 0.0, 0.0) : (least_weight <= CONE_PASS_FLOOR ? vec3(CONE_VIEW_RED, CONE_VIEW_RED, 0.0) : vec3(read_weight));
    }
    if (view == CONE_VIEW_DARK) {
        return mix(vec3(CONE_VIEW_GREY), vec3(CONE_VIEW_RED, 0.0, 0.0), dark);
    }
    if (view == CONE_VIEW_SIGHT_FAIL) {
        return mix(vec3(0.0, CONE_SIGHT_GOOD, 0.0), vec3(CONE_SIGHT_BAD, 0.0, 0.0), sight_ratio);
    }
    return irradiance;
}
