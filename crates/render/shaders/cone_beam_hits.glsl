// Fixed quadrature over the main lobe. Each sample represents an area
// source at the first surface. No sample from a previous aim survives.
void beam_hit(uint i) {
    const float vertical = 0.95;
    const float plane_tolerance = 0.04;
    const float facing = 0.75;
    const float position_tolerance = 0.15;
    uint index = i / BEAM_SAMPLES;
    if (index >= beam_count()) return;
    uint at = beam_hit_at(i);
    cwork.w[at + 6u] = 0u;
    Lamp lamp = beam_lamp(index);
    if (!any(greaterThan(lamp.color.rgb, vec3(0.0)))) return;
    vec4 spot = uintBitsToFloat(scene.tail[beam_first() + 2u * index]);
    vec3 dir = spot.xyz;
    uint ring = i % BEAM_SAMPLES;
    if (ring != 0u) {
        vec3 t = normalize(cross(dir, abs(dir.y) < vertical ? vec3(0,1,0) : vec3(1,0,0)));
        vec3 side = ring <= 2u ? t : cross(dir, t);
        float cosine = mix(1.0, spot.w, 0.5);
        dir = dir * cosine + side * ((ring & 1u) != 0u ? 1.0 : -1.0) * sqrt(max(0.0, 1.0-cosine*cosine));
    }
    SceneHit hit;
    bool solid = scene_ray(lamp.pos.xyz, dir, LANDSCAPE_START, lamp.color.w, hit);
    float reach = hit.t;
    vec3 normal;
    bool mesh = landscape_query(lamp.pos.xyz, vec3(0), dir, true, reach, normal);
    if (!mesh && !solid) return;
    vec3 n = mesh ? normalize(normal) : hit.normal;
    vec3 point = lamp.pos.xyz + dir * reach;
    vec3 from = point + n * CONE_SURFACE_LIFT;
    vec3 target;
    vec3 direct = lamp_light(lamp, point, n, false, target);
    if (!any(greaterThan(direct, vec3(0)))) return;
    direct *= cone_moving_visibility(from, n, -dir, true, reach);
    vec3 albedo = mesh ? vec3(0.35) : hit.albedo;
    // A mesh shadow triangle has no material. Prefer the current surface
    // colour if the projected depth and normal agree with the ray hit.
    vec3 rel = point - scene.eye.xyz;
    float z = dot(rel, scene.view_forward.xyz);
    if (mesh && z > 0.0 && scene.view_up.w == 0.0) {
        vec2 xy = vec2(dot(rel,scene.view_right.xyz),-dot(rel,scene.view_up.xyz));
        vec2 uv = 0.5 + 0.5 * xy / (z * scene.view_right.w * vec2(scene.view_forward.w, 1.0));
        if (all(greaterThanEqual(uv,vec2(0))) && all(lessThan(uv,vec2(1)))) {
            vec3 p, sn, base;
            bool two;
            if (lighting_surface(uvec2(uv * vec2(pc.dims.xy)), p, sn, base, two)
                && abs(dot(p - point, n)) < plane_tolerance && dot(sn, n) > facing
                && distance(p, point) < position_tolerance) albedo = base;
        }
    }
    // Projected patch area divided by pi. Bound the grazing footprint.
    float area = 2.0 * (1.0 - spot.w) * reach * reach / (float(BEAM_SAMPLES) * max(0.2, -dot(n,dir)));
    cone_put3(at, from);
    cone_put3(at + 3u, n);
    cwork.w[at + 6u] = lighting_pack_rgb9e5(albedo * direct * area);
    cwork.w[at + 7u] = floatBitsToUint(area);
}
