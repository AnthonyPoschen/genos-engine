#ifndef GENOS_WEATHER_GRID
#define GENOS_WEATHER_GRID
#define MIN_SURFACE_AIR_RANGE_M 1000.0
#define MAX_PACKED_AIR_DEPTH 32.0
#define AIR_RANGE_UNIT_M 16.0
#define MAX_LOCAL_GRID_SPACING_M 1024.0
#define FOG_TOP_M 220.0
#define LOW_CLOUD_BASE_M 200.0
#define UPPER_CLOUD_BASE_M 720.0
#define OPAQUE_AIR_DEPTH 16.0

// Average of a clamped linear ramp on [a,b]. Clip the ramp first to
// avoid subtracting two large antiderivatives on near-horizontal rays.
float mean_ramp(vec2 range_m, float lo, float hi) {
    float a = range_m.x, b = range_m.y;
    if (b <= lo) return 0.0;
    if (a >= hi) return 1.0;
    vec2 limits = clamp(range_m,lo,hi);
    float centre = ((limits.x-lo)+(limits.y-lo)) * (0.5/(hi-lo));
    if (a == b) return centre;
    return (centre*(limits.y-limits.x) + (b-limits.y))/(b-a);
}

// Same piecewise linear basis as CLOUD_KNOTS in genos-scene. Each
// shoulder returns the mass removed at the corresponding outer edge.
float particle_profile(int layer, vec2 range_m) {
    float blend = mean_ramp(range_m,UPPER_CLOUD_BASE_M,880.0);
    if (layer == 0) return 1.5*mean_ramp(range_m,LOW_CLOUD_BASE_M,300.0)
                         - 0.5*mean_ramp(range_m,300.0,400.0) - blend;
    return blend + 0.5*mean_ramp(range_m,2600.0,2800.0)
                 - 1.5*mean_ramp(range_m,2800.0,3000.0);
}

// Integral of the symmetric cubic storm profile, measured from its centre.
float storm_integral(float t) {
    vec2 d = max(vec2(1.0,0.5) - abs(t),vec2(0.0));
    d *= d;
    return sign(t)*(1.0 - (4.0/3.0)*dot(d*d,vec2(1.0,-4.0)));
}

float storm_mean(vec2 t) {
    const float MIN_STORM_INTEGRAL_SPAN = 0.001;
    if (t.y-t.x > MIN_STORM_INTEGRAL_SPAN)
        return (storm_integral(t.y)-storm_integral(t.x))/(t.y-t.x);
    vec2 d = max(vec2(1.0,0.5)-abs(0.5*(t.x+t.y)),vec2(0.0));
    return (16.0/3.0)*dot(d*d*d,vec2(1.0,-4.0));
}

// Altitudes are absolute. The shoulders and wind-spread anvil must
// remain level across changes in the ground underneath them.
const vec4 spread_centre = vec4(3900.0,5900.0,8100.0,10500.0);
const vec4 spread_half = vec4(1200.0,1350.0,1500.0,1100.0);
vec4 spread_integral(vec4 t) {
    vec4 d = max(1.0-abs(t),vec4(0.0));
    return 0.5*sign(t)*(1.0-d*d);
}
float spread_at(uint at, vec2 heights) {
    const float ANVIL_BASE_M = 2700.0;
    const float ANVIL_TOP_M = 11600.0;
    if (heights.y <= ANVIL_BASE_M || heights.x >= ANVIL_TOP_M) return 0.0;
    vec4 density = uintBitsToFloat(scene.tail[at+3u]);
    if (all(equal(density,vec4(0.0)))) return 0.0;
    vec4 a = (heights.x-spread_centre)/spread_half;
    vec4 b = (heights.y-spread_centre)/spread_half;
    vec4 profile = heights.y-heights.x > 1.0
        ? (spread_integral(b)-spread_integral(a))/(b-a)
        : max(1.0-abs(0.5*(a+b)),vec4(0.0));
    return dot(density,profile);
}

// Evaluate each contributing profile at the same absolute altitude.
// Blending mixing ratios first would lift the whole bank at a cell face.
// Interpolate only convective growth above the 3 km deck. Hidden
// parent columns have no support. Keep the anvil at its own altitude.
float tower_rise(uint at, uint code) {
    return 160.0*(float(code)-192.0) + 0.625*(1.0+float(scene.tail[at+1u].y & 255u));
}

float tower_limit(uint grid, ivec2 size, vec2 p) {
    float spacing = uintBitsToFloat(scene.tail[grid+1u].x);

    vec2 f = fract(p-0.5);
    ivec2 lo = ivec2(floor(p-0.5));
    float growth = 0.0, support = 0.0, cover = 0.0, thickness = 0.0;
    for (int j=0;j<4;j++) {
        ivec2 offset = ivec2(j&1,j>>1);
        ivec2 c = clamp(lo+offset,ivec2(0),size-1);
        uint at = grid+3u+4u*uint(c.y*size.x+c.x);
        uvec2 data = scene.tail[at+2u].xy;
        if (data.y == 0u) continue;
        vec2 w = mix(1.0-f,f,vec2(offset));
        uint code = (data.x>>16u)&255u;
        support += w.x*w.y;
        // Negative rise narrows a bank at a clear margin.
        // Match the CPU profile without contracting dust or the anvil.
        float sigma = uintBitsToFloat(scene.tail[at+1u].y) * unpackUnorm2x16(data.x).x
                    * (1.0 - float(data.x >> 24u) / 255.0);
        float occupied = w.x*w.y*min(1.0,sigma*(spacing <= MAX_LOCAL_GRID_SPACING_M ? 320.0 : 2000.0));
        cover += occupied;
        // Codes 21..191 span one third to full depth. Fine banks
        // taper toward one third depth at a clear margin.
        thickness += occupied * clamp((float(code)-21.0)/170.0,0.0,1.0);
        if (code >= 192u) growth += w.x*w.y*tower_rise(at,code);
    }
    cover = max(cover,1e-6);
    float tower = smoothstep(0.0,160.0,growth/cover);
    support = max(support,1e-6);
    if (spacing <= MAX_LOCAL_GRID_SPACING_M) {
        // A full profile spans 2280 m. Release the cap as a tower grows.
        if (min(size.x,size.y) < 5) support = cover;
        return mix(1520.0*(thickness/support-1.0),10240.0,tower);
    }
    float rise = growth/support;
    float gap = 1.0 - cover/support;
    float taper = 1710.0*gap*(1.0-tower);
    return mix(10240.0,rise-taper,smoothstep(MAX_LOCAL_GRID_SPACING_M,2048.0,spacing));
}

// The third component is live support. Normalize only after filtering
// so a fine site's masked parent cannot introduce a step at a cell face.
vec4 particle_at(uint grid, ivec2 size, ivec2 cell, vec2 heights, float limit_m, float shoulder) {
    const float NEUTRAL_CLOUD_SHAPE_CODE = 191.0;
    cell = clamp(cell,ivec2(0),size-1);
    uint at = grid + 3u + 4u*uint(cell.y*size.x+cell.x);
    if (scene.tail[at+2u].y == 0u) return vec4(0.0);
    uvec4 upper = scene.tail[at+1u];
    vec2 fraction = vec2(unpackUnorm2x16(upper.w).y,unpackUnorm2x16(scene.tail[at+2u].x).x);
    vec2 profile = uintBitsToFloat(upper.xy) * fraction;
    vec2 h = heights - uintBitsToFloat(scene.tail[at].x);
    // Average the three low particle profiles over the vertical span.
    // The symmetric ramps match Column::fog_ramps in the CPU optical query.
    float fog = 0.0;
    if (h.x < FOG_TOP_M && (upper.z != 0u || (upper.w & 65535u) != 0u)) {
        float width = 10.0 + 0.25 * float((scene.tail[at+2u].w >> 16u) & 127u);
        vec3 ramps = vec3(mean_ramp(h,8.0,12.0),
                          mean_ramp(h,50.0-width,50.0+width),
                          mean_ramp(h,180.0,FOG_TOP_M));
        vec3 fog_fraction = vec3(unpackUnorm2x16(upper.z),unpackUnorm2x16(upper.w).x);
        vec3 fog_profile = uintBitsToFloat(scene.tail[at].yzw) * fog_fraction;
        fog = dot(fog_profile,vec3(1.0,ramps.xy)-ramps);
    }
    float spread = spread_at(at,heights);
    if (h.y <= LOW_CLOUD_BASE_M || all(equal(profile,vec2(0.0)))) return vec4(fog+spread,spread,1.0,spread);
    vec2 shape = unpackUnorm4x8(scene.tail[at+2u].x).zw;
    shape.x = round(shape.x * 255.0);
    float upper_weight = particle_profile(1,h);
    if (profile.y > 0.0 && shape.x > NEUTRAL_CLOUD_SHAPE_CODE && limit_m > 0.0) {
        float step_m = min(tower_rise(at,uint(shape.x)),limit_m);
        float stretch = 1.0 + step_m/2280.0;
        vec2 y = UPPER_CLOUD_BASE_M + (h-UPPER_CLOUD_BASE_M)/stretch;
        float foot = mean_ramp(y,UPPER_CLOUD_BASE_M,880.0)-mean_ramp(y,880.0,1900.0);
        float core = foot + (1610.0/2200.0)*storm_mean((y-1900.0)/1100.0);
        float tower = mix(particle_profile(1,y),core,clamp(stretch-2.0,0.0,1.0));
        upper_weight = mix(tower/stretch,upper_weight,shape.y);
    } else if (profile.y > 0.0 && shape.x <= NEUTRAL_CLOUD_SHAPE_CODE && (shape.x < NEUTRAL_CLOUD_SHAPE_CODE || limit_m < 0.0)) {
        shape.x = (shape.x + 64.0) / 255.0;
        float compact = clamp(3.5 - 6.0*shape.x,0.0,1.0);
        shape.x = min(shape.x,1.0+limit_m/2280.0);
        float attached = unpackUnorm4x8(upper.y).x;
        float pivot = 1900.0 - 1100.0 * attached;
        vec2 y = pivot + (h - pivot) / shape.x;
        float dense = clamp((profile.y*(1.0-shape.y)-0.012)/0.018,0.0,1.0);
        // Match WeatherGrid::storm_fraction at sparsely filled edges.
        float sparse = clamp(3.5 - 6.0*shape.x,0.0,1.0);
        float storm = max(sparse,dense) * min(1.0,4.0*(1.0-shape.x));
        float cloud = mix(particle_profile(1,y),storm_mean((y-1900.0)/1100.0),storm) / shape.x;
        upper_weight = mix(cloud * mix(1.0,shoulder,compact),upper_weight,shape.y);
    }
    float elevated = spread + profile.x*particle_profile(0,h)+profile.y*upper_weight;
    return vec4(fog+elevated,elevated,1.0,spread+profile.y*upper_weight);
}

vec4 particle_sample(uint grid, ivec2 size, vec2 p, vec2 heights) {
    float limit_m = tower_limit(grid,size,p);
    vec2 q = p - 0.5;
    ivec2 lo = ivec2(floor(q));
    vec2 f = fract(q);
    // Relative to linear weights, smoothstep(w) / w = w*(3-2*w).
    vec4 w = vec4(1.0-f,f);
    w *= 3.0-2.0*w;
    if (uintBitsToFloat(scene.tail[grid+1u].x) > MAX_LOCAL_GRID_SPACING_M) w = vec4(1.0);
    vec4 a = particle_at(grid,size,lo,heights,limit_m,w.x*w.y);
    vec4 b = particle_at(grid,size,lo+ivec2(1,0),heights,limit_m,w.z*w.y);
    vec4 c = particle_at(grid,size,lo+ivec2(0,1),heights,limit_m,w.x*w.w);
    vec4 d = particle_at(grid,size,lo+ivec2(1,1),heights,limit_m,w.z*w.w);
    vec4 sum = mix(mix(a,b,f.x),mix(c,d,f.x),f.y);
    return sum;
}

// Average the bilinear density field over a square centred on the solar
// ray. Integrating each linear tent gives three weights per axis. Clamp
// the footprint to one cell so the existing 3x3 support bounds still hold.
vec3 shadow_weights(float u, float width) {
    float edge = 0.5 * width - abs(u);
    float tail = max(edge,0.0);
    float overlap = tail * tail / (2.0 * width);
    return vec3(max(-u,0.0)+overlap,1.0-abs(u)-2.0*overlap,max(u,0.0)+overlap);
}

// Integrate the cubic over the same solar footprint as the linear tent.
vec3 compact_weights(float u, float width, vec3 linear) {
    vec4 t = max(vec4(-u,u,-u,u)+0.5*width*vec4(1,1,-1,-1),vec4(0.0));
    vec4 h = t*t*t*(1.0-0.5*t);
    vec2 side = (h.xy-h.zw)/width;
    return vec3(side.x,1.0-side.x-side.y,side.y)/max(linear,vec3(1e-8));
}

vec4 solar_sample(uint grid, ivec2 size, vec2 p, vec2 heights) {
    float spacing = uintBitsToFloat(scene.tail[grid+1u].x);
    // Limit the filter to 256 m on coarse regional grids.
    float width = min(1.0,256.0 / spacing);
    ivec2 centre = ivec2(floor(p));
    vec2 u = fract(p) - 0.5;
    float limit_m = tower_limit(grid,size,p);
    vec3 x = shadow_weights(u.x,width);
    vec3 z = shadow_weights(u.y,width);
    vec3 sx = spacing <= MAX_LOCAL_GRID_SPACING_M ? compact_weights(u.x,width,x) : vec3(1.0);
    vec3 sz = spacing <= MAX_LOCAL_GRID_SPACING_M ? compact_weights(u.y,width,z) : vec3(1.0);
    vec4 density = vec4(0.0);
    // Each tap integrates all five profiles. Expanding the footprint
    // inside the site and column loops duplicates the entire calculation.
    [[dont_unroll]]
    for (int j=0;j<3;++j) {
        [[dont_unroll]]
        for (int i=0;i<3;++i) {
            float w = x[i]*z[j];
            if (w > 0.0)
                density += w*particle_at(grid,size,centre+ivec2(i-1,j-1),heights,limit_m,sx[i]*sz[j]);
        }
    }
    return density;
}

// Match WeatherGrid::site_air. Masked parent samples have zero weight.
// Only the upper cloud and its outflow cross the edge of a detailed site.
vec2 nested_particles(uint grid, ivec2 size, vec2 p, vec2 heights, bool solar) {
    vec2 result = vec2(0.0);
    float high = 0.0;
    float blend = 0.0;
    uint parent = scene.weather_at;
    [[dont_unroll]]
    for (int pass=0;pass<2;pass++) {
        vec4 v = solar ? solar_sample(grid,size,p,heights) : particle_sample(grid,size,p,heights);
        if (v.z <= 1e-6) break;
        v /= v.z;
        if (pass == 1) {
            result += blend * (v.w-high);
            break;
        }
        result = v.xy;
        if (grid == parent) break;
        float spacing = uintBitsToFloat(scene.tail[grid+1u].x);
        float coarse = uintBitsToFloat(scene.tail[parent+1u].x);
        vec2 edge = min(p,vec2(size)-p) * spacing;
        blend = 1.0-smoothstep(0.0,0.25*(coarse-spacing),min(edge.x,edge.y));
        if (blend <= 0.0) break;
        high = v.w;
        vec2 base = uintBitsToFloat(scene.tail[grid].zw)-uintBitsToFloat(scene.tail[parent].zw);
        p = (base+p*spacing)/coarse;
        size = ivec2(scene.tail[parent].xy);
        grid = parent;
    }
    return max(result,vec2(0.0));
}

// Integrate the five ground-relative layers over this column's ray interval.
// Return total optical depth and the contribution of the two elevated
// layers' condensate and dust. The latter changes the source of scattered
// light without attenuating a second time.
vec2 weather_column(uint at, vec4 edges, float ceiling, vec2 heights, float metres, bool solar, out float low_depth, out float centre,
                    uint grid, ivec2 size, vec2 start, vec2 delta, float distance_m) {
    const float TWO_SAMPLE_EXTENT_SQ = 0.25;
    const float REFINE_EXTENT_SQ = 0.01;
    const float FOG_REFINE_RISE_M = 32.0;
    const float CLOUD_REFINE_RISE_M = 4.0;
    const float MIN_COLUMN_TRANSMISSION = 1.0e-7;
    const float SMALL_OPTICAL_DEPTH = 0.05;
    low_depth = 0.0;
    centre = 0.0;
    if (scene.tail[at+2u].y == 0u) return vec2(0.0);
    vec4 low = uintBitsToFloat(scene.tail[at]);
    vec2 high = uintBitsToFloat(scene.tail[at + 1u].xy);
    uvec3 fraction = uvec3(scene.tail[at + 1u].zw, scene.tail[at + 2u].x);
    vec4 first = vec4(unpackUnorm2x16(fraction.x), unpackUnorm2x16(fraction.y));
    vec2 cloud = high * vec2(first.w, unpackUnorm2x16(fraction.z).x);
    vec2 h = heights - low.x;
    high -= cloud;
    vec2 particles = vec2(0.0);
    uint bounds = scene.tail[at+2u].y;
    vec2 span = vec2(min(heights.x,heights.y),max(heights.x,heights.y));
    vec2 envelope = vec2(bounds & 65535u,bounds >> 16u) - 32768.0;
    if (bounds == 2u || (bounds > 2u && (envelope.x == -32768.0 || span.y > envelope.x) && span.x < envelope.y)) {
        // Clip to the union of the contributing profiles. On descent the
        // middle of a cell can be hundreds of metres from its fog bank.
        // Keep the full segment below for the clear-air integral.
        vec2 occupied = vec2(0.0,1.0);
        float rise = heights.y - heights.x;
        if (bounds > 2u && abs(rise) > 1e-4) {
            vec2 cuts = (envelope - heights.x) / rise;
            if (envelope.x == -32768.0) cuts.x = rise > 0.0 ? 0.0 : 1.0;
            occupied = clamp(vec2(min(cuts.x,cuts.y),max(cuts.x,cuts.y)),0.0,1.0);
        }
        float width = occupied.y - occupied.x;
        // Keep two samples across a sloping cell even if the remaining
        // occupied span is short. The vertical ramps integrate analytically.
        float extent2 = dot(delta,delta);
        int steps = extent2 > TWO_SAMPLE_EXTENT_SQ ? 2 : 1;
        // Refine the fog shoulder and the thinner storm fringe only on
        // sloping view rays with appreciable horizontal travel.
        float vertical = abs(rise)*width;
        if (!solar && extent2*width*width > REFINE_EXTENT_SQ &&
            ((span.x < low.x + FOG_TOP_M && vertical > FOG_REFINE_RISE_M) ||
             (span.y > low.x + UPPER_CLOUD_BASE_M && vertical > CLOUD_REFINE_RISE_M))) steps = 4;
        // On a long ray through a regional cloud, a contributor can
        // occupy just one corner. Split at both cell centre lines so the
        // integration never jumps across a change of interpolation stencil.
        // At a sloping regional crown the ray can leave dense water
        // within one normal step. Refine the uppermost profile depth.
        float grid_spacing = uintBitsToFloat(scene.tail[grid+1u].x);
        bool crown = span.y > low.x + 3000.0 && span.y > envelope.y - 2280.0
                  && grid_spacing > MAX_LOCAL_GRID_SPACING_M;
        bool split = !solar && span.y > low.x + UPPER_CLOUD_BASE_M && metres * width > (crown ? 80.0 : 350.0);
        vec2 cuts = occupied.yy;
        ivec3 counts = ivec3(0);
        if (split) {
            vec2 centre = floor(start + 0.5 * delta) + 0.5;
            vec2 at_centre = (centre - start) / mix(delta,vec2(1.0),lessThan(abs(delta),vec2(1e-6)));
            at_centre = mix(at_centre,occupied.yy,lessThan(abs(delta),vec2(1e-6)));
            cuts = clamp(vec2(min(at_centre.x,at_centre.y),max(at_centre.x,at_centre.y)),
                         occupied.xx,occupied.yy);
            // Keep the sampling interval close to 224 m on long spans.
            // Size each piece independently so a glancing face crossing
            // cannot change the sampling rate over the entire column.
            vec3 lengths = max(vec3(cuts,occupied.y) - vec3(occupied.x,cuts),vec3(0.0));
            float spacing = crown ? 80.0 : 224.0;
#ifdef GENOS_SKY_BUILD
            // Distant sky samples subtend a larger footprint. Keep at least
            // two samples per interpolation piece and integrate the whole
            // vertical interval even when the ray grazes a thin bank.
            spacing = max(spacing, min(1024.0, distance_m * 0.016));
#endif
            counts = ivec3(clamp(ceil(lengths*(metres/spacing)),
                                 vec3(2.0),vec3(crown ? 32.0 : 12.0)));
            counts = mix(ivec3(0),counts,greaterThan(lengths,vec3(0.0)));
            steps = counts.x + counts.y + counts.z;
        }
        float mass_centre = 0.0;
        float remaining = 1.0;
        for (int i=0;i<steps;++i) {
            vec2 ends = occupied.x + vec2(i,i+1)*(width/float(steps));
            if (split) {
                int part = i < counts.x ? 0 : i < counts.x+counts.y ? 1 : 2;
                vec2 piece = part == 0 ? vec2(occupied.x,cuts.x) :
                             part == 1 ? cuts : vec2(cuts.y,occupied.y);
                int j = i - (part == 0 ? 0 : part == 1 ? counts.x : counts.x+counts.y);
                ends = piece.x + vec2(j,j+1)*((piece.y-piece.x)/float(counts[part]));
            }
            float weight = ends.y - ends.x;
            vec2 y = mix(heights.xx,heights.yy,ends);
            vec2 interval = vec2(min(y.x,y.y),max(y.x,y.y));
            vec2 p = start + (ends.x+ends.y)*0.5*delta;
            vec2 sample_depth = nested_particles(grid,size,p,interval,solar)*weight;
            particles += sample_depth;
            mass_centre += sample_depth.y * (ends.x+ends.y)*0.5;
            // Only light that reaches the eye should position the lighting
            // probe. Integrate t*exp(-d*t) within each constant-density slice.
            // Use the thin limit near zero to avoid subtracting large terms.
            if (!solar && sample_depth.y > 0.0 && remaining > MIN_COLUMN_TRANSMISSION) {
                float d = metres * sample_depth.y;
                float through = exp(-d);
                float fraction = d < SMALL_OPTICAL_DEPTH ? 0.5-d/12.0 : 1.0/d-through/(1.0-through);
                centre += remaining*(1.0-through)*mix(ends.x,ends.y,fraction);
                remaining *= through;
                // Match the outer ray's opacity cut. At high altitude
                // there is no lower fog layer left to integrate.
                if (remaining < MIN_COLUMN_TRANSMISSION && span.x >= low.x+UPPER_CLOUD_BASE_M) break;
            }
        }
        // Let light sample the whole depth of translucent wisps. Shift
        // to the visible surface as transmission falls below ten percent.
        float surface = max(smoothstep(2.3,4.6,metres*particles.y),
                            smoothstep(MAX_LOCAL_GRID_SPACING_M,2048.0,grid_spacing));
        centre = mix(mass_centre/max(particles.y,1e-12),centre/max(1.0-remaining,1e-7),surface);
    }
    if (solar) return metres * particles;
    low_depth = metres * max(particles.x - particles.y, 0.0);
    low.yzw *= 1.0 - first.xyz;
    // Continue the bottom layer down to detailed terrain below the mean.
    float base = min(h.x,h.y);
    float top = min(max(h.x,h.y),ceiling);
    if (h.x == h.y) {
        if (h.x >= ceiling) return metres*particles;
        float sigma = h.x < edges.x ? low.y : h.x < edges.y ? low.z :
                      h.x < edges.z ? low.w : h.x < edges.w ? high.x : high.y;
        return metres * (particles+vec2(sigma,0.0));
    }
    if (top <= base) return metres*particles;
    vec4 cut = clamp(edges, base, top);
    float vertical_tau = dot(cut - vec4(base,cut.xyz), vec4(low.yzw,high.x))
                       + (top - cut.w) * high.y;
    return metres * (particles+vec2(vertical_tau/abs(h.y-h.x),0.0));
}

// 64 cubed periodic Perlin-Worley field directly before the three map headers.
float billow_texel(ivec3 cell) {
    uvec3 p = uvec3(cell) & uvec3(63u);
    uint i = p.x + 64u*p.y + 4096u*p.z;
    uint bits = scene.tail[scene.weather_at-4u-16384u+(i>>4u)][(i>>2u)&3u];
    return float((bits >> (8u*(i&3u))) & 255u) / 255.0;
}

float billow(vec3 p) {
    ivec3 a = ivec3(floor(p));
    vec3 w = fract(p);
    vec4 x = mix(vec4(billow_texel(a),billow_texel(a+ivec3(0,1,0)),
                      billow_texel(a+ivec3(0,0,1)),billow_texel(a+ivec3(0,1,1))),
                 vec4(billow_texel(a+ivec3(1,0,0)),billow_texel(a+ivec3(1,1,0)),
                      billow_texel(a+ivec3(1,0,1)),billow_texel(a+ivec3(1,1,1))),w.x);
    vec2 y = mix(x.xz,x.yw,w.y);
    return mix(y.x,y.y,w.z);
}

// Follow the upper wind. Overlap two advection intervals to stop wind
// changes from dragging fine structure kilometres after a long session.
float cloud_texture(vec3 point, float scale) {
    float t = fract(scene.clouds.z / 120.0);
    vec3 velocity = vec3(scene.clouds.x,0.0,scene.clouds.y);
    vec3 a = (point - velocity*(120.0*t))/32.0;
    vec3 b = (point - velocity*(120.0*fract(t+0.5)))/32.0;
    float w = smoothstep(0.0,0.5,abs(t-0.5));
    return mix(billow(a*scale),billow(b*scale),w);
}

// Approximate the light reaching a visible cloud patch. Only the eye
// path uses this estimate. Direct shadows still integrate the full ray.
vec2 sunward_density(uint grid, ivec2 size, ivec2 cell, float altitude, float limit_m) {
    cell = clamp(cell,ivec2(0),size-1);
    uint at = grid + 3u + 4u*uint(cell.y*size.x+cell.x);
    if (scene.tail[at+2u].y == 0u) return vec2(0.0);
    vec4 spread = max(1.0-abs((altitude-spread_centre)/spread_half),vec4(0.0));
    float sigma = dot(spread,uintBitsToFloat(scene.tail[at+3u]));
    float h = altitude-uintBitsToFloat(scene.tail[at].x);
    uint packed = scene.tail[at+2u].x;
    uint code = (packed >> 16u) & 255u;
    uvec4 upper = scene.tail[at+1u];
    float pivot = 1900.0 - 1100.0 * unpackUnorm4x8(upper.y).x;
    float top = code >= 192u ? 3000.0 + clamp(limit_m,0.0,tower_rise(at,code))
                  : mix(pivot,3000.0,min(float(code+64u)/255.0,1.0+limit_m/2280.0));
    float depth = uintBitsToFloat(upper.y)*unpackUnorm2x16(packed).x;
    float fill = smoothstep(UPPER_CLOUD_BASE_M,1250.0,h)*(1.0-smoothstep(0.64*top,top,h));
    return vec2(sigma + depth * fill * (2280.0 / (top-UPPER_CLOUD_BASE_M)),1.0);
}

vec2 probe_density(uint grid, ivec2 size, vec2 uv, float y) {
    float limit_m = tower_limit(grid,size,uv);
    vec2 f = fract(uv-0.5);
    ivec2 lo = ivec2(floor(uv-0.5));
    return mix(mix(sunward_density(grid,size,lo,y,limit_m),sunward_density(grid,size,lo+ivec2(1,0),y,limit_m),f.x),
               mix(sunward_density(grid,size,lo+ivec2(0,1),y,limit_m),sunward_density(grid,size,lo+ivec2(1),y,limit_m),f.x),f.y);
}

// Light the same blended upper bank that nested_particles samples.
// A sun ray can leave a fine patch while its first visible surface
// is still inside. Masked regional columns carry no optical weight.
float sun_probe(vec3 point) {
    uint parent = scene.weather_at;
    uvec4 head = scene.tail[parent];
    ivec2 size = ivec2(head.xy);
    float coarse = uintBitsToFloat(scene.tail[parent+1u].x);
    vec2 uv = (point.xz-uintBitsToFloat(head.zw))/coarse;
    if (any(lessThan(uv,vec2(0.0))) || any(greaterThanEqual(uv,vec2(size)))) return 0.0;
    uint column = parent + 3u + 4u*uint(int(uv.y)*size.x+int(uv.x));
    float local = 0.0;
    float blend = 1.0;
    if (scene.tail[column+2u].y == 0u) {
        uint site = parent + scene.tail[column].x;
        uvec4 patch_head = scene.tail[site];
        float fine = uintBitsToFloat(scene.tail[site+1u].x);
        vec2 p = (point.xz-uintBitsToFloat(patch_head.zw))/fine;
        vec2 edge = min(p,vec2(patch_head.xy)-p)*fine;
        local = probe_density(site,ivec2(patch_head.xy),p,point.y).x;
        blend = 1.0-smoothstep(0.0,0.25*(coarse-fine),min(edge.x,edge.y));
        if (blend <= 0.0) return local;
    }
    vec2 remote = probe_density(parent,size,uv,point.y);
    return remote.y > 1e-6 ? mix(local,remote.x/remote.y,blend) : local;
}

// Evaluate the noise inside the contributing cell. Blending distances
// across clear air would sample an unrelated stretch of sky whenever
// the foreground cloud becomes translucent.
vec4 cloud_response(vec3 p, vec3 ray, vec3 sun, float distance_m, float sun_depth) {
    const float MIN_BILLOW_FILL = 0.02;
    // Within one fine weather cell the eye resolves the integrated veil.
    // Fade in distant relief only beyond that footprint.
    float detail = smoothstep(256.0,600.0,distance_m)*(1.0-smoothstep(14000.0,40000.0,distance_m));
    if (detail <= 0.0) return vec4(0.0);
    // Direct light is attenuated by the overlying cloud. The diffuse
    // component falls more slowly as light scatters into the shadow.
    // Forward scattering keeps part of the incident light in the
    // solar lobe. Use reduced transport depth for this colour term.
    float beam = exp(-0.46 * sun_depth);
    float fill = 1.0 / (1.0 + 0.32 * sun_depth);
    float sunward = pow(max(0.0,dot(ray,sun)),8.0);
    // Broad billows modulate only the exposed part of the source. Inside
    // a thick cloud multiple scattering washes out local texture.
    float billows = 0.0;
    if (fill > MIN_BILLOW_FILL) {
        float coarse = cloud_texture(p,0.48);
        float fine = cloud_texture(p,1.35);
        billows = clamp(2.0*(mix(coarse,fine,0.30)-0.5),-1.0,1.0);
    }
    float diffuse = 0.42 + fill*(0.49 + 0.14*billows);
    float direct = 0.016 + fill*0.045 + beam*(0.16 + 0.17*sunward)*(1.0 + 0.65*billows);
    return detail*vec4(diffuse,direct,0.96+0.04*billows,1.0);
}

// Walk tile boundaries in distance order, including rays entering from outside.
// A 128 by 128 grid has at most 255 positive-length intervals per ray.
vec4 weather_grid_depth(uint at, vec3 eye, vec3 ray, float limit, bool solar, float air_end,
                        inout float cursor, uint previous, out uint child,
                        vec3 sun, float incoming, inout vec4 lighting) {
    const float MIN_CLOUD_LIGHT_WEIGHT = 0.001;
    child = 0u;
    uvec4 layout_word = scene.tail[at];
    ivec2 size = ivec2(layout_word.xy);
    vec2 origin = uintBitsToFloat(layout_word.zw);
    vec4 shape = uintBitsToFloat(scene.tail[at + 1u]);
    // Upward solar rays can stop at the highest cloudy layer in this grid.
    if (solar) {
        if (eye.y >= shape.y) return vec4(0.0);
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
            if (p[i] < 0.0 || p[i] >= float(size[i])) return vec4(0.0);
            entry[i] = 0.0;
            exit_m[i] = limit;
        }
    }
    float start = max(cursor, max(entry.x,entry.y));
    float stop = min(limit, min(exit_m.x,exit_m.y));
    if (start >= stop) return vec4(0.0);
    if (start >= air_end) {
        cursor = limit;
        return vec4(0.0);
    }
    ivec2 cell = clamp(ivec2(floor(p + ray.xz * (start / shape.x))), ivec2(0), size - 1);
    vec2 edge = vec2(cell + max(step_cell,ivec2(0)));
    vec2 crossing = mix((edge - p) * stride * vec2(step_cell), vec2(stop), equal(step_cell,ivec2(0)));
    vec4 tau = vec4(0.0);
    vec4 previous_light = vec4(0.0);
    float previous_weight = 0.0;
    float previous_distance = 0.0;
    for (int i = 0; i < size.x + size.y; i++) {
        float end = min(stop, min(crossing.x, crossing.y));
        if (end > start) {
            uint column = at + 3u + 4u * uint(cell.y * size.x + cell.x);
            if (!solar && scene.tail[column+2u].y == 0u) {
                // Parent and child may round the same exit differently.
                // A straight ray cannot re-enter a rectangular patch, so
                // ignore any overlap with the site we just traversed.
                uint site = at + scene.tail[column].x;
                if (site != previous) {
                    child = site;
                    cursor = start;
                    return tau;
                }
            }
            vec2 y = eye.y + ray.y * vec2(start,end);
            vec2 step_xz = ray.xz / shape.x;
            float low_depth, centre;
            vec2 segment = weather_column(column, edges, 3000.0, y, end - start, solar, low_depth, centre,
                                  at, size, p + step_xz*start, step_xz*(end-start), start);
            // Integrate the elevated source front to back. A distant bank
            // cannot change the colour of an opaque foreground cloud.
            if (!solar && segment.y > 0.0) {
                float opacity = 1.0 - exp(-segment.x);
                // Across the 40 m transition, shallow rays see both media.
                // On a climb the lower bank screens the bright deck, and
                // on descent the deck screens the lower bank.
                float mixed = opacity * (segment.y / max(segment.x,1e-8));
                float front = ray.y > 0.0 ? max(0.0,segment.x-segment.y) : 0.0;
                float layered = exp(-front) * (1.0-exp(-segment.y));
                float vertical = smoothstep(0.0,40.0,abs(y.y-y.x));
                float source = exp(-tau.x) * mix(mixed,layered,vertical);
                tau.y += source;
                // Only nearby elevated scatter contributes cosmetic wisps.
                float distance_m = mix(start,end,centre);
                tau.w += source * (1.0-smoothstep(2000.0,3800.0,distance_m));
                float weight = incoming * source;
                if (weight > MIN_CLOUD_LIGHT_WEIGHT && scene.clouds.w == -1.0 && scene.weather_at >= 16388u) {
                    // A glancing ray can split the same visible surface
                    // over adjacent columns. Recombine nearby contributions
                    // before lighting them. Keep separated banks independent.
                    float overlap = smoothstep(MAX_LOCAL_GRID_SPACING_M,2048.0,shape.x) *
                        (1.0-smoothstep(384.0,960.0,distance_m-previous_distance));
                    float shared_weight = previous_weight * overlap;
                    weight += shared_weight;
                    distance_m = mix(distance_m,previous_distance,shared_weight/weight);
                    lighting -= previous_light * overlap;
                    vec3 point = eye + distance_m * ray;
                    // Midpoints of [0,160], [160,720] and [720,1440].
                    // Space the first two samples more than a fine cell
                    // apart to reduce repeated bands on a sloping bank.
                    float sun_depth = 0.0;
                    [[dont_unroll]]
                    for (int k=0;k<3;++k) {
                        vec3 probe = point + sun * (k==0 ? 80.0 : k==1 ? 440.0 : 1080.0);
                        sun_depth += sun_probe(probe) * (k==0 ? 160.0 : k==1 ? 560.0 : 720.0);
                    }
                    previous_distance = distance_m;
                    previous_weight = weight;
                    previous_light = weight * cloud_response(point,ray,sun,distance_m,sun_depth);
                    lighting += previous_light;
                }
            }
            tau.x += segment.x;
            tau.z += low_depth;
        }
        // Finish the crossing cell at its original endpoint to preserve
        // the quadrature locations of partially occupied intervals.
        if (end >= air_end || end >= stop || tau.x >= OPAQUE_AIR_DEPTH) break;
        bvec2 advance = lessThanEqual(crossing,vec2(end));
        cell += mix(ivec2(0),step_cell,advance);
        if (any(lessThan(cell,ivec2(0))) || any(greaterThanEqual(cell,size))) break;
        crossing += mix(vec2(0.0),stride,advance);
        start = end;
    }
    cursor = stop;
    return tau;
}

// The high bits mark surface air, reduced sky and reflected sky for glass.
const uint SKY_LOW = 0x40000000u;
const uint SKY_INDEX_MASK = 0x1fffffffu;
#if defined(GENOS_HDR_COMPOSE) || defined(GENOS_AIR_BUILD)
const uvec2 AIR_DIMS = uvec2(328,184);
uint air_stride(uvec2 dims) {
    uvec2 intervals = AIR_DIMS-1u;
    uvec2 stride = (dims-1u+intervals-1u)/intervals;
    return max(4u,max(stride.x,stride.y));
}
#endif
const uvec2 LOW_SKY_DIMS = uvec2(96,56);
const uvec2 SKY_DIMS = uvec2(176,104);
const uvec2 SEA_DIMS = uvec2(96,56);
#if defined(GENOS_GLASS) || defined(GENOS_SKY_BUILD)
const uint SKY_GLASS = 0x20000000u;
const uvec2 GLASS_DIMS = uvec2(96,80);
const uint GLASS_OFFSET = SKY_DIMS.x*SKY_DIMS.y + 2u*SEA_DIMS.x*SEA_DIMS.y;
const float GLASS_TURN = 6.28318530718;
#endif
// The raster forward vector contains subpixel jitter. Keep the grid
// fixed in world directions and project each jittered ray into it.
vec3 sky_forward() {
    return normalize(cross(scene.view_up.xyz,scene.view_right.xyz));
}
#if defined(GENOS_SKY_BUILD) || defined(GENOS_WATER_VIEW)
// Only use inputs in the resident sky key. Available space for the
// terrain air grid can change independently of the sea projection.
bool sea_in_view_space() {
    const float SEA_VIEW_MIN_HEIGHT_M = 1024.0;
    const float SEA_VIEW_MAX_FORWARD_Y = -0.25;
    return scene.eye.y >= SEA_VIEW_MIN_HEIGHT_M && scene.scope_mask.w <= 1.0 && sky_forward().y < SEA_VIEW_MAX_FORWARD_Y;
}
#endif
vec2 sky_scale() {
    // Half a grid interval of padding on each side covers jitter at the edges.
    return vec2(scene.view_forward.w,1.0) * scene.view_right.w *
           (vec2(SKY_DIMS)/vec2(SKY_DIMS-1u));
}

#ifndef GENOS_SHADOW_BUILD
// Filter transmission and premultiplied scattering across the sky.
// Stars, discs and scattering phase are still evaluated per pixel.
vec4 sky_filter(uint a, uint b, uint stride, vec2 f, out vec4 lighting, out float contrast) {
    lighting = vec4(0.0);
    vec4 d = vec4(0.0);
    float lo = 1.0, hi = 0.0;
    for (uint i=0u; i<4u; ++i) {
        bool right = (i&1u)!=0u, bottom = i>=2u;
        uvec4 v = scene.tail[(right ? b : a) + (bottom ? stride : 0u)];
        float w = (right ? f.x : 1.0-f.x)*(bottom ? f.y : 1.0-f.y);
        vec2 sample_xy = unpackHalf2x16(v.x);
        lo = min(lo,sample_xy.y);
        hi = max(hi,sample_xy.y);
        d += w * vec4(sample_xy,unpackHalf2x16(v.y));
        lighting += w * vec4(unpackHalf2x16(v.z),unpackHalf2x16(v.w));
    }
    contrast = hi-lo;
    return vec4(-log(max(1e-7,d.x)),d.yzw);
}
#endif

#ifdef GENOS_GLASS
bool glass_weather(vec3 point, vec3 ray, vec3 sun, out vec4 depth, out vec4 lighting) {
    const float MAX_DISTANCE_M = 128.0;
    const float DISC_COSINE = 0.99995;
    uint config = scene.tail[scene.weather_at-4u].x;
    if ((config & SKY_GLASS) == 0u || distance(point,scene.eye.xyz) >= MAX_DISTANCE_M)
        return false;
    if (dot(ray,sun) > DISC_COSINE) return false;
    if (scene.night_at != 0u && sun.y < -0.06 &&
        dot(ray,uintBitsToFloat(scene.tail[scene.night_at].xyz)) > DISC_COSINE)
        return false;

    float angle = ray.x == 0.0 ? sign(ray.z)*0.25 : atan(ray.z,ray.x)/GLASS_TURN;
    float tilt = asin(clamp(ray.y,-1.0,1.0)) / (0.25*GLASS_TURN);
    vec2 p = vec2(fract(angle),0.5 + 0.5*sign(tilt)*sqrt(abs(tilt))) * vec2(GLASS_DIMS-uvec2(0,1));
    uvec2 cell = min(uvec2(p),GLASS_DIMS-uvec2(1,2));
    uint row = (config & SKY_INDEX_MASK) + GLASS_OFFSET + cell.y*GLASS_DIMS.x;
    float contrast;
    depth = sky_filter(row+cell.x,row+(cell.x+1u)%GLASS_DIMS.x,
                       GLASS_DIMS.x,p-vec2(cell),lighting,contrast);
    return contrast < 0.22;
}
#endif

vec4 weather_path(vec3 eye, vec3 ray, float limit, bool solar, vec3 sun, out vec4 lighting) {
    const float SKY_FILTER_CONTRAST_LIMIT = 0.22;
    lighting = vec4(0.0);
    uint at = scene.weather_at;
#ifndef GENOS_SHADOW_BUILD
#ifdef GENOS_GLASS
    if (!solar && limit > 1e25) {
        vec4 depth;
        if (glass_weather(eye,ray,sun,depth,lighting)) return depth;
        lighting = vec4(0.0);
    }
#endif
    if (!solar && limit > 1e25 && all(equal(eye,scene.eye.xyz))) {
        uint base = scene.tail[at-4u].x;
        uvec2 dims = (base & SKY_LOW) != 0u ? LOW_SKY_DIMS : SKY_DIMS;
        base &= SKY_INDEX_MASK;
        float z = dot(ray,sky_forward());
        if (base != 0u && z > 0.0) {
            vec2 ndc = vec2(dot(ray,scene.view_right.xyz),dot(ray,scene.view_up.xyz))/(z*sky_scale());
            if (all(lessThanEqual(abs(ndc),vec2(1.0)))) {
                vec2 p = (ndc*0.5+0.5)*vec2(dims-1u);
                uvec2 cell = min(uvec2(p),dims-2u);
                uint a = base + cell.y*SKY_DIMS.x + cell.x;
                // Trace only sharp cloud silhouettes where bilinear sampling
                // would expose the coarse sky grid.
                float contrast;
                vec4 filtered = sky_filter(a,a+1u,SKY_DIMS.x,p-vec2(cell),lighting,contrast);
                // Keep shallow gradients on the grid. Switching between
                // interpolated and exact rays across a distant cloud band
                // otherwise reveals rectangular edges on the horizon.
                if (contrast < SKY_FILTER_CONTRAST_LIMIT) return filtered;
                lighting = vec4(0.0);
            }
        }
    }
#endif
    uvec4 header = scene.tail[at+1u];
    // Global ceiling includes higher terrain in every nested site.
    float air_end = limit;
    if (!solar && ray.y >= 0.0) {
        float rise = uintBitsToFloat(header.z) - eye.y;
        if (rise <= 0.0) return vec4(0.0);
        if (ray.y > 0.0) air_end = min(limit,rise/ray.y);
    }
    vec4 tau = vec4(0.0);
    float cursor = 0.0;
    uint grid = at;
    uint previous = 0u;
    // Solar depths are additive. The view alternates between the parent
    // and each intersected site once, in ray order.
    uint visits = (header.w & 255u) * (solar ? 1u : 2u) + 1u;
    for (uint i=0u; i<visits && tau.x<OPAQUE_AIR_DEPTH; ++i) {
        uint child;
        vec4 part = weather_grid_depth(grid,eye,ray,limit,solar,air_end,cursor,previous,child,
                                       sun,exp(-tau.x),lighting);
        if (!solar) tau.yw += exp(-tau.x) * part.yw;
        tau.xz += part.xz;
        if (!solar && cursor >= air_end) break;
        if (solar) {
            uvec2 size = scene.tail[grid].xy;
            grid += 3u + 4u*size.x*size.y;
            cursor = 0.0;
        } else if (grid != at) {
            previous = grid;
            grid = at;
        } else if (child != 0u) {
            grid = child;
        } else {
            break;
        }
    }
    return tau;
}

vec4 weather_path(vec3 eye, vec3 ray, float limit, bool solar) {
    vec4 unused;
    return weather_path(eye,ray,limit,solar,vec3(0.0),unused);
}

float weather_depth(vec3 eye, vec3 ray, float limit) {
    return weather_path(eye, ray, limit, false).x;
}

// The two words before the weather field are zero on uncached uploads.
const uint SHADOW_SIDE = 128u;
// Camera, coast, downhill and uphill. Project each band from its own
// lower plane so a steep hillside does not shift the shadow footprint.
const vec4 SHADOW_SPANS = vec4(128.0,128.0,384.0,384.0);
// A negative result requests the exact ray, including within a low bank.
float projected_sun(vec3 origin, vec3 toward) {
    const float LOW_SHADOW_TOP_M = 112.0;
    uint head = scene.weather_at - 2u;
    uvec4 config = scene.tail[head];
    if (config.x == 0u) return -1.0;
    vec4 sun = uintBitsToFloat(scene.tail[head+1u]);
    if (any(greaterThan(abs(sun.xyz - toward),vec3(0.00001)))) return -1.0;
    vec3 base = uintBitsToFloat(config.yzw);
    // Inactive bands contain negative taps and fall back to a trace.
    uint channel = origin.y < base.y ? (origin.y <= LOW_SHADOW_TOP_M ? 1u : 2u)
                                      : (origin.y > base.y+SHADOW_SPANS.x ? 3u : 0u);
    float rise = origin.y - vec4(base.y,-16.0,base.y-SHADOW_SPANS.z,base.y+SHADOW_SPANS.x)[channel];
    vec2 uv = (origin.xz - base.xz - rise * (sun.xz / sun.y)) / sun.w;
    if (any(lessThan(vec3(uv,rise),vec3(0.0))) || rise > SHADOW_SPANS[channel]
            || any(greaterThanEqual(uv,vec2(SHADOW_SIDE-1u)))) return -1.0;
    uvec2 p = uvec2(uv);
    uint at = config.x + p.y*SHADOW_SIDE + p.x;
    vec4 t = uintBitsToFloat(uvec4(scene.tail[at][channel],scene.tail[at+1u][channel],
                                   scene.tail[at+SHADOW_SIDE][channel],scene.tail[at+SHADOW_SIDE+1u][channel]));
    if (any(lessThan(t,vec4(0.0)))) return -1.0;
    vec2 f = fract(uv);
    vec2 row = mix(t.xz,t.yw,f.x);
    return mix(row.x,row.y,f.y);
}
#endif
