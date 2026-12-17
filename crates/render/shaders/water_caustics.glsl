// Short optical ripples focus sunlight on the opaque receiver. They do not
// change the height field used for displacement or buoyancy.
float focused_light(vec2 entry, float depth, float footprint) {
    // Four crossing wave trains. kx,kz are wave numbers in radians per metre.
    const vec4 kx = vec4(6.1, -2.7, 8.0, 3.4);
    const vec4 kz = vec4(2.3, 7.1, -6.2, -9.5);
    const vec4 amplitude = vec4(0.044, 0.034, 0.013, 0.009);
    const vec4 frequency = vec4(2.1, 2.6, 3.1, 3.6);
    const float bend = 1.0 - 1.0 / WATER_IOR;
    const float focus_depth = 4.0;
    const float line_width = 0.18;
    const float warp = 0.23;
    const mat2 broad = mat2(1.3, -1.6, 1.8, 0.9);
    const vec2 drift = vec2(0.74, 0.61);
    float time = water.surface.x;
    vec2 p = entry + warp * sin(broad * entry - time * drift);
    vec4 phase = p.x * kx + p.y * kz - time * frequency;
    // Small-slope Snell approximation. Compressing the footprint of the
    // refracted sun rays raises irradiance. Bound the peak at a fold.
    vec4 scale = min(depth, focus_depth) * bend * amplitude;
    vec4 curvature = scale * cos(phase);
    float xx = 1.0 - dot(curvature, kx * kx);
    float xz = -dot(curvature, kx * kz);
    float zz = 1.0 - dot(curvature, kz * kz);
    float area = abs(xx * zz - xz * xz);
    // Estimate how much the determinant varies over one receiver pixel.
    // Widen subpixel folds and reduce their peak to prevent sparkling.
    vec4 derivative = scale * sin(phase) * (zz * kx * kx + xx * kz * kz - NDC_SCALE * xz * kx * kz);
    float blur = footprint * length(vec2(dot(kx, derivative), dot(kz, derivative)));
    float width = length(vec2(line_width, blur));
    const float halo = 0.24;
    const float outer = 0.76;
    float fringe = length(vec2(outer, blur));
    return mix((1.0 - smoothstep(0.0, width, area)) * line_width / width,
               (1.0 - smoothstep(0.0, fringe, area)) * outer / fringe, halo);
}

float river_focus(vec2 entry, float depth, float footprint) {
    const float quarter_turn = 1.57079633;
    const float bend = 1.0 - 1.0 / WATER_IOR;
    const float focus_depth = 3.0;
    const float gain = 0.26;
    // First-order change in ray density from the curvature of the same optical ripples.
    vec4 height = RIVER_HEIGHT * river_ripples(entry, quarter_turn);
    vec4 filter_weight = 1.0 / (1.0 + RIVER_K2 * footprint * footprint);
    float focus = min(depth, focus_depth) * bend * dot(height * RIVER_K2, filter_weight);
    return gain * focus;
}

vec3 caustic_receiver(vec3 base, vec2 uv, float surface_y) {
    if (water.right.w == 0.0 || water.sun.y <= 0.0) return base;
    float d = textureLod(scene_depth, uv, 0.0).r;
    if (d >= 1.0) return base;
    vec2 screen = (uv * NDC_SCALE - 1.0) * vec2(water.up.w, 1.0) * water.eye.w;
    vec3 view = water.forward.xyz + screen.x * water.right.xyz - screen.y * water.up.xyz;
    float z = forward_distance(d);
    vec3 hit = z * view;
    float depth = surface_y - hit.y;
    const float bed_margin = 0.15;
    if (depth <= 0.0 || depth > v_albedo.z + bed_margin) return base;

    const float fade_near = 8.0;
    const float fade_far = 20.0;
    const float gain = 1.6;
    const float river_contrast = 0.18;
    const float through_surface = 0.40;
    bool river = v_river.x > GRADE_HALF;
    float range = river ? length(hit) : z;
    float visibility = 1.0 - smoothstep(fade_near, fade_far, range);
    if (visibility <= 0.0) return base;
    // Trace back to the entry point on the mean plane. Both camera paths
    // use the same receiver coordinates. Never project a pattern on the sky.
    vec3 down = refract(-water.sun.xyz, vec3(0.0, 1.0, 0.0), 1.0 / WATER_IOR);
    vec2 entry = water.eye.xz + hit.xz + down.xz * (depth / down.y);
    const float min_slope = 0.25;
    float incidence = river ? abs(hit.y) / max(DEPTH_ALONG_EPS, range) : abs(view.y);
    float footprint = range * water.eye.w / (water.params.w * max(min_slope, incidence));
    vec3 sunlight = water.sunlight.rgb;
    if (river) {
        sunlight *= river_focus(entry, depth, footprint);
        sunlight = clamp(sunlight, -river_contrast, river_contrast);
    } else {
        sunlight *= gain * focused_light(entry, depth, footprint);
    }
    // Refraction through a rippled surface spreads small light patches.
    if (v_shade < 0.0) sunlight *= through_surface;
    float pass = 1.0 - reflection_fresnel(WATER_IOR, water.sun.y);
    return base * (1.0 + pass * visibility * sunlight);
}
