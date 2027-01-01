// Even-odd fill with the same inward material fade as the circular brush.
// Work relative to the sampled point to retain precision on large maps.
float polygon_inset(vec2 point, uint start, uint end) {
    bool inside = false;
    float nearest = 1e30;
    for (uint j = start; j < end; ++j) {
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

// Premultiply so either side of a seam can be a procedural swatch.
vec4 swatch(vec2 point, float footprint, uint first, float kind) {
    if (kind >= DIRT_KIND) return vec4(0.);
    GrassNode m = cover_index.nodes[first - uint(DIRT_KIND - kind)];
    float scale = m.bounds_or_disc.w;
    float value = .5;
    for (uint octave = 0u; octave < 3u; ++octave) {
        if (footprint >= scale) break;
        float grain = patch_noise(point, scale, 0x8e93bc61u + octave);
        value += (.2 - .045 * float(octave)) * grain * (1. - smoothstep(.25, 1., footprint / scale));
        scale *= .21;
    }
    return vec4(mix(m.bounds_or_disc.xyz, uintBitsToFloat(m.links.xyz), clamp(value, 0., 1.)), 1.);
}

struct PatchMap {
    uvec2 layers;
    vec2 point;
    float litter;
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
    patches = PatchMap(litter >= 0. ? uvec2(first, end) : uvec2(0), point, litter);
    GrassNode winner = cover_index.nodes[index];
    paint = swatch(point, footprint, first, winner.bounds_or_disc.w);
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

float grass_coverage(uint base, vec2 point, float footprint, out float turf, out float dirt, out vec3 canopy, out vec4 paint, out PatchMap patches) {
    patches = PatchMap(uvec2(0), point, 0.);
    paint = vec4(0.);
    turf = 0.;
    dirt = 0.;
    bool legacy_litter = false;
    canopy = vec3(0.);
    uint node_len = uint(cover_index.nodes.length());
    if (base >= node_len) {
        return 0.0;
    }
    uint end = min(cover_index.nodes[base].links.x, node_len - base);
    uint newest = 0u;
    float cover = 0.0;
    uint i = 0u;
    while (i < end) {
        GrassNode node = cover_index.nodes[base + i];
        vec4 b = node.bounds_or_disc;
        uint next = node.links.x;
        if (node.links.y > newest || (legacy_litter && turf > -1.)) {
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
                    if (layers > 0u) {
                        if (node.links.y > newest) {
                            vec2 weights = terrain_weights(point, base + next - 2u * layers, base + next - layers, footprint, canopy, paint, patches);
                            float fade = smoothstep(0., min(fringe, .3), inside);
                            turf = weights.x * fade;
                            dirt = weights.y * fade;
                            paint *= fade;
                            canopy *= fade;
                            cover = b.w * fade;
                            newest = node.links.y;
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
    return cover;
}
