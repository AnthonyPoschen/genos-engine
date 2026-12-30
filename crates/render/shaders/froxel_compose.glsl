// Two RGBA16F endpoints per word. Edge zero is clear at the camera.
vec4 froxel_endpoint(uint base, uint count, uint edge) {
    if (edge == 0u) return vec4(0.0, 0.0, 0.0, 1.0);
    uint slice = edge - 1u;
    uvec4 word = scene.tail[base + (2u + slice / 2u) * count];
    uvec2 packed = (slice & 1u) == 0u ? word.xy : word.zw;
    return vec4(unpackHalf2x16(packed.x), unpackHalf2x16(packed.y));
}

// A bank can begin behind the wall but within the same slice. Replace
// its uniform share of that slice with the actual overlap to the surface.
float froxel_partial_tau(uvec4 head, uvec2 cell, vec3 metres, float f, float tau) {
    if (head.w == 0u) return tau * f;
    vec2 ndc = ((vec2(cell) + 0.5) / vec2(head.xy) * 2.0 - 1.0) *
               vec2(scene.view_forward.w, -1.0) * scene.view_right.w;
    vec3 ray = normalize(scene.view_forward.xyz + scene.view_right.xyz * ndc.x +
                         scene.view_up.xyz * ndc.y);
    vec3 inv = 1.0 / mix(ray, vec3(1e-12), lessThan(abs(ray), vec3(1e-12)));
    float partial = 0.0;
    for (uint i = 0u; i < head.w; i++) {
        vec4 box = uintBitsToFloat(scene.tail[scene.pad0 + 1u + 2u * i]);
        vec3 half_size = uintBitsToFloat(scene.tail[scene.pad0 + 2u + 2u * i].xyz);
        vec3 a = (box.xyz - half_size) * inv;
        vec3 b = (box.xyz + half_size) * inv;
        vec3 near = min(a,b), far = max(a,b);
        float entry = max(metres.x, max(near.x,max(near.y,near.z)));
        float exit_m = min(metres.z, min(far.x,min(far.y,far.z)));
        tau -= box.w * max(0.0, exit_m - entry);
        partial += box.w * max(0.0, min(metres.y,exit_m) - entry);
    }
    return max(tau, 0.0) * f + partial;
}

vec3 froxel_lookup(vec3 linear, vec2 uv, float ray_m) {
    uvec4 head = scene.tail[scene.pad0];
    uvec2 cell = min(uvec2(clamp(uv, 0.0, 1.0) * vec2(head.xy)), head.xy - 1u);
    uint count = head.x * head.y;
    uint base = scene.pad0 + 17u + cell.y * head.x + cell.x;
    vec4 path = uintBitsToFloat(scene.tail[base + count]);
    float z = ray_m / path.x;
    vec4 lit;
    if (z < path.w) {
        float step_log = log(path.w * 10.0) / float(head.z);
        uint lo = min(uint(log(max(z * 10.0, 1.0)) / step_log), head.z - 1u);
        float a = lo == 0u ? 0.0 : 0.1 * exp(step_log * float(lo));
        float b = 0.1 * exp(step_log * float(lo + 1u));
        float f = clamp((z - a) / (b - a), 0.0, 1.0);
        vec4 left = froxel_endpoint(base, count, lo);
        vec4 right = froxel_endpoint(base, count, lo + 1u);
        // Within a slice, radiance accumulates in proportion to the light lost.
        float loss = left.a - right.a;
        const float min_slice_loss = 0.00001;
        if (loss > min_slice_loss) {
            float tau = -log(max(right.a / left.a, 1e-8));
            float partial = froxel_partial_tau(head, cell, vec3(a,z,b) * path.x, f, tau);
            float transmission = left.a * exp(-partial);
            f = clamp((left.a - transmission) / loss, 0.0, 1.0);
        }
        lit = mix(left, right, f);
    } else {
        lit = froxel_endpoint(base, count, head.z);
        vec4 tail = uintBitsToFloat(scene.tail[base]);
        if (tail.a > 0.0) {
            float metres = max(0.0, ray_m - path.w * path.x);
            float rise = path.z > 0.0 ? path.y * metres / path.z : 0.0;
            const float linear_rise_limit = 0.001;
            float average = abs(rise) < linear_rise_limit ? 1.0 - rise * 0.5
                : (1.0 - exp(min(-rise, 80.0))) / rise;
            float t = exp(-tail.a * metres * average);
            lit.rgb += lit.a * tail.rgb * (1.0 - t);
            lit.a *= t;
        }
    }
    return linear * lit.a + lit.rgb;
}

vec3 froxel_compose(vec3 linear, uvec2 p, uvec2 dims, float ray_m) {
    if (scene.pad0 == 0u) return linear;
    vec2 uv = (vec2(p) + 0.5) / vec2(dims);
    if (scene.scope_mask.w > 1.0) {
        vec2 screen = 2.0 * uv - 1.0;
        vec2 delta = (screen - scene.scope_mask.xy) * vec2(scene.view_forward.w, 1.0);
        if (dot(delta,delta) < scene.scope_mask.z * scene.scope_mask.z) {
            uv = 0.5 + 0.5 * (screen - scene.scope_offset.xy) / scene.scope_mask.w;
        }
    }
    return froxel_lookup(linear, uv, ray_m);
}
