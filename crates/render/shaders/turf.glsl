// World-space leaf fall. Hash each cell in rotated grids so leaves
// overlap and collect in pockets. No textures or per-leaf instances.
vec3 litter_random(vec2 cell) {
    vec3 v = fract(cell.xyx * vec3(.1031, .1030, .0973));
    v += dot(v, v.yzx + 33.33);
    return fract((v.xxy + v.yzz) * v.zyx);
}

// Interpolate across the wrapped cells so snapping the origin never moves the soil.
float soil_noise(vec2 p, float rate) {
    vec2 cell = floor(p * rate);
    vec2 t = smoothstep(vec2(0.), vec2(1.), fract(p * rate));
    float period = 8. * rate;
    vec2 a = mod(cell, period);
    vec2 b = mod(cell + 1., period);
    return mix(mix(litter_random(a).y, litter_random(vec2(b.x,a.y)).y, t.x),
               mix(litter_random(vec2(a.x,b.y)).y, litter_random(b).y, t.x), t.y) - .5;
}

// Sparse outliers reach past the dark humus. Shared hollows open bare
// pockets through several overlapping layers of leaves.
float litter_fill(vec2 point, float amount) {
    float drift = .21 * patch_noise(point, .41, 827u) + .09 * patch_noise(point, .13, 233u);
    return clamp(amount + drift * smoothstep(0., .42, amount), 0., 1.);
}

void forest_floor(vec2 p, float footprint, float mask, PatchMap patches, inout vec3 albedo, inout vec3 normal) {
    float grain = litter_random(floor(p * 180.)).x - .5;
    float fine = 1. - smoothstep(.002, .012, footprint);
    float patchiness = .55 + .65 * soil_noise(p, 1.25) + .35 * soil_noise(p, 4.);
    vec3 earth = vec3(.073,.042,.022) * (.54 + .8 * patchiness + fine * grain * .65);
    bool discrete = patches.layers.y != 0u;
    if (!discrete) earth += albedo * .085;
    float fill = discrete ? litter_fill(patches.point, patches.litter) : mask;
    float humus = discrete ? smoothstep(.29, .94, fill) : 1.;
    vec3 underlying = mix(albedo, earth, humus);
    float resolved = 1. - smoothstep(.016, .095, footprint);
    vec2 slope = vec2(0.);
    if (resolved > 0.) {
        vec3 duff = mix(albedo, earth * .65, humus);
        for (int i = 0; i < (discrete ? 10 : 6); ++i) {
            float layer = float(i);
            // Integer axes keep the repeat continuous across origin shifts.
            const vec2 axes[10] = vec2[10](vec2(4,1), vec2(-2,5), vec2(5,4),
                vec2(7,-3), vec2(3,9), vec2(9,6), vec2(-5,2), vec2(4,-5), vec2(8,1), vec2(-3,7));
            vec2 r = axes[i];
            vec2 uv = vec2(dot(p,r), dot(p,vec2(-r.y,r.x))) + layer * vec2(2.41,.77);
            vec3 h = litter_random(floor(uv) + layer * 213.);
            const float base_litter_density = .33;
            if (!discrete && h.x > base_litter_density + .66 * patchiness) continue;
            vec2 q = fract(uv) - .5 - (h.yz - .5) * .18;
            float a = 6.283185 * fract(h.y * 5. + h.z);
            vec2 axis = vec2(cos(a),sin(a));
            vec2 side = vec2(-axis.y,axis.x);
            float u = dot(q, axis) / (.26 + .16 * h.z);
            float v = dot(q, side) + .028 * (u*u - .25);
            const float twig_probability = .16;
            bool twig = h.z < twig_probability;
            v /= twig ? .011 : (.085 + .125 * h.x);
            float shape = u*u + (twig ? v*v : abs(v)*(.8 + .44*u));
            float edge = clamp(footprint * (4. + layer) * 5., .03, .45);
            float alpha = 1. - smoothstep(1.-edge, 1.+edge, shape);
            const float litter_shape_limit = 1.45;
            if (shape > litter_shape_limit) continue;
            if (discrete) {
                // Test the leaf centre once per cell, including its shadow.
                vec2 delta = vec2(dot(q, vec2(r.x,-r.y)), dot(q, r.yx)) / dot(r,r);
                vec2 center = round((patches.point - p) / 8.) * 8. + (p - delta);
                uint runner;
                float gap;
                float amount;
                surface_layer(center, patches.layers.x, patches.layers.y, runner, gap, amount);
                float density = litter_fill(center, amount);
                const float roll_layer_stride = 97.;
                const float roll_offset = 31.;
                float roll = litter_random(floor(uv) + layer * roll_layer_stride + roll_offset).z;
                if (roll >= density) continue;
            }
            vec3 colour = mix(vec3(.055,.022,.009),vec3(.285,.132,.048),h.z*h.z);
            const float green_leaf_probability = .1;
            if (h.x < green_leaf_probability) colour = vec3(.07,.145,.033) * (.45 + h.y);
            if (twig) colour = vec3(.20,.11,.048);
            float rib = (1.-smoothstep(.02,.09,abs(v))) * fine;
            float veins = cos((u - .4 * abs(v))*37.) * fine;
            colour *= .76 + .26 * v + .31 * grain * fine + .12 * veins + .65 * rib;
            if (patches.wet >= 0. && fine > 0.) {
                // Dark decomposed patches eat away the margins first.
                float rot = soil_noise(p, 46.) + .54 * soil_noise(p, 103.) + .36 * patches.wet;
                float damage = smoothstep(.34, .66, rot + .27 * shape) * fine;
                if (!twig) alpha *= 1. - damage;
                float vein = pow(.5 + .5 * cos(32. * (u - .45 * abs(v) + .07 * v*v)), 6.);
                colour *= 1. + fine * (.36 * vein - .49 * rot) - .35 * damage;
                colour += vec3(.053,.032,.009) * rib;
            }
            duff *= .68 + .32 * smoothstep(.98,1.42,shape);
            duff = mix(duff,colour,alpha);
            slope = mix(slope,side * (.34 * sign(v) + .08 * veins) + axis * u * .13,alpha);
        }
        underlying = mix(underlying,duff,resolved);
    }
    float amount = discrete ? 1. : mask;
    normal = normalize(normal + vec3(slope.x,0.,slope.y)*amount*resolved);
    albedo = mix(albedo,underlying,amount);
}

// Warm earth with scattered chips of stone. Integer grid axes make the
// grain and relief continuous across the 8 m camera origin shifts.
void dirt_floor(vec2 p, float footprint, float mask, inout vec3 albedo, inout vec3 normal) {
    float fine = 1. - smoothstep(.002, .012, footprint);
    vec3 grain = litter_random(floor(p * 180.)) - .5;
    float ruts = soil_noise(p, 1.5) + .58 * soil_noise(p, 6.) + .35 * soil_noise(p, 24.) * (1. - smoothstep(.012, .04, footprint));
    vec3 soil = vec3(.235,.108,.056) * (1. + .46 * ruts + fine * grain.x * .78);
    vec2 slope = grain.yz * .32 * fine;
    for (int i = 0; i < 2; ++i) {
        vec2 r = i == 0 ? vec2(18., 13.) : vec2(4., -7.);
        float scale = length(r);
        float resolved = 1. - smoothstep(.05, .35, footprint * scale);
        if (resolved == 0.) continue;
        mat2 grid = mat2(r, vec2(-r.y, r.x));
        vec2 uv = p * grid;
        vec3 h = litter_random(floor(uv));
        const float base_stone_threshold = .55;
        if (h.x < base_stone_threshold + .48 * ruts) continue;
        vec3 shape = litter_random(floor(uv) + 79.);
        float size = .23 + .78 * shape.y;
        vec2 q = fract(uv) - .5 + (h.yz - .5) * (.88 - .51 * size);
        float angle = shape.x * 6.283185;
        vec2 axis = vec2(cos(angle), sin(angle));
        vec2 local = vec2(dot(q, axis), dot(q, vec2(-axis.y,axis.x)));
        local *= vec2(3.55, 4. + 3. * shape.z);
        float d = (length(local) + .17 * abs(local.x + .55 * local.y)) / size;
        q *= 4.;
        float edge = clamp(footprint * scale * 2., .06, .5);
        float chip = resolved * (1. - smoothstep(1. - edge, 1. + edge, d));
        vec3 stone = mix(vec3(.135,.079,.054), vec3(.48,.335,.22), shape.z);
        soil *= 1. - .38 * resolved * (1. - smoothstep(.96, 1.4, d));
        soil = mix(soil, stone * (1. + grain.x * fine * .5), chip);
        slope = mix(slope, grid * q * (.68 / scale), chip);
    }
    normal = normalize(normal + vec3(slope.x,0.,slope.y) * mask);
    albedo = mix(albedo,soil,mask);
}

// At walking distance the gaps between tufts expose soil and dead stems.
// As the gaps shrink below a pixel the meadow represents the whole stand.
void grass_floor(vec2 p, float footprint, float mask, inout vec3 albedo, inout vec3 normal) {
    float resolved = mask * (1. - smoothstep(.008, .045, footprint));
    if (resolved <= 0.) return;
    vec3 earth = albedo;
    vec3 relief = normal;
    dirt_floor(p, footprint, 1., earth, relief);
    float moisture = .86 * soil_noise(p, 1.) + .54 * soil_noise(p, 3.75);
    float roots = moisture + .46 * soil_noise(p, 13.) + .24 * soil_noise(p, 46.);
    vec3 mulch = earth * mix(vec3(.68, .80, .68), vec3(.27, .40, .30), smoothstep(-.35, .38, moisture));
    vec3 moss = mix(vec3(.038,.060,.017), vec3(.151,.184,.048), smoothstep(-.32, .38, moisture));
    moss *= .92 + 1.4 * soil_noise(p, 32.);
    mulch = mix(mulch, moss, smoothstep(-.23, .17, roots));

    float fine = 1. - smoothstep(.003, .012, footprint);
    if (fine > 0.) {
        for (int i = 0; i < 3; ++i) {
            vec2 r = i == 0 ? vec2(7., 3.) : (i == 1 ? vec2(-4., 11.) : vec2(13., 9.));
            vec2 uv = p * mat2(r, vec2(-r.y, r.x));
            vec3 h = litter_random(floor(uv) + float(i) * 73.);
            const float base_straw_threshold = .36;
            if (h.z < base_straw_threshold + .5 * moisture) continue;
            vec2 q = fract(uv) - .5 + (h.xy - .5) * .34;
            float angle = 6.283185 * fract(h.z * 7. + h.y);
            vec2 axis = vec2(cos(angle), sin(angle));
            float along = dot(q,axis);
            float across = dot(q,vec2(-axis.y,axis.x)) + (h.x - .5) * along * along;
            float d = abs(across) + max(0., abs(along) - .16 - .15 * h.y);
            float aa = max(.003, .5 * footprint * length(r));
            float straw = 1. - smoothstep(.014 - aa, .014 + aa, d);
            vec3 fibre = mix(vec3(.065,.039,.012), vec3(.32,.21,.085), h.x);
            mulch = mix(mulch, fibre, fine * straw);
        }
    }
    albedo = mix(albedo, mulch, resolved);
    normal = normalize(mix(normal, relief, resolved));
}

void turf_material(vec2 p, float footprint, float mask, float dirt, PatchMap patches,
                   inout vec3 albedo, inout vec3 normal) {
    if (mask > 0. && dirt < 1.) grass_floor(p, footprint, mask / (1. - dirt), albedo, normal);
    if (mask < 0. && patches.layers.y == 0u && dirt < 1.) {
        forest_floor(p, footprint, -mask / (1. - dirt), patches, albedo, normal);
    }
    float soil = dirt + (patches.layers.y != 0u ? max(-mask, 0.) : 0.);
    if (soil > 0.) dirt_floor(p, footprint, soil, albedo, normal);
    const float litter_footprint_limit = .095;
    if (patches.layers.y != 0u && (patches.litter > 0. || footprint < litter_footprint_limit)) {
        forest_floor(p, footprint, max(-mask, 0.), patches, albedo, normal);
    }
}

void painted_floor(vec2 p, vec3 turf, PatchMap patches, vec4 paint, inout vec3 albedo, inout vec3 normal) {
    float footprint = turf.y;
    float grade = 1. - smoothstep(.71, .99, normal.y);
    float ground = max(abs(turf.x) + turf.z, max(0., patches.litter));
    float amount = min(1., ground + paint.a * patches.relief);
    turf.xz /= max(.0001, 1. - paint.a);
    turf_material(p, footprint, turf.x, turf.z, patches, albedo, normal);
    albedo = albedo * (1. - paint.a) + paint.rgb;
    if (amount <= 0.) return;

    float drainage = filtered_patch(patches.point, footprint, 9., 18343u);
    float banks = filtered_patch(patches.point, footprint, 1.6, 875u);
    float moisture = smoothstep(-.82, 1., .63 * drainage + .39 * banks - .83 * grade);
    if (patches.wet >= 0.) {
        float routed = smoothstep(.05, .87, patches.wet + .16 * banks + .08 * drainage);
        moisture = mix(moisture, routed, patches.runoff_weight);
    }
    float grain = 0.;
    vec2 relief = vec2(0.);
    const vec3 rates = vec3(3., 15., 74.);
    for (int i = 0; i < 3; ++i) {
        float rate = rates[i];
        float fade = 1. - smoothstep(.14, .84, footprint * rate);
        if (fade == 0.) break;
        vec4 field = terrain_noise(vec3(p * rate, float(i)));
        grain += fade * field.w;
        relief += fade * field.xy;
    }
    vec3 dry = mix(vec3(1.04, .98, .87), vec3(1.16, 1.12, 1.07), grade);
    vec3 damp = mix(vec3(.68, .77, .68), vec3(.73, .86, .67), max(turf.x, 0.));
    // Keep the warm mineral hue of bare earth distinct from cooler humus.
    float mineral = turf.z + (patches.layers.y != 0u ? max(-turf.x, 0.) : 0.);
    damp.r += .105 * clamp(mineral, 0., 1.);
    dry.g += .07 * clamp(-turf.x, 0., 1.);
    if (patches.wet >= 0.) {
        float film = smoothstep(.46, .98, moisture + .36 * grain + .24 * banks);
        vec3 stain = mix(vec3(.85,.90,.89), vec3(.55,.77,.58), film);
        damp *= mix(vec3(1.), stain, patches.runoff_weight);
        float fine = 1. - smoothstep(.002, .013, footprint);
        if (fine > 0.) {
            vec3 crumbs = litter_random(floor(p * 235.)) - .5;
            grain += fine * (1.55 * crumbs.x + .64 * soil_noise(p, 85.));
            relief += fine * crumbs.yz * 2.;
        }
    }
    vec3 tint = mix(dry, damp, moisture) * (1. + .21 * grain + .06 * banks);
    albedo *= mix(vec3(1.), max(tint, vec3(.22)), amount);
    vec3 bump = vec3(relief.x, 0., relief.y);
    bump -= normal * dot(normal, bump);
    normal = normalize(normal - bump * amount * (.055 + .065 * grade));
}
