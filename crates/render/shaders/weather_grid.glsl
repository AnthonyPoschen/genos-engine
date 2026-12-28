#ifndef GENOS_WEATHER_GRID
#define GENOS_WEATHER_GRID
// Match WeatherGrid::air_above_ground. Interpolate only the elevated
// particle concentrations. Keep molecular extinction and surface fog local.
float particle_at(uint grid, ivec2 size, ivec2 cell, int layer, float fallback) {
    cell = clamp(cell,ivec2(0),size-1);
    uint at = grid + 3u + 3u*uint(cell.y*size.x+cell.x);
    if (scene.tail[at+2u].y == 0u) return fallback;
    float ratio = layer == 0 ? unpackUnorm2x16(scene.tail[at+1u].w).y
                             : unpackUnorm2x16(scene.tail[at+2u].x).x;
    return uintBitsToFloat(scene.tail[at+1u][layer]) * ratio;
}

float particle_sample(uint grid, ivec2 size, vec2 p, int layer, float fallback) {
    vec2 q = p - 0.5;
    ivec2 lo = ivec2(floor(q));
    vec2 f = fract(q);
    float a = particle_at(grid,size,lo,layer,fallback);
    float b = particle_at(grid,size,lo+ivec2(1,0),layer,fallback);
    float c = particle_at(grid,size,lo+ivec2(0,1),layer,fallback);
    float d = particle_at(grid,size,lo+ivec2(1,1),layer,fallback);
    return mix(mix(a,b,f.x),mix(c,d,f.x),f.y);
}

// Integrate the five ground-relative layers over this column's ray interval.
// Return total optical depth and the contribution of the two elevated
// layers' condensate and dust. The latter changes the source of scattered
// light without attenuating a second time.
vec2 weather_column(uint at, vec4 edges, float ceiling, vec2 heights, float metres, bool solar,
                    uint grid, ivec2 size, vec2 start, vec2 delta) {
    if (scene.tail[at+2u].y == 0u) return vec2(0.0);
    vec4 low = uintBitsToFloat(scene.tail[at]);
    vec2 high = uintBitsToFloat(scene.tail[at + 1u].xy);
    uvec3 fraction = uvec3(scene.tail[at + 1u].zw, scene.tail[at + 2u].x);
    vec4 first = vec4(unpackUnorm2x16(fraction.x), unpackUnorm2x16(fraction.y));
    vec2 cloud = high * vec2(first.w, unpackUnorm2x16(fraction.z).x);
    vec2 h = heights - low.x;
    vec2 heights_lo = edges.zw;
    vec2 heights_hi = vec2(edges.w,ceiling);
    high -= cloud;
    for (int j=0; j<2; ++j) {
        float bottom = max(heights_lo[j],min(h.x,h.y));
        float top = min(heights_hi[j],max(h.x,h.y));
        if (bottom > top || bottom >= heights_hi[j]) continue;
        float t = h.x == h.y ? 0.5 : (0.5*(bottom+top)-h.x)/(h.y-h.x);
        cloud[j] = particle_sample(grid,size,start+t*delta,j,cloud[j]);
    }
    high += cloud;
    if (solar) {
        low.yzw *= first.xyz;
        high = cloud;
    }
    // Continue the bottom layer down to detailed terrain below the mean.
    float base = min(h.x,h.y);
    float top = min(max(h.x,h.y),ceiling);
    if (h.x == h.y) {
        if (h.x >= ceiling) return vec2(0.0);
        float sigma = h.x < edges.x ? low.y : h.x < edges.y ? low.z :
                      h.x < edges.z ? low.w : h.x < edges.w ? high.x : high.y;
        float elevated = h.x < edges.z ? 0.0 : h.x < edges.w ? cloud.x : cloud.y;
        return metres * vec2(sigma,elevated);
    }
    if (top <= base) return vec2(0.0);
    vec4 cut = clamp(edges, base, top);
    float vertical_tau = dot(cut - vec4(base,cut.xyz), vec4(low.yzw,high.x))
                       + (top - cut.w) * high.y;
    float elevated = dot(vec2(cut.w-cut.z,top-cut.w),cloud);
    return vec2(vertical_tau,elevated) * (metres / abs(h.y - h.x));
}

// Walk tile boundaries in distance order, including rays entering from outside.
// A 128 by 128 grid has at most 255 positive-length intervals per ray.
vec2 weather_grid_depth(uint at, vec3 eye, vec3 ray, float limit, bool solar) {
    uvec4 layout_word = scene.tail[at];
    ivec2 size = ivec2(layout_word.xy);
    vec2 origin = uintBitsToFloat(layout_word.zw);
    vec4 shape = uintBitsToFloat(scene.tail[at + 1u]);
    // Upward solar rays can stop at the highest cloudy layer in this grid.
    if (solar) {
        if (eye.y >= shape.y) return vec2(0.0);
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
            if (p[i] < 0.0 || p[i] >= float(size[i])) return vec2(0.0);
            entry[i] = 0.0;
            exit_m[i] = limit;
        }
    }
    float start = max(0.0, max(entry.x,entry.y));
    float stop = min(limit, min(exit_m.x,exit_m.y));
    if (start >= stop) return vec2(0.0);
    ivec2 cell = clamp(ivec2(floor(p + ray.xz * (start / shape.x))), ivec2(0), size - 1);
    vec2 edge = vec2(cell + max(step_cell,ivec2(0)));
    vec2 crossing = mix((edge - p) * stride * vec2(step_cell), vec2(stop), equal(step_cell,ivec2(0)));
    vec2 tau = vec2(0.0);
    for (int i = 0; i < size.x + size.y; i++) {
        float end = min(stop, min(crossing.x, crossing.y));
        if (end > start) {
            uint column = at + 3u + 3u * uint(cell.y * size.x + cell.x);
            vec2 y = eye.y + ray.y * vec2(start,end);
            vec2 step_xz = ray.xz / shape.x;
            tau += weather_column(column, edges, shape.z, y, end - start, solar,
                                  at, size, p + step_xz*start, step_xz*(end-start));
        }
        if (end >= stop || tau.x >= 16.0) break;
        bvec2 advance = lessThanEqual(crossing,vec2(end));
        cell += mix(ivec2(0),step_cell,advance);
        if (any(lessThan(cell,ivec2(0))) || any(greaterThanEqual(cell,size))) break;
        crossing += mix(vec2(0.0),stride,advance);
        start = end;
    }
    return tau;
}

// Parent cells covered by a fine site have zero extinction in this upload.
vec2 weather_path(vec3 eye, vec3 ray, float limit, bool solar) {
    uint at = scene.weather_at;
    uint sites = scene.tail[at+1u].w;
    vec2 tau = vec2(0.0);
    for (uint i=0u; i<=sites && tau.x<16.0; ++i) {
        tau += weather_grid_depth(at,eye,ray,limit,solar);
        uvec2 size = scene.tail[at].xy;
        at += 3u + 3u*size.x*size.y;
    }
    return tau;
}

float weather_depth(vec3 eye, vec3 ray, float limit) {
    return weather_path(eye, ray, limit, false).x;
}
#endif
