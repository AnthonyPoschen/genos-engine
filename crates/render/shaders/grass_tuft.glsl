// One triangle in the resident vertex buffer supplies a whole spray of
// stems. The low byte of the instance number selects the stem. Successive
// groups of four start at a common crown on the anchor's ground plane.
vec2 tuft_heading(float turns) {
    const float tau = 6.2831853;
    float a = turns * tau;
    return vec2(cos(a), sin(a));
}

// Match Wind::sample without stepping springs or uploading a per-tuft pose.
vec2 tuft_wind(uint address, vec3 root, float range) {
    const vec2 calm_range = vec2(85., 320.);
    if (address == 0u || range >= calm_range.y) return vec2(0.);
    BoneDq sample_air = bones.items[address - 1u];
    vec3 velocity = sample_air.real.xyz;
    vec3 p = root - velocity * sample_air.real.w;
    const vec3 broad = vec3(0.41, 0.18, 0.32);
    const vec3 ripple = vec3(-0.79, 0.53, 1.28);
    const vec2 strength = vec2(0.7, 0.3);
    const float phase_scale = 3.;
    const float bend = 0.09;
    vec2 phase = vec2(dot(p, broad), dot(p, ripple)) + sample_air.dual.y * vec2(1., phase_scale);
    float gust = 1. + sample_air.dual.x * dot(strength, sin(phase));
    return velocity.xz * (gust * bend * (1. - smoothstep(calm_range.x, calm_range.y, range)));
}

void grass_tuft(Instance item, vec2 uv, uvec4 joints, vec4 weights,
                inout vec3 position, inout vec3 normal, inout vec3 albedo) {
    const uint copies_mask = 255u;
    const float seed_scale = 1. / 65535.;
    const float golden = 0.61803399;
    const float crown_step = 0.75487767;
    const float seed_stride = 19.717;
    const float crown_stride = 37.35;
    const float scatter = 0.12;
    const float group_size = 4.;
    float side = float(joints.y);
    float seed = float(joints.w) * seed_scale;
    float i = float(uint(gl_InstanceIndex) & copies_mask);
    float group = floor(i / group_size);
    float phase = fract(seed * seed_stride + golden * i);
    float crown = fract(seed * crown_stride + group * crown_step);
    vec2 radial = tuft_heading(seed + golden * group);
    vec2 heading = tuft_heading(seed * crown_stride + i * crown_step);
    const float envelope = 0.88;
    vec2 offset = (radial * (envelope * sqrt(crown)) + heading * (scatter * phase)) * weights.z * side;
    position.xz += offset;
    position.y += dot(normal.xz, offset) / normal.y;
    float range = distance(position, scene.eye.xyz);

    // Adjacent grids share the dense stands but vary individual crowns.
    vec2 band = grass_bands(position.xz);
    float density = grass_density(band);
    const vec2 meadow_range = vec2(48., 195.);
    float meadow = smoothstep(meadow_range.x, meadow_range.y, range);
    const vec2 wave = vec2(4.17, 3.91);
    const vec2 curl = vec2(2.37, 2.19);
    vec2 field = position.xz / side;
    vec2 contour = sin(field * wave + curl * cos(field.yx * curl));
    const float phase_bias = 0.5;
    const vec3 mix_weight = vec3(0.68, 0.20, 0.12);
    float stand = phase_bias + phase_bias * phase_bias * (contour.x + contour.y);
    float local = dot(mix_weight, vec3(stand, seed, phase));
    const float overlap = 0.92;
    float thicket = density * meadow;
    float linger = mix(local, 1., overlap * thicket);
    float d = range / side;
    const vec2 enter_band = vec2(0.74, 1.94);
    const vec2 exit_band = vec2(2.1, 3.95);
    const vec2 thin = vec2(1.68, 4.28);
    const vec2 thick = vec2(3.33, 6.);
    const float last = 2.05;
    const float enter_shift = 0.7;
    const float near_shift = 0.72;
    float enter = smoothstep(enter_band.x, enter_band.y, d + enter_shift * linger + (joints.y == 4u ? near_shift : 0.));
    // The last grid extends the view across a valley without adding a
    // second kilometre of geometry on a vertical climb.
    const float max_vertical_spacing = 256.;
    float reach = max(d, abs(position.y - scene.eye.y) / max_vertical_spacing);
    vec2 fade = mix(exit_band + last * local, mix(thin, thick, linger), meadow);
    float leave = 1. - smoothstep(fade.x, fade.y, reach);
    float area = joints.x == 0u ? 1. : enter * leave;
    if (area == 0.) {
        normal = vec3(0, 1, 0);
        return;
    }
    float height = sqrt(sqrt(area));
    float width = height * height * height;

    vec2 air;
    if (item.ids.w >= 4u) {
        vec2 q = clamp(weights.xy + offset / side, 0., 1.);
        uint base = item.ids.z;
        air = mix(mix(bones.items[base].dual.xz, bones.items[base+1u].dual.xz, q.x),
                  mix(bones.items[base+2u].dual.xz, bones.items[base+3u].dual.xz, q.x), q.y);
    } else {
        air = tuft_wind(item.ids.z, position, range);
    }

    uint species = (joints.z & 3u) - 1u;
    const vec3 flex = vec3(1.25, 0.96, 0.62);
    const vec3 lean = vec3(0.7, 0.44, 0.28);
    const vec3 breadth = vec3(0.74, 1., 0.86);
    const vec3 growth = vec3(0.54, 0.30, 0.18);
    const vec2 angle = vec2(0.52, 0.58);
    float t = uv.x == 0. ? 1. : 0.;
    const float clump_height = 0.28;
    float length_m = uv.y * height * (dot(growth, vec3(1., phase, seed)) + clump_height * stand);
    vec2 axis = air * flex[species] + heading * lean[species] * dot(angle, vec2(1., phase));
    vec3 stem = normalize(vec3(axis.x, 1., axis.y));
    const float fine = 0.18;
    const float medium = 0.128;
    const float distant = 0.115;
    const float max_scale = 64.;
    const vec2 broaden = vec2(28., 155.);
    const float compensation = 0.68;
    float half_width = joints.y == 4u ? fine : joints.y == 8u ? medium : distant * max(1., side / max_scale);
    // As blades become narrower than a pixel, let groups of leaves share
    // the same silhouette. Avoid changing size abruptly at grid boundaries.
    half_width *= 1. + compensation * smoothstep(broaden.x, broaden.y, range);
    const vec2 valley = vec2(375., 870.);
    const float far_fill = 0.95;
    half_width *= 1. + far_fill * smoothstep(valley.x, valley.y, range);
    // Keep distant groups upright as their blades become subpixel.
    // A narrow field of view still resolves the original silhouette.
    float span = scene.view_up.w > 0. ? scene.view_up.w : range * scene.view_right.w;
    const vec2 crown_span = vec2(64., 460.);
    const vec2 crown_lift = vec2(0.82, 2.1);
    const float tuft_fill = 0.60;
    const float lift_taper = 0.52;
    float lift = smoothstep(crown_span.x, crown_span.y, span) * mix(crown_lift.x, crown_lift.y, density);
    half_width *= (1. + tuft_fill * thicket) / (1. + lift * lift_taper);
    float blade = half_width * weights.w * side * width * breadth[species];
    // Keep wide silhouettes inside the painted footprint, even at an
    // erased edge. Both ends of the base lie on the same ground plane.
    float room = max(0., weights.z * side - length(offset));
    vec2 edge = vec2(-heading.y, heading.x) * (uv.x * min(blade, room));
    length_m += min(room, length_m * lift);
    position.xz += edge;
    position.y += dot(normal.xz, edge) / normal.y;
    position += stem * (t * length_m);
    const float tip_normal = 0.28;
    normal = normalize(mix(vec3(0,1,0), stem, tip_normal));

    if (joints.z > 3u) {
        const float dry_scale = 2. / 16382.;
        float dry = float((joints.z >> 2u) - 1u) * dry_scale - 1.;
        const vec3 straw = vec3(0.47, 0.456, 0.174);
        const vec3 oat = vec3(0.72, 0.6, 0.30);
        const vec3 warmth = vec3(0.14, 0.28, 0.12);
        const float ear = 0.10;
        const float dry_bias = 0.5;
        vec3 leaf = mix(albedo, straw, dot(warmth, vec3(1., phase, dry + dry_bias)));
        if (species == 2u && phase < ear) leaf = mix(leaf, oat, t);
        const vec2 taper = vec2(0.53, 0.41);
        const float half_span = 14.;
        const float maximum = 0.86;
        float blend = maximum * span / (span + half_span);
        const vec3 grain = vec3(0.70, 0.115, 0.415);
        const vec2 far_band = vec2(38., 237.);
        const float tip_fill = 0.049;
        // At long range only a fraction of sunlit tips hit a sample.
        float tips = smoothstep(far_band.x, far_band.y, range * (1. + thicket));
        float light = dot(grain, vec3(1., t, phase)) + tip_fill * tips;
        // Let the last slivers approach the mean light of their stand.
        const float mean_light = 0.97;
        float fringe = meadow * (1. - height * height);
        vec3 canopy = grass_stand(band, dry, 0.) * mix(light, mean_light, fringe);
        albedo = mix(leaf * dot(taper, vec2(1.,t)), canopy, blend);
    }
}
