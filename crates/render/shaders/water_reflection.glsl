// Perspective projection of P + t*R anchored at the water pixel. Both the
// opaque depth copy and this draw use the same jittered projection.
vec3 reflect_scene(vec2 uv, vec3 ray, vec3 miss, float range) {
    const float min_rise = 0.005;
    const float near_step = 0.07;
    const float step_growth = 0.25;
    const float far_limit = 48.0;
    const float thickness = 0.25;
    const float edge_fade = 0.035;
    const float last_full = 36.0;
    const float near_field = 12.0;
    const float far_field = 36.0;
    const int refine = 5;
    int cap = int(water.forward.w);
    if (cap == 0 || ray.y <= min_rise || range >= far_field) return miss;

    float start = 1.0 / gl_FragCoord.w;
    float travel = dot(ray, water.forward.xyz);
    vec2 projected = vec2(dot(ray, water.right.xyz) / water.up.w, -dot(ray, water.up.xyz));
    vec2 slope = GRADE_HALF * projected / water.eye.w - travel * (uv - GRADE_HALF);
    if (v_zoom != 0) {
        slope = GRADE_HALF * (projected * water.scope_mask.w / water.eye.w - travel * water_ndc(uv) * water.scope_mask.w);
    }
    // A ray along the viewing direction cannot find a different screen sample.
    float pixels = length(slope * water.params.zw);
    if (pixels * far_limit < start) return miss;
    float lo = 0.0;
    float t = max(near_step, start / pixels);
    for (int step = 0; step < cap - refine && t <= far_limit; ++step) {
        float z = start + travel * t;
        if (z <= DEPTH_ALONG_EPS) break;
        vec2 at = uv + slope * (t / z);
        if (in_scope(at) != (v_zoom != 0)) break;
        if (any(lessThan(at, vec2(0.0))) || any(greaterThanEqual(at, vec2(1.0)))) break;
        float depth = textureLod(scene_depth, at, 0.0).r;
        if (depth < 1.0 && forward_distance(depth) <= z) {
            // Resolve the first crossing. A discontinuity with no receiver
            // within the thickness budget is a silhouette, not a hit.
            float hi = t;
            float gap = z - forward_distance(depth);
            for (int i = 0; i < refine; ++i) {
                float mid = (lo + hi) * GRADE_HALF;
                float ahead = start + travel * mid;
                vec2 candidate = uv + slope * (mid / ahead);
                if (in_scope(candidate) != (v_zoom != 0)) return miss;
                float d = textureLod(scene_depth, candidate, 0.0).r;
                float dz = ahead - forward_distance(d);
                if (d < 1.0 && dz >= 0.0) {
                    hi = mid;
                    at = candidate;
                    gap = dz;
                } else {
                    lo = mid;
                }
            }
            // Convert the axial gap to world distance along the pixel ray.
            vec2 screen = water_ndc(at) * vec2(water.up.w, 1.0) * water.eye.w;
            if (gap * length(vec3(screen, 1.0)) > thickness || hi * ray.y <= min_rise) break;
            vec2 border = min(at, vec2(1.0) - at);
            float weight = smoothstep(0.0, edge_fade, min(border.x, border.y))
                         * (1.0 - smoothstep(last_full, far_limit, hi))
                         * (1.0 - smoothstep(near_field, far_field, range));
            return mix(miss, textureLod(scene_color, at, 0.0).rgb, weight);
        }
        lo = t;
        t += near_step + t * step_growth;
    }
    return miss;
}
