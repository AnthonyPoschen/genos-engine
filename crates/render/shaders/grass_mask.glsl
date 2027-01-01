// Even-odd fill with the same inward material fade as the circular brush.
// Work relative to the sampled point to retain precision on large maps.
float polygon_inset(vec2 point, uint start, uint end) {
    vec4 bounds = uintBitsToFloat(cover_index.nodes[end - 1u].links);
    if (any(lessThan(point, bounds.xy)) || any(greaterThan(point, bounds.zw))) return -1.;
    bool inside = false;
    float nearest = 1e30;
    uint count = end - start;
    uint groups = (count + 31u) / 32u;
    vec2 table = uintBitsToFloat(cover_index.nodes[start].links.xy);
    uint row = uint(clamp((point.y - table.x) * table.y, 0., 31.));
    for (uint block = 0u; block < groups; ++block) {
        uint mask;
        if (count < 16u) {
            mask = (1u << count) - 1u;
        } else {
            uint word = row * groups + block;
            mask = cover_index.nodes[start + 1u + word / 4u].links[word % 4u];
        }
        while (mask != 0u) {
            uint j = start + block * 32u + uint(findLSB(mask));
            mask &= mask - 1u;
            vec4 edge = cover_index.nodes[j].bounds_or_disc;
            vec2 a = edge.xy - point;
            vec2 b = edge.zw - point;
            vec2 d = b - a;
            vec2 p = a + d * clamp(-dot(a, d) / max(dot(d,d), 1e-20), 0., 1.);
            nearest = min(nearest, dot(p,p));
            if ((a.y > 0.) != (b.y > 0.) && ((a.x * d.y > a.y * d.x) == (d.y > 0.))) {
                inside = !inside;
            }
        }
    }
    return inside ? sqrt(nearest) : -sqrt(nearest);
}

// Match grass/terrain.rs at the world position used by the placement sampler.
float terrain_corner(uvec2 cell, uint seed) {
    uint h = (cell.x * 0x9e3779b9u) ^ (cell.y * 0x85ebca6bu) ^ seed; // visual noise: terrain variation must match the CPU placement sampler
    h = (h ^ (h >> 16)) * 0x7feb352du;
    h = (h ^ (h >> 15)) * 0x846ca68bu;
    h ^= h >> 16;
    return (dot(unpackUnorm4x8(h), vec4(255.)) - 510.) / 147.8;
}

float patch_noise(vec2 point, float size, uint seed) {
    vec2 p = point / size;
    uvec2 cell = uvec2(ivec2(floor(p)));
    vec2 t = smoothstep(vec2(0.), vec2(1.), fract(p));
    vec2 variance = t*t + (1.-t)*(1.-t);
    float a = mix(terrain_corner(cell, seed), terrain_corner(cell + uvec2(1,0), seed), t.x);
    float b = mix(terrain_corner(cell + uvec2(0,1), seed), terrain_corner(cell + 1u, seed), t.x);
    return mix(a,b,t.y) * inversesqrt(variance.x * variance.y);
}

float layer_score(GrassNode layer, vec2 point) {
    vec3 params = layer.bounds_or_disc.xyz;
    uint seed = layer.links.x;
    float n = patch_noise(point, params.y, seed);
    if (params.x < params.y) {
        n = (n + patch_noise(point, params.x, seed ^ 0xa511e9b3u)) * .70710678;
    }
    float variance = uintBitsToFloat(layer.links.z);
    if (variance > 0.) {
        float region = uintBitsToFloat(layer.links.w);
        float bias = patch_noise(point, region, seed ^ 0x713b4a25u);
        params.z *= max(.001, 1. + variance * clamp(.5 * bias, -1., 1.));
    }
    return log(1. + exp(-n * (1.5976 + .07056*n*n))) / params.z;
}

const float DIRT_KIND = -2.;
vec2 ground_weights(float kind) {
    if (kind < DIRT_KIND) return vec2(0.);
    return kind == DIRT_KIND ? vec2(0., 1.) : vec2(kind, 0.);
}

float filtered_patch(vec2 point, float footprint, float scale, uint seed) {
    if (footprint >= scale) return 0.;
    return patch_noise(point, scale, seed) * (1. - smoothstep(.2, 1., footprint / scale));
}

vec4 swatch(vec2 point, float footprint, uint first, float kind) {
    if (kind >= DIRT_KIND) return vec4(0.);
    GrassNode m = cover_index.nodes[first - uint(DIRT_KIND - kind)];
    vec3 low = m.bounds_or_disc.xyz;
    vec3 high = uintBitsToFloat(m.links.xyz);
    if (all(equal(low, high))) return vec4(low, 1.);
    float scale = m.bounds_or_disc.w;
    float stone = 1. - smoothstep(.5, .8, scale);
    float bed = filtered_patch(point, footprint, 6. * scale, 42731u);
    vec2 p = point + vec2(.31, -.21) * bed * scale;
    float field = filtered_patch(p, footprint, scale, 8017u);
    float value = .5 + .11 * bed + .14 * field;
    if (footprint < .46 * scale) {
        vec2 along = mat2(.8, .6, -.6, .8) * p;
        vec2 grain = along * mix(vec2(.65, 2.3), vec2(1.4, .88), stone);
        float chips = filtered_patch(grain, footprint, .26 * scale, 9218u);
        float seam = 1. - smoothstep(.04, .31, abs(field + .32 * chips));
        float resolved = 1. - smoothstep(.08, .46, footprint / scale);
        value += .14 * chips - stone * resolved * (.31 * seam - .04);
        value += .115 * filtered_patch(p, footprint, .074 * scale, 563u);
        value += .092 * filtered_patch(grain, footprint, .025 * scale, 773u);
    }
    return vec4(mix(low, high, clamp(value, 0., 1.)), 1.);
}

struct PatchMap {
    uvec2 layers;
    vec2 point;
    float litter;
    float relief;
    float wet;
    float runoff_weight;
};

uint edge_rule(uint end, uint row, uint column) {
    GrassNode rules = cover_index.nodes[end + row];
    uvec4 words = column < 8u ? floatBitsToUint(rules.bounds_or_disc) : rules.links;
    return (words[(column >> 1u) & 3u] >> ((column & 1u) * 16u)) & 65535u;
}

float patch_grain(vec2 point, uint seed) {
    return .51 * patch_noise(point, .36, seed ^ 21893u)
         + .28 * patch_noise(point, .105, seed ^ 3719u)
         + .12 * patch_noise(point, .035, seed ^ 8131u);
}

// Match terrain.rs. A patch chooses one terrain for the surface and its roots.
uint surface_layer(vec2 point, uint first, uint end, out uint runner, out float gap, out float litter) {
    float scores[16];
    uint row = 0u;
    runner = 0u;
    float best = 3.4e38;
    float second = 3.4e38;
    for (uint j = first; j < end; ++j) {
        float score = layer_score(cover_index.nodes[j], point);
        scores[j-first] = score;
        if (score < best) {
            runner = row;
            row = j - first;
            second = best;
            best = score;
        } else if (score < second) {
            runner = j - first;
            second = score;
        }
    }
    gap = (second - best) / max(second, 1e-20);
    uint selected = row;
    float strongest = 0.;
    GrassNode source = cover_index.nodes[first + row];
    litter = -1.;
    bool inside = source.bounds_or_disc.w == -1.;
    for (uint i = 0u; i < end - first; ++i) {
        if (i == row) continue;
        uint rule = edge_rule(end, row, i);
        if ((rule >> 14u) != 3u) continue;
        float width = float(rule & 16383u) / 16383.;
        if (width == 0.) continue;
        GrassNode other = cover_index.nodes[first + i];
        float distance = (scores[i] - best) / max(scores[i], 1e-20);
        // Keep the broad litter distribution independent of the root mask.
        if (inside != (other.bounds_or_disc.w == -1.)) {
            float reach = clamp(distance / width, 0., 1.);
            float amount = inside ? .5 + .5 * reach : .5 - .5 * reach;
            litter = inside && litter >= 0. ? min(litter, amount) : max(litter, amount);
        }
        if (distance >= width) continue;
        float t = distance / width;
        float grain = patch_grain(point, other.links.x) - patch_grain(point, source.links.x);
        float strength = grain * (1. - t * t) - t;
        if (strength > strongest) {
            strongest = strength;
            selected = i;
        }
    }
    if (selected != row) gap = 1.;
    return first + selected;
}

vec2 terrain_weights(vec2 point, uint first, uint end, float footprint, out vec3 canopy, out vec4 paint, out PatchMap patches) {
    uint column = 0u;
    float gap = 0.;
    float litter = -1.;
    uint index = first;
    if (end > first + 1u) index = surface_layer(point, first, end, column, gap, litter);
    patches = PatchMap(litter >= 0. ? uvec2(first, end) : uvec2(0), point, litter, 0., -1., 0.);
    GrassNode winner = cover_index.nodes[index];
    paint = swatch(point, footprint, first, winner.bounds_or_disc.w);
    if (paint.a > 0.) {
        GrassNode material = cover_index.nodes[first - uint(DIRT_KIND - winner.bounds_or_disc.w)];
        vec3 contrast = abs(material.bounds_or_disc.xyz - uintBitsToFloat(material.links.xyz));
        patches.relief = smoothstep(.0, .09, max(max(contrast.x, contrast.y), contrast.z));
    }
    vec2 ground = ground_weights(winner.bounds_or_disc.w);
    canopy = unpackUnorm4x8(winner.links.y).yzw;
    if (end == first + 1u || index == first + column) return ground;
    uint rule = edge_rule(end, index - first, column);
    if ((rule >> 14u) == 3u) return ground;
    GrassNode runner = cover_index.nodes[first + column];
    float width = float(rule & 16383u) / 16383.;
    if (gap >= width) return ground;

    float t = gap / width;
    uint pattern = rule >> 14u;
    float dust = 0.;
    if (pattern != 0u) {
        // Keep the roughness fixed in world space and shared on both sides.
        uint seed = winner.links.x ^ runner.links.x;
        float grain = patch_noise(point, .43, seed) + .6 * patch_noise(point, .12, seed ^ 3719u);
        if (pattern == 1u) {
            t += t * (1. - t) * grain * 1.65;
        } else {
            dust = (1. - smoothstep(0., 1., t)) * clamp(.56 + grain * .22, .12, .92);
        }
    }
    float blend = .5 * (1. - smoothstep(0., 1., t));
    canopy = mix(canopy, unpackUnorm4x8(runner.links.y).yzw, blend) * (1. - dust);
    paint = mix(paint, swatch(point, footprint, first, runner.bounds_or_disc.w), blend) * (1. - dust);
    vec2 surface = mix(ground, ground_weights(runner.bounds_or_disc.w), blend);
    return mix(surface, vec2(0., 1.), dust);
}

// A 9 m cell stores four samples on each axis including its shared rim.
// A bucket head and a collision link share each record with its tile data.
vec2 deposit_sample(uint row, int col) {
    uint code = row >> (8 * col);
    return vec2(code & 15u, (code >> 4u) & 15u) / 15.;
}
vec2 root_deposits(uint first, vec2 point) {
    ivec2 key = ivec2(floor(point / 9.));
    uint count = floatBitsToUint(cover_index.nodes[first].bounds_or_disc.z) - 1u;
    uint hash = uint(key.x) * 0x9e3779b1u ^ uint(key.y) * 0x85ebca77u;
    uint bucket = first + 1u + hash % count;
    uint link = floatBitsToUint(cover_index.nodes[bucket].bounds_or_disc.w);
    while (link != 0u) {
        GrassNode tile = cover_index.nodes[first + link];
        ivec2 k = floatBitsToInt(tile.bounds_or_disc.xy);
        if (all(equal(k,key))) {
            vec2 uv = clamp((point - vec2(key)*9.) / 3., vec2(0.), vec2(2.99999));
            ivec2 s = ivec2(uv);
            vec2 t = fract(uv);
            uint a = tile.links[s.y], b = tile.links[s.y+1];
            return mix(mix(deposit_sample(a,s.x), deposit_sample(a,s.x+1),t.x),
                       mix(deposit_sample(b,s.x), deposit_sample(b,s.x+1),t.x), t.y);
        }
        link = floatBitsToUint(tile.bounds_or_disc.z);
    }
    return vec2(0.);
}

// Matches the eight packed words per node in grass_cover/runoff.rs.
float moisture_sample(uint base, uint i) {
    GrassNode node = cover_index.nodes[base + i / 32u];
    uint k = (i / 4u) % 8u;
    uint word = k < 4u ? floatBitsToUint(node.bounds_or_disc[k]) : node.links[k - 4u];
    return float((word >> (8u * (i % 4u))) & 255u) / 255.;
}

float runoff_at(uint start, vec2 point) {
    vec4 header = cover_index.nodes[start].bounds_or_disc;
    vec2 uv = (point - header.xy) / header.z;
    if (any(lessThan(uv, vec2(0.))) || any(greaterThanEqual(uv, vec2(header.w - 1.)))) return -1.;
    uint stride = uint(header.w);
    uint i = uint(uv.x) + stride * uint(uv.y);
    vec2 t = fract(uv);
    uint base = start + 1u;
    return mix(mix(moisture_sample(base,i), moisture_sample(base,i+1u), t.x),
               mix(moisture_sample(base,i+stride), moisture_sample(base,i+stride+1u), t.x), t.y);
}

float grass_coverage(uint base, vec2 point, float footprint, float distance_m, out float turf, out float dirt, out vec3 canopy, out vec4 paint, out PatchMap patches) {
    patches = PatchMap(uvec2(0), point, 0., 0., -1., 0.);
    paint = vec4(0.);
    turf = 0.;
    dirt = 0.;
    bool legacy_litter = false;
    canopy = vec3(0.);
    uint node_len = uint(cover_index.nodes.length());
    if (base >= node_len) {
        return 0.0;
    }
    uint skip = cover_index.nodes[base].links.x;
    uint end = min(skip & 0x3fffffffu, node_len - base);
    uint newest = 0u;
    uint prior = 0u;
    uvec2 previous = uvec2(0);
    uvec2 current = uvec2(0);
    float previous_cover = 0.;
    float margin = 1.;
    float cover = 0.0;
    uint i = 0u;
    uint runoff = base + end;
    if ((skip & 0x40000000u) != 0u) {
        if ((skip & 0x80000000u) != 0u)
            runoff += floatBitsToUint(cover_index.nodes[runoff].bounds_or_disc.z);
        // A cached winner covers the entire cell and its maximum blend
        // fringe. Keep procedural weights, swatches and water per fragment.
        vec2 cell = floor((point - cover_index.nodes[runoff].bounds_or_disc.xy - 64.) / 4.);
        if (all(greaterThanEqual(cell, vec2(0.))) && all(lessThan(cell, vec2(64.)))) {
            uint id = uint(cell.y) * 64u + uint(cell.x);
            GrassNode tile = cover_index.nodes[runoff + 1u + 96u * 96u / 32u + id / 8u];
            uint hit = (id % 8u < 4u ? floatBitsToUint(tile.bounds_or_disc) : tile.links)[id % 4u];
            if (hit > 0u && hit <= end) {
                GrassNode winner = cover_index.nodes[base + hit - 1u];
                current = uvec2(base + (winner.links.x & 0x3fffffffu)) - uvec2(2u, 1u) * winner.links.z;
                cover = winner.bounds_or_disc.w;
                i = end;
            }
        }
    }
    while (i < end) {
        GrassNode node = cover_index.nodes[base + i];
        vec4 b = node.bounds_or_disc;
        uint next = node.links.x & 0x3fffffffu;
        if (node.links.y > (margin < 1. ? prior : newest) || (legacy_litter && turf > -1.)) {
            bool polygon = (node.links.w & 1u) != 0u;
            uint layers = (node.links.w & 2u) != 0u ? node.links.z : 0u;
            if (next == i + 1u || polygon || layers > 0u) {
                vec2 delta = point - b.xy;
                float distance2 = dot(delta, delta);
                if (distance2 <= b.z) {
                    float radius = sqrt(b.z);
                    float fringe = min(0.45 * radius, 6.0);
                    float inside = radius - sqrt(distance2);
                    if (polygon) {
                        inside = polygon_inset(point, base + i + 1u, base + next - 2u * layers - ((node.links.w >> 2u) & 63u));
                        if (inside < 0.) {
                            i = next;
                            continue;
                        }
                    }
                    uvec2 range = uvec2(base + next) - uvec2(2u, 1u) * layers;
                    if (node.links.y > newest) {
                        prior = newest;
                        previous = current;
                        previous_cover = cover;
                        current = range;
                        margin = 1.;
                    } else if (node.links.y > prior) {
                        prior = node.links.y;
                        previous = range;
                        previous_cover = b.w;
                    }
                    if (layers > 0u) {
                        if (node.links.y > newest) {
                            margin = smoothstep(0., min(fringe,.3), inside);
                            if (layers > 1u && inside < fringe) {
                                float reach = inside / fringe;
                                float drift = .27 * filtered_patch(point, footprint, 3.7, 951u)
                                            + .18 * filtered_patch(point, footprint, .83, 187u)
                                            + .09 * filtered_patch(point, footprint, .18, 3761u);
                                margin = smoothstep(0., 1., reach + reach * (1. - reach) * 3. * drift);
                            }
                            newest = node.links.y;
                            cover = b.w;
                            legacy_litter = false;
                        }
                        i = next;
                        continue;
                    }
                    float kind = uintBitsToFloat(node.links.z);
                    float material = kind * smoothstep(0., min(fringe, kind < 0. ? 1.6 : .18), inside);
                    // Overlapping leaf-fall stamps share a continuous floor.
                    if (legacy_litter && kind < 0.) material = min(turf, material);
                    if (node.links.y > newest) {
                        cover = b.w * smoothstep(0.0, fringe, inside);
                        canopy = unpackUnorm4x8(node.links.w).yzw * smoothstep(0., min(fringe, .3), inside);
                        turf = material;
                        paint = vec4(0.);
                        dirt = 0.;
                        patches.layers = uvec2(0);
                        legacy_litter = kind < 0.;
                        newest = node.links.y;
                    } else if (kind < 0.) {
                        turf = material;
                    }
                }
            } else if (all(greaterThanEqual(point, b.xy)) && all(lessThanEqual(point, b.zw))) {
                next = i + 1u;
            }
        }
        i = next;
    }
    if (current.y == current.x) return cover;
    vec2 weights = terrain_weights(point, current.x, current.y, footprint, canopy, paint, patches);
    if (margin < 1.) {
        vec2 under = vec2(0.);
        vec3 crowns = vec3(0.);
        vec4 tint = vec4(0.);
        PatchMap bed = PatchMap(uvec2(0), point, 0., 0., -1., 0.);
        if (previous.y > previous.x) {
            under = terrain_weights(point, previous.x, previous.y, footprint, crowns, tint, bed);
        }
        cover = mix(previous_cover, cover, margin);
        weights = mix(under, weights, margin);
        canopy = mix(crowns, canopy, margin);
        paint = mix(tint, paint, margin);
        float litter = mix(max(0., bed.litter), max(0., patches.litter), margin);
        float relief = mix(bed.relief, patches.relief, margin);
        if (bed.litter * (1. - margin) > patches.litter * margin) patches = bed;
        patches.litter = litter;
        patches.relief = relief;
    }
    // Preserve the underlying floor and the trail overlay. The camera
    // never determines which roots contribute to the overlapping bed.
    if ((skip & 0x80000000u) != 0u && footprint < 5.) {
        vec2 bed = root_deposits(base + end, point) * (1. - smoothstep(1., 5., footprint));
        float grain = filtered_patch(point, footprint, .58, 52841u);
        float leaf = clamp(bed.x * (1. + .43 * grain), 0., .87);
        float grit = clamp(bed.y * (1. + .67 * grain), 0., .85);
        vec3 humus = vec3(.058,.034,.016) * (1. + .32 * grain);
        vec3 chips = vec3(.144,.111,.084) * (1. + .65 * grain);
        paint = mix(paint, vec4(humus, 1.), .58 * leaf);
        paint = mix(paint, vec4(chips, 1.), grit);
        weights *= (1. - .58 * leaf) * (1. - grit);
        patches.litter = mix(max(0.,patches.litter), 1., leaf) * (1. - grit);
    }
    if ((skip & 0x40000000u) != 0u && distance_m < 72.) {
        patches.wet = runoff_at(runoff, point);
        patches.runoff_weight = 1. - smoothstep(42., 72., distance_m);
    }
    turf = weights.x;
    dirt = weights.y;
    return cover;
}
