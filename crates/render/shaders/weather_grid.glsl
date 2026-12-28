#ifndef GENOS_WEATHER_GRID
#define GENOS_WEATHER_GRID
// Integrate the five ground-relative layers over this column's ray interval.
float weather_column(uint at, vec4 edges, float ceiling, vec2 heights, float metres, bool solar) {
    vec4 low = uintBitsToFloat(scene.tail[at]);
    vec2 high = uintBitsToFloat(scene.tail[at + 1u].xy);
    if (solar) {
        uvec3 fraction = uvec3(scene.tail[at + 1u].zw, scene.tail[at + 2u].x);
        vec4 first = vec4(unpackUnorm2x16(fraction.x), unpackUnorm2x16(fraction.y));
        low.yzw *= first.xyz;
        high *= vec2(first.w, unpackUnorm2x16(fraction.z).x);
    }
    vec2 h = heights - low.x;
    // Detailed terrain can lie below the coarse ground. The visible
    // segment still contains air there, at the bottom layer's density.
    float base = min(h.x,h.y);
    float top = min(max(h.x,h.y),ceiling);
    if (h.x == h.y) {
        if (h.x >= ceiling) return 0.0;
        float sigma = h.x < edges.x ? low.y : h.x < edges.y ? low.z :
                      h.x < edges.z ? low.w : h.x < edges.w ? high.x : high.y;
        return metres * sigma;
    }
    if (top <= base) return 0.0;
    vec4 cut = clamp(edges, base, top);
    float vertical_tau = dot(cut - vec4(base,cut.xyz), vec4(low.yzw,high.x))
                       + (top - cut.w) * high.y;
    return vertical_tau * (metres / abs(h.y - h.x));
}

// Walk tile boundaries in distance order, including rays entering from outside.
// A 128 by 128 grid has at most 255 positive-length intervals per ray.
float weather_grid_depth(uint at, vec3 eye, vec3 ray, float limit, bool solar) {
    uvec4 layout_word = scene.tail[at];
    ivec2 size = ivec2(layout_word.xy);
    vec2 origin = uintBitsToFloat(layout_word.zw);
    vec4 shape = uintBitsToFloat(scene.tail[at + 1u]);
    // Upward solar rays can stop at the highest cloudy layer in this grid.
    if (solar) {
        if (eye.y >= shape.y) return 0.0;
        limit = min(limit, (shape.y-eye.y) / max(ray.y, 1e-20));
    }
    vec4 edges = uintBitsToFloat(scene.tail[at + 2u]);
    vec2 p = (eye.xz - origin) / shape.x;
    ivec2 step_cell = ivec2(sign(ray.xz));
    vec2 stride = shape.x / max(abs(ray.xz), vec2(1e-20));
    vec2 t0 = -p * stride * vec2(step_cell);
    vec2 t1 = (vec2(size) - p) * stride * vec2(step_cell);
    vec2 entry = min(t0,t1), exit_m = max(t0,t1);
    for (int i = 0; i < 2; i++) {
        if (step_cell[i] == 0) {
            if (p[i] < 0.0 || p[i] >= float(size[i])) return 0.0;
            entry[i] = 0.0;
            exit_m[i] = limit;
        }
    }
    float start = max(0.0, max(entry.x,entry.y));
    float stop = min(limit, min(exit_m.x,exit_m.y));
    if (start >= stop) return 0.0;
    ivec2 cell = clamp(ivec2(floor(p + ray.xz * (start / shape.x))), ivec2(0), size - 1);
    vec2 edge = vec2(cell + max(step_cell,ivec2(0)));
    vec2 crossing = mix((edge - p) * stride * vec2(step_cell), vec2(stop), equal(step_cell,ivec2(0)));
    float tau = 0.0;
    for (int i = 0; i < size.x + size.y; i++) {
        float end = min(stop, min(crossing.x, crossing.y));
        if (end > start) {
            uint column = at + 3u + 3u * uint(cell.y * size.x + cell.x);
            vec2 y = eye.y + ray.y * vec2(start,end);
            tau += weather_column(column, edges, shape.z, y, end - start, solar);
        }
        if (end >= stop || tau >= 16.0) break;
        bvec2 advance = lessThanEqual(crossing,vec2(end));
        cell += mix(ivec2(0),step_cell,advance);
        if (any(lessThan(cell,ivec2(0))) || any(greaterThanEqual(cell,size))) break;
        crossing += mix(vec2(0.0),stride,advance);
        start = end;
    }
    return tau;
}

// Parent cells covered by a fine site have zero extinction in this upload.
float weather_path(vec3 eye, vec3 ray, float limit, bool solar) {
    uint at = scene.weather_at;
    uint sites = scene.tail[at+1u].w;
    float tau = 0.0;
    for (uint i=0u; i<=sites && tau<16.0; ++i) {
        tau += weather_grid_depth(at,eye,ray,limit,solar);
        uvec2 size = scene.tail[at].xy;
        at += 3u + 3u*size.x*size.y;
    }
    return tau;
}

float weather_depth(vec3 eye, vec3 ray, float limit) {
    return weather_path(eye, ray, limit, false);
}
#endif
