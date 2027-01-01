#version 450
// GI G-buffer (lighting_gpu.rs): the scene's surfaces, one record per pixel, for the
// GI compute passes. Same vertices (gbuffer.vert) and depth prepass as the picture; early
// depth tests so only the surface the pixel shows writes its record.
//
// Record (6 uints, gbuffer_layout.glsl): distance, octahedral normal, albedo plus
// occlusion and a two-sided flag, emission (the light pass overwrites it with direct light),
// roughness/metallic/material flags, then object / bone id.
//
// Particle cards, fog cards and unlit quads are not in GI yet: they discard.
#extension GL_GOOGLE_include_directive : require
#extension GL_EXT_control_flow_attributes : require
#include "curvature.glsl"
layout(early_fragment_tests) in;

layout(location = 0) in vec3 v_pos;
layout(location = 1) in vec3 v_albedo;
layout(location = 2) in vec3 v_normal;
layout(location = 3) in float v_shade;
layout(location = 4) in vec2 v_uv;
layout(location = 5) flat in uint v_emit;
layout(location = 6) flat in vec4 v_atlas;
layout(location = 7) flat in vec4 v_normal_atlas;
layout(location = 8) flat in float v_cutoff;
layout(location = 9) flat in float v_rough;
layout(location = 10) flat in float v_metal;
layout(location = 11) flat in uint v_mat;
layout(location = 12) flat in uint v_object_id;
layout(location = 13) flat in uint v_grass_cover;
layout(location = 14) in vec2 v_occlusion_uv;
layout(location = 15) flat in vec4 v_occlusion_rect;
layout(location = 16) in vec3 v_displacement;
layout(location = 0) out vec4 out_color;

#define GENOS_TERRAIN_BEACH
#include "scene_data.glsl"
#include "scene_rays.glsl"
#include "weather_surface.glsl"
#include "beach.glsl"
#include "lighting_pack.glsl"
#include "material_atlas.glsl"
#include "material_moments.glsl"
#include "gbuffer_layout.glsl"
#include "scope_portal.glsl"

const float PROJECTOR_SURFACE_BIAS = 0.004;
const float PROJECTOR_EDGE_WIDTH = 0.6;
const float PROJECTOR_FADE_START = 0.6;
const float PROJECTOR_FALLOFF = 0.12;
const float PROJECTOR_FOCUS_MIN = 0.004;
const float PROJECTOR_FOCUS_MAX = 0.04;
const float PROJECTOR_BASE_GAIN = 0.22;
const float PROJECTOR_CORE_GAIN = 0.78;

vec3 projector_light(vec3 world, vec3 n, vec3 albedo, bool two_sided) {
    uint list = floatBitsToUint(scene.lamp_grid.w);
    vec3 light = vec3(0.0);
    [[dont_unroll]] for (uint i = 0u; i < (list & 3u); ++i) {
        uint start = (list >> 2u) + i * 3u;
        vec4 source = uintBitsToFloat(scene.tail[start]);
        vec4 axis = uintBitsToFloat(scene.tail[start + 1u]);
        vec4 tint = uintBitsToFloat(scene.tail[start + 2u]);
        vec3 ray = world - source.xyz;
        float depth = dot(ray, axis.xyz);
        if (!(depth > 0.0 && depth < source.w)) continue;
        float radius = axis.w + depth * tint.w;
        vec3 off_axis = ray - depth * axis.xyz;
        float d2 = dot(off_axis, off_axis);
        if (!(radius > 0.0 && d2 < radius * radius)) continue;
        float facing = dot(n, -normalize(ray));
        if (!two_sided && facing <= 0.0) continue;
        if (scene_segment_blocked(source.xyz, world + sign(facing) * n * PROJECTOR_SURFACE_BIAS)) continue;
        float profile = 1.0 - sqrt(d2) / radius;
        float edge = smoothstep(0.0, PROJECTOR_EDGE_WIDTH, profile);
        float reach = 1.0 - smoothstep(PROJECTOR_FADE_START, 1.0, depth / source.w);
        float falloff = 1.0 / (1.0 + PROJECTOR_FALLOFF * radius * radius);
        float focus = 1.0 - smoothstep(PROJECTOR_FOCUS_MIN, PROJECTOR_FOCUS_MAX, tint.w);
        vec3 response = mix(albedo * abs(facing), vec3(1.0), focus);
        light += tint.rgb * response * edge * reach * falloff * (PROJECTOR_BASE_GAIN + PROJECTOR_CORE_GAIN * profile * profile);
    }
    return light;
}

const float kSnormToSigned = 2.0;
const float kSignedToSnorm = 0.5;

#include "detail_height.glsl"
#include "grass_cover.glsl"

vec3 detail_ray(vec3 from_eye, vec3 n) {
    // Keep the walkable foreground at full relief. Spread the transition
    // over the far ground so it cannot form a ring around the player.
    const float fade_from = 64.0;
    const float fade_to = 192.0;
    const float minimum_cosine = 0.24;
    float distance_m = length(from_eye);
    if (distance_m == 0.0 || distance_m >= fade_to) return vec3(0);
    vec3 eye = scene.view_up.w > 0.0 ? -scene.view_forward.xyz : -from_eye / distance_m;
    float cosine = dot(eye, n);
    if (cosine <= 0.0) return vec3(0);
    float fade = 1.0 - smoothstep(fade_from, fade_to, distance_m);
    fade *= 1.0 - geometry_weight(v_mat, distance_m);
    return (eye - cosine * n) * (detail_span(v_mat) * fade / max(cosine, minimum_cosine));
}

// Intersect the view ray with the first raised layer, then interpolate the
// crossing. Bound the trace at grazing angles and wrap before atlas lookup.
vec2 detail_uv(vec2 uv, vec2 ray) {
    const float min_texels = 0.125;
    const int layers = 8;
    float span = length(ray * v_atlas.zw);
    if (!(span > min_texels)) return uv;
    float before = 0.0;
    for (int i = 0; i <= layers; ++i) {
        float layer = 1.0 - float(i) / float(layers);
        vec2 at = uv + (layer - detail_plane) * ray;
        float gap = layer - material_fetch(v_atlas, fract(at)).a;
        if (gap <= 0.0) {
            float mix_to_previous = before > 0.0 ? -gap / (before - gap) : 0.0;
            return at + ray * (mix_to_previous / float(layers));
        }
        before = gap;
    }
    return uv;
}

// Resolve a world-space offset in the triangle's UV basis. The original UV
// derivatives still determine the filter footprint and normal orientation.
vec2 detail_mesh_uv(vec3 ray, vec3 n, vec3 dx, vec3 dy, vec2 du, vec2 dv) {
    float det = dot(cross(dx, dy), n);
    if (det == 0.0) return v_uv;
    vec2 delta = (du * dot(cross(ray, dy), n) + dv * dot(cross(dx, ray), n)) / det;
    return fract(detail_uv(v_uv, delta));
}

// A close surface can keep the entire atlas sharp. Filter each opaque
// footprint separately. At a grazing angle, take more samples along its
// longer axis to preserve detail across the shorter one.
vec4 filtered_material(sampler2D atlas, ivec2 grid, uint resident, uint last_lod, vec4 rect, vec2 uv, vec2 dx, vec2 dy) {
    const float inverse_min_mip_texels = 1.0 / 4.0;
    const float midpoint = 0.5;
    float last = min(float(last_lod),
                     floor(log2(max(1.0, min(rect.z, rect.w) * inverse_min_mip_texels))));
    vec2 x = dx * rect.zw;
    vec2 y = dy * rect.zw;
    // Principal axes also cover diagonal views where dx and dy are nearly parallel.
    float xx = dot(x, x);
    float yy = dot(y, y);
    float xy = dot(x, y);
    float major2 = midpoint * (xx + yy + length(vec2(xx - yy, xy + xy)));
    if (last <= 0.0 || major2 <= 1.0)
        return material_bilinear(atlas, grid, last_lod, rect, uv, int(resident));
    float major = sqrt(major2);
    float minor = abs(x.x * y.y - x.y * y.x) / major;
    float width = max(max(1.0, minor), major / float(atlas_mode.anisotropy));
    int taps = max(1, int(round(major / width)));
    float level = min(last, log2(taps == 1 ? major : width));
    int lower = int(floor(level));
    float blend = fract(level);
    MaterialLevel base = material_level(atlas, grid, last_lod, rect, lower);
    MaterialLevel next = base;
    if (blend > 0.0) next = material_level(atlas, grid, last_lod, rect, lower + 1);
    vec2 axis = vec2(0.0);
    if (taps > 1) {
        vec2 direction = normalize(xx > yy ? vec2(major2 - yy, xy) : vec2(xy, major2 - xx));
        axis = direction.x * dx + direction.y * dy;
    }
    vec4 sum = vec4(0.0);
    for (int i = 0; i < taps; ++i) {
        float t = (float(i) + midpoint) / float(taps) - midpoint;
        vec2 at = uv + t * axis;
        vec4 color = material_tap(atlas, grid, rect, at, base);
        if (blend > 0.0) color = mix(color, material_tap(atlas, grid, rect, at, next), blend);
        sum += color;
    }
    return sum / float(taps);
}

vec4 opaque_color(vec4 rect, vec2 uv, vec2 dx, vec2 dy) {
    return filtered_material(material_color, atlas_mode.color_grid, atlas_mode.color_lod, atlas_mode.color_last_lod,
                             rect * exp2(-float(atlas_mode.color_base)), uv, dx, dy);
}

// Subtract a second, rotated sample to isolate detail without changing
// the average vertex colour. Both samples wrap inside the atlas rectangle.
vec3 terrain_grain(vec2 uv, vec2 dx, vec2 dy) {
    const mat2 second = mat2(0.61, 0.43, -0.43, 0.61);
    const vec2 shift = vec2(0.32, 0.79);
    vec3 a = opaque_color(v_atlas, fract(uv), dx, dy).rgb;
    vec3 b = opaque_color(v_atlas, fract(second * uv + shift), second * dx, second * dy).rgb;
    if (atlas_mode.color_linear == 0u) {
        a = vec3(material_linear(a.r), material_linear(a.g), material_linear(a.b));
        b = vec3(material_linear(b.r), material_linear(b.g), material_linear(b.b));
    }
    return a - b;
}

void terrain_material(vec3 world, vec3 from_eye, vec3 dx, vec3 dy, inout vec3 albedo, inout vec3 n) {
    const float frequency_ratio = 4.37;
    const float filter_start = 0.19;
    const float filter_end = 0.65;
    const float flat_contrast = 0.15;
    const float rock_contrast = 0.35;
    const float normal_strength = 0.095;
    float footprint = max(length(dx), length(dy));
    float slope = 1.0 - abs(n.y);
    float contrast = mix(flat_contrast, rock_contrast, slope);
    vec3 relief = vec3(0);
    float variation = 0.0;
    float warp = 0.0;
    mat3 basis = turn;
    float frequency = coarse_frequency;
    for (int octave = 0; octave < 4; ++octave) {
        float fade = 1.0 - smoothstep(filter_start, filter_end, footprint * frequency);
        if (fade == 0.0) {
            break;
        }
        vec4 field = terrain_noise(basis * world * frequency);
        if (octave == 0) {
            warp = field.w * warp_metres;
        }
        variation += fade * field.w;
        relief += fade * (field.xyz * basis);
        basis *= turn;
        frequency *= frequency_ratio;
    }
    albedo *= max(vec3(0), vec3(1.0 + contrast * variation));

    const float band_scale = 5.3;
    const float grain_begin = 0.65;
    const float grain_end = 3.0;
    const float axis_threshold = 0.01;
    const float grain_strength = 1.2;
    vec3 weight = n * n;
    weight *= weight;
    weight = max(weight - axis_threshold, vec3(0));
    weight /= weight.x + weight.y + weight.z;
    vec3 p = (world + vec3(warp, -warp, warp)) / near_period;
    vec3 ray = (v_mat & MAT_DETAIL_HEIGHT) != 0u
        ? detail_ray(from_eye, n) / near_period : vec3(0);
    float width = footprint;
    if (atlas_mode.color_last_lod > 0u && footprint > 0.0) {
        width = max(length(cross(dx, dy)) / footprint, footprint / float(atlas_mode.anisotropy));
    }
    float texels = width * max(v_atlas.z, v_atlas.w) / near_period;
    dx /= near_period;
    dy /= near_period;
    vec3 detail = vec3(0);
    // Blend progressively larger grains instead of aliasing one fine map
    // or leaving the horizon with only the interpolated vertex colours.
    float remaining = 1.0;
    float repeats_to_eye = length(from_eye) / near_period;
    for (int band = 0; band < 4; ++band) {
        float coarse = smoothstep(grain_begin, grain_end, texels);
        if (atlas_mode.color_last_lod > 0u && band < 3) {
            coarse *= smoothstep(4.0, 12.0, repeats_to_eye);
        }
        float amount = remaining * (1.0 - coarse);
        if (amount > 0.0) {
            // Trace each projection independently so slopes cannot skew one another.
            if (weight.x > 0.0) detail += amount * weight.x * terrain_grain(detail_uv(p.zy, ray.zy), dx.zy, dy.zy);
            if (weight.y > 0.0) detail += amount * weight.y * terrain_grain(detail_uv(p.xz, ray.xz), dx.xz, dy.xz);
            if (weight.z > 0.0) detail += amount * weight.z * terrain_grain(detail_uv(p.xy, ray.xy), dx.xy, dy.xy);
            remaining -= amount;
        }
        if (remaining == 0.0) break;
        // Preserve the same millimetres of relief across the band blend.
        ray /= band_scale;
        p /= band_scale;
        dx /= band_scale;
        dy /= band_scale;
        texels /= band_scale;
        repeats_to_eye /= band_scale;
    }
    albedo *= max(vec3(0), 1.0 + grain_strength * detail);
    n = normalize(n - normal_strength * (relief - n * dot(n, relief)));
}

// Screen-space tangent from the position and the uv. No stored tangents.
vec3 material_perturb(vec3 n, vec3 pos, vec2 uv, vec3 mapped) {
    vec3 tn = mapped * 2.0 - 1.0;
    vec3 dp1 = dFdx(pos);
    vec3 dp2 = dFdy(pos);
    vec2 duv1 = dFdx(uv);
    vec2 duv2 = dFdy(uv);
    vec3 t = dp1 * duv2.y - dp2 * duv1.y;
    vec3 b = dp2 * duv1.x - dp1 * duv2.x;
    float lt = length(t);
    float lb = length(b);
    float det = duv1.x * duv2.y - duv1.y * duv2.x;
    // Both derivatives shrink on approach. An absolute length threshold
    // erases the normal map on the nearest part of an angled surface.
#ifdef KNOCKOUT_NORMAL_DISTANCE
    const float oldCutoff = 1e-6;
    if (lt < oldCutoff || lb < oldCutoff) {
#else
    if (det == 0.0 || !(lt > 0.0 && lb > 0.0)) {
#endif
        return n;
    }
    // Normalizing removes the magnitude of the inverse UV determinant.
    // Keep its sign so mirrored UVs point along the correct axes.
#ifndef KNOCKOUT_NORMAL_ORIENTATION
    tn.xy *= sign(det);
#endif
    return normalize(t / lt * tn.x + b / lb * tn.y + n * tn.z);
}

// See finish.rs. The baked tile remains available when the override is
// cleared. A material change only updates the instance's packed controls.
vec4 finish_tile(float column) {
    vec4 rect = v_atlas;
    rect.x += column * rect.z;
    vec4 t = material_fetch(rect, v_uv);
    return vec4(material_linear(t.r), material_linear(t.g), material_linear(t.b), t.a);
}

void apply_finish(inout vec3 base, inout float rough, inout float metal) {
    const float byte_max = 255.0;
    const float last_wear_threshold = 254.0; // 255 never wears.
    const float wear_epsilon = 1e-5;
    const float clean_column = 1.0;
    const float worn_column = 2.0;
    const float dirt_column = 3.0;
    const float cavity_gain = 1.6;
    const float film_strength = 0.4;
    const float film_base = 0.6;
    const float film_cavity = 0.4;
    const float dirt_opacity = 0.85;
    const vec3 film_color = vec3(0.16, 0.13, 0.095);
    const float dirt_roughness = 0.6;
    const float dirt_metal_cutoff = 0.5;
    const float film_metal_cutoff = 0.25;
    float wear = float((v_mat >> 8u) & 255u) / byte_max;
    float dirt = float((v_mat >> 16u) & 255u) / byte_max;
    vec4 rect = v_normal_atlas;
    rect.x += rect.z;
    vec4 params = material_normal_fetch(rect, v_uv);
    float threshold = round(params.r * byte_max);
    bool bare = threshold > 0.0 && threshold <= wear * last_wear_threshold + wear_epsilon;
    vec4 layer = finish_tile(bare ? worn_column : clean_column);
    base = v_albedo * layer.rgb;
    metal = layer.a;
    rough = bare ? params.b : params.g;
    dirt *= params.a;
    if (dirt > 0.0) {
        vec4 grime = finish_tile(dirt_column);
        float d = smoothstep(0.0, 1.0, grime.a * dirt * cavity_gain);
        float film = film_strength * dirt * dirt * (film_base + film_cavity * grime.a);
        base = mix(base, grime.rgb, d * dirt_opacity);
        base = mix(base, film_color, film);
        rough = mix(mix(rough, 1.0, d * dirt_roughness), 1.0, film);
        if (d >= dirt_metal_cutoff || film >= film_metal_cutoff) {
            metal = 0.0;
        }
    }
}

void main() {
    vec2 uv_dx = dFdx(v_uv);
    vec2 uv_dy = dFdy(v_uv);
    vec3 pos_dx = dFdx(v_pos);
    vec3 pos_dy = dFdy(v_pos);
    vec3 world = scene_world(v_pos);
    if (terrain_back_face(v_mat) || scope_portal_cuts(world, v_mat)) {
        discard;
    }
    // Particle cards and unlit quads stay out of the G-buffer. A textured
    // surface (uv.x >= 0) used to discard here; it now samples the atlas.
    if (v_shade < 0.5 || v_shade > 1.5) {
        discard;
    }
    // v_albedo is the base-colour factor, or the untextured diffuse mean.
    // A textured atlas stores base colour. Flag bit 0 tells readers to scale
    // by (1 − metallic) so the Lambert term stays the diffuse albedo.
    vec3 albedo = v_albedo;
    vec3 n = normalize(v_normal);
    // A one-sided surface seen from behind is the inside of a solid: it is
    // drawn black, and its normal is the back's. With the vertex normal, the
    // front's, the back of a wall showed the sun and the lamps that light the
    // other side, and from inside a wall's void (Sponza, behind the gallery
    // vaults) the void was lit. The back's normal alone is not enough: a
    // level field is an unsigned shell, and a ray that starts 2 cm behind a
    // lit wall steps through it to the light. The test is the vertex normal
    // against the face's own normal turned towards the eye, not against the
    // view ray: a smooth normal near a silhouette can point away from the
    // eye on a face that is seen from the front. A two-sided material keeps
    // its normal and its colour; its shade takes the light on either side.
    vec3 from_eye = scene.relative_z != 0.0 ? v_pos : v_pos - scene.eye.xyz;
    if (scope_portal.raster.w < -1.) from_eye -= scene.monitor_eye.xyz - scene.eye.xyz;
    bool inside_out = false;
    // Heightfields already passed the winding test. Derivatives of large world
    // coordinates can reverse the apparent face of a patch close to the eye.
    if ((v_mat & MAT_TERRAIN) == 0u && !(v_shade > 1.15)) {
        vec3 face = cross(dFdx(v_pos), dFdy(v_pos));
        vec3 to_eye = scene.view_up.w > 0.0 ? -scene.view_forward.xyz : -from_eye;
        if (dot(face, to_eye) < 0.0) {
            face = -face;
        }
        if (dot(n, face) < 0.0) {
            n = -n;
            inside_out = true;
        }
    }
    uint surface_normal = 0u;
    uint material_occlusion = 0u;
    float rough = v_rough;
    float metal = v_metal;
    bool textured = v_uv.x >= 0.0 && v_atlas.z > 0.5;
    PatchMap patches = PatchMap(uvec2(0), vec2(0.), 0., 0., -1., 0.);
    vec3 turf = vec3(0.);
    vec4 paint = vec4(0.);
    if (v_grass_cover != 0u && (v_mat & MAT_TERRAIN) != 0u) {
        grass_cover(v_grass_cover - 1u, world, from_eye, albedo, turf, paint, patches);
    }
    if (textured && (v_mat & MAT_TERRAIN) != 0u) {
        surface_normal = lighting_pack_surface_normal(n);
        terrain_material(world - v_displacement, from_eye, pos_dx, pos_dy, albedo, n);
    } else if (textured) {
        vec2 uv = v_uv;
        if ((v_mat & MAT_DETAIL_HEIGHT) != 0u && v_cutoff <= 0.0) {
            uv = detail_mesh_uv(detail_ray(from_eye, n), n, pos_dx, pos_dy, uv_dx, uv_dy);
        }
        // Alpha-tested coverage must match the depth prepass.
        vec4 texel = v_cutoff > 0.0 ? material_fetch(v_atlas, v_uv)
            : opaque_color(v_atlas, uv, uv_dx, uv_dy);
        if (v_cutoff > 0.0 && texel.a < v_cutoff) {
            discard;
        }
        vec3 rgb = texel.rgb;
        if (atlas_mode.color_linear == 0u) {
            rgb = vec3(material_linear(texel.r), material_linear(texel.g), material_linear(texel.b));
        }
        albedo *= rgb;
        if ((v_mat & 2u) != 0u) {
            metal = texel.a;
        }
        if (v_normal_atlas.z > 0.5) {
            bool want_normal = (v_mat & 8u) == 0u;
            bool want_rough = (v_mat & 4u) != 0u;
            if (want_normal || want_rough) {
                vec4 norm_tex = filtered_material(material_normal, atlas_mode.normal_grid, atlas_mode.normal_lod,
                    atlas_mode.normal_last_lod, v_normal_atlas * exp2(-float(atlas_mode.normal_base)), uv, uv_dx, uv_dy);
                material_occlusion = material_moments(norm_tex, v_mat);
                if (want_normal) {
                    // ADR 0035: Z is rebuilt from RG on the RGBA8 path and the BC5 path.
                    vec2 xy = norm_tex.xy * kSnormToSigned - 1.0;
                    float z = sqrt(max(0.0, 1.0 - dot(xy, xy)));
                    vec3 mapped = vec3(norm_tex.xy, z * kSignedToSnorm + kSignedToSnorm);
                    surface_normal = lighting_pack_surface_normal(n);
                    n = material_perturb(n, v_pos - v_displacement, v_uv, mapped);
                }
                if (want_rough) {
                    rough = norm_tex.a;
                }
                if ((v_mat & 64u) != 0u) {
                    if ((v_mat & 128u) != 0u) {
                        apply_finish(albedo, rough, metal);
                    }
                    albedo *= norm_tex.b;
                }
            }
        }
    }
    bool two_sided = v_shade > 1.15;
    uvec2 p = uvec2(gl_FragCoord.xy);
    if (p.x >= gbuf.header.x || p.y >= gbuf.header.y) {
        return;
    }
    // Only fragments at the depth prepass's final depth get here (early tests), but
    // where faces meet or overlap several do, and plain writes race: a pixel's
    // normal or shading point could flip between frames. Each field takes the
    // minimum over those fragments instead (records are all ones when empty, and
    // positive floats order as uints), the same answer every frame.
    uint i = p.y * gbuf.header.x + p.x;
    // Along the pixel's ray: from the eye, or in a parallel view
    // (scene.view_up.w > 0) from the plane through the eye.
    painted_floor(from_eye.xz + mod(scene.eye.xz, 8.), turf, patches, paint, albedo, n);
    if ((v_mat & MAT_TERRAIN) != 0u) {
        beach_material(world, from_eye.xz + mod(scene.eye.xz, 256.), normalize(v_normal),
                       pos_dx, pos_dy, albedo, n, rough);
    }
    float film = 0.0;
    if (!inside_out && (v_mat & MAT_VIEWMODEL) == 0u) {
        film = weather_surface(world, normalize(v_normal), v_cutoff > 0.0, v_mat, max(-v_cutoff, 0.0), albedo, n, rough, metal);
    }
    if (scene.relative_z != 0.) from_eye = curve_relative(from_eye);
    float dist = scene.view_up.w > 0.0
        ? max(dot(from_eye, scene.view_forward.xyz), 1.0e-6)
        : max(length(from_eye), 1.0e-6);
    uint dist_bits = floatBitsToUint(dist);
    // Elect the nearest fragment (positive floats order as uints). Object 0 and the
    // shading fields take atomicMin; object id must follow the same winner so a
    // farther mover fragment cannot leave its oid on a nearer static surface.
    uint prev_dist = atomicMin(gbuf.words[i * GBUF_STRIDE], dist_bits);
    atomicMin(gbuf.words[i * GBUF_STRIDE + 1u], weather_normal(lighting_pack_normal(n), film));
    // The base colour is kept in 8 linear bits, so a dark gradient had a few
    // visible steps (a base colour of 0.03 is byte 8). An ordered dither of
    // under half a step, fixed to the pixel, turns the steps into a fine
    // pattern. A colour that is exactly a byte stays that byte.
    const float GBUF_BAYER[16] = float[16](0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    ivec2 cell = ivec2(gl_FragCoord.xy) & 3;
    float dither = ((GBUF_BAYER[cell.y * 4 + cell.x] + 0.5) / 16.0 - 0.5) / 255.0;
    vec3 stored_albedo = clamp(albedo + dither, 0.0, 1.0);
    if (inside_out) {
        stored_albedo = vec3(0.0);
    }
    uint color = packUnorm4x8(vec4(stored_albedo, two_sided ? 1.0 / 255.0 : 0.0));
    color |= material_occlusion;
    if (v_occlusion_rect.z > 0.0) {
        float visibility = material_normal_fetch(v_occlusion_rect, fract(v_occlusion_uv)).r;
        float strength = float((v_mat >> 8u) & 255u) / GBUF_UNORM_BYTE;
        color |= gbuf_pack_occlusion(strength * (1.0 - visibility));
    }
    atomicMin(gbuf.words[i * GBUF_STRIDE + 2u], color);
    const uint gbuf_mat_pbr = 16u;
    uint flags = ((v_mat & 1u) != 0u ? GBUF_FLAG_BASE : 0u) | ((v_mat & gbuf_mat_pbr) != 0u ? GBUF_FLAG_PBR : 0u);
    if ((v_mat & MAT_REFINED) != 0u && metal == 0.0 && dot(v_displacement, v_normal) < 0.0) {
        flags &= ~GBUF_FLAG_BASE;
    }
    if ((flags & GBUF_FLAG_BASE) == 0u) {
        metal = max(0.0, -dot(v_displacement, normalize(v_normal))) / GBUF_RECESS_RANGE;
    }
    const float gbuf_flag_byte = 255.0;
    uint material = packUnorm4x8(vec4(clamp(rough, 0.0, 1.0), clamp(metal, 0.0, 1.0), 0.0, float(flags) / gbuf_flag_byte));
    atomicMin(gbuf.words[i * GBUF_STRIDE + 4u], material | surface_normal);
    if (!inside_out) {
        uint emitted = v_emit;
        if ((v_mat & MAT_VIEWMODEL) == 0u && (floatBitsToUint(scene.lamp_grid.w) & 3u) != 0u) {
            vec3 projected = projector_light(world, n, albedo, two_sided);
            if (any(greaterThan(projected, vec3(0.0)))) {
                emitted = lighting_pack_rgb9e5(lighting_unpack_rgb9e5(v_emit) + projected);
            }
        }
        if (emitted != 0u) atomicMin(gbuf.words[i * GBUF_STRIDE + 3u], emitted);
    }
    // Depth-consistent oid: only a fragment that is at least as near as the
    // elected distance may publish. Ties keep one of the front-most ids.
    if (dist_bits <= prev_dist) {
        gbuf.words[i * GBUF_STRIDE + 5u] = v_object_id;
    }
    out_color = vec4(albedo, 1.0);
}
