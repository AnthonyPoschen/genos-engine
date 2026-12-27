// Analytic height texture of clipped turf. Each cell holds a folded, tapered
// leaf. Its longitudinal crest gives both height in metres and the XZ slope.
// Four overlapping layers share an 8 m repeat to retain millimetre precision
// in eye-relative views far from the map origin.
vec3 turf_leaf(vec2 p, vec2 axis, vec2 frequency) {
    vec2 across = vec2(-axis.y, axis.x);
    vec2 uv = vec2(dot(p, across), dot(p, axis)) * frequency;
    vec2 cell = floor(uv);
    vec3 h = fract(vec3(cell.xyx) * vec3(.1031, .1030, .0973));
    h += dot(h, h.yzx + 33.33);
    vec2 jitter = fract((h.xx + h.yz) * h.zy) - .5;
    vec2 q = fract(uv) * 2. - 1.;
    float lean = jitter.x * .65;
    float x = q.x + lean * q.y + jitter.y * .26;
    float y = q.y;
    float ridge = max(0., 1. - 2.4 * x * x);
    float tip = 1. - y * y;
    float height = .0038 + .002 * jitter.y;
    float du = -4.8 * x * tip;
    float dv = lean * du - 2. * y * ridge;
    vec2 slope = 2. * height * (du * frequency.x * across + dv * frequency.y * axis);
    return vec3(ridge * tip * height, slope);
}

// World-space leaf fall. Hash each cell in six rotated grids so leaves
// overlap and collect in pockets. No textures or per-leaf instances.
vec3 litter_random(vec2 cell) {
    vec3 v = fract(cell.xyx * vec3(.1031, .1030, .0973));
    v += dot(v, v.yzx + 33.33);
    return fract((v.xxy + v.yzz) * v.zyx);
}

void forest_floor(vec2 p, float footprint, float mask, inout vec3 albedo, inout vec3 normal) {
    float grain = litter_random(floor(p * 180.)).x - .5;
    float fine = 1. - smoothstep(.002, .012, footprint);
    float patchiness = .5 + .26 * sin(p.x * 2. + sin(p.y * 4.)) + .22 * cos(p.y * 3. + p.x);
    vec3 earth = vec3(.073,.042,.022) * (.54 + .8 * patchiness + fine * grain * .65);
    earth += albedo * .085;
    float resolved = 1. - smoothstep(.016, .095, footprint);
    vec2 slope = vec2(0.);
    if (resolved > 0.) {
        vec3 duff = earth * .65;
        for (int i = 0; i < 6; ++i) {
            float layer = float(i);
            // Integer axes keep the repeat continuous across origin shifts.
            const vec2 axes[6] = vec2[6](vec2(4,1), vec2(-2,5), vec2(5,4),
                vec2(7,-3), vec2(3,9), vec2(9,6));
            vec2 r = axes[i];
            vec2 uv = vec2(dot(p,r), dot(p,vec2(-r.y,r.x))) + layer * vec2(2.41,.77);
            vec3 h = litter_random(floor(uv) + layer * 213.);
            if (h.x > .33 + .66 * patchiness) continue;
            vec2 q = fract(uv) - .5 - (h.yz - .5) * .18;
            float a = 6.283185 * fract(h.y * 5. + h.z);
            vec2 axis = vec2(cos(a),sin(a));
            vec2 side = vec2(-axis.y,axis.x);
            float u = dot(q, axis) / (.26 + .16 * h.z);
            float v = dot(q, side) + .028 * (u*u - .25);
            bool twig = h.z < .16;
            v /= twig ? .011 : (.085 + .125 * h.x);
            float shape = u*u + (twig ? v*v : abs(v)*(.8 + .44*u));
            float edge = clamp(footprint * (4. + layer) * 5., .03, .45);
            float alpha = 1. - smoothstep(1.-edge, 1.+edge, shape);
            vec3 colour = mix(vec3(.055,.022,.009),vec3(.285,.132,.048),h.z*h.z);
            if (h.x < .1) colour = vec3(.07,.145,.033) * (.45 + h.y);
            if (twig) colour = vec3(.20,.11,.048);
            float rib = (1.-smoothstep(.02,.09,abs(v))) * fine;
            float veins = cos((u - .4 * abs(v))*37.) * fine;
            colour *= .76 + .26 * v + .31 * grain * fine + .12 * veins + .65 * rib;
            duff *= .68 + .32 * smoothstep(.98,1.42,shape);
            duff = mix(duff,colour,alpha);
            slope = mix(slope,side * (.34 * sign(v) + .08 * veins) + axis * u * .13,alpha);
        }
        earth = mix(earth,duff,resolved);
    }
    normal = normalize(normal + vec3(slope.x,0.,slope.y)*mask*resolved);
    albedo = mix(albedo,earth,mask);
}

void turf_material(vec2 p, float footprint, float mask, inout vec3 albedo, inout vec3 normal) {
    if (mask < 0.) {
        forest_floor(p, footprint, -mask, albedo, normal);
        return;
    }
    float weight = mask * (1. - smoothstep(.004, .026, footprint));
    if (weight <= 0.) return;
    vec3 leaf = turf_leaf(p, vec2(.6, .8), vec2(95., 20.));
    vec3 b = turf_leaf(p, vec2(-.8, .6), vec2(80., 25.));
    vec3 c = turf_leaf(p, vec2(0., 1.), vec2(110., 27.));
    vec3 d = turf_leaf(p, vec2(1., 0.), vec2(87., 24.));
    if (b.x > leaf.x) leaf = b;
    if (c.x > leaf.x) leaf = c;
    if (d.x > leaf.x) leaf = d;
    float crest = clamp(leaf.x * 220., 0., 1.);
    vec3 colour = mix(vec3(.30, .39, .20), vec3(1.25, 1.52, .84), crest);
    albedo *= mix(vec3(1.), colour, weight);
    vec3 slope = vec3(leaf.y, 0., leaf.z);
    normal = normalize(normal - .60 * weight * (slope - normal * dot(normal, slope)));
}
