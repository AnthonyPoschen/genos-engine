#version 450
layout(location = 1) in vec3 v_albedo;
layout(location = 3) in float v_shade;
layout(location = 4) in vec2 ray;
layout(location = 5) flat in vec4 sphere;
layout(location = 6) flat in vec4 material;
layout(std430, set = 0, binding = 2) readonly buffer SceneDepth {
    uvec2 px[];
} scene;
layout(location = 0) out vec4 out_color;

layout(std430, set = 0, binding = 4) readonly buffer NoiseTile {
    uint corners[];
};

float noise(vec2 p) {
    ivec2 i = ivec2(floor(p)) & 63;
    vec2 f = smoothstep(vec2(0.), vec2(1.), fract(p));
    vec4 h = unpackUnorm4x8(corners[i.y*64+i.x]);
    vec2 row = mix(h.xz, h.yw, f.x);
    return mix(row.x, row.y, f.y);
}

layout(location = 7) flat in int volume_id;
layout(location = 8) flat in float emission;
layout(location = 9) flat in uint stride_px;
layout(std430, set = 0, binding = 3) readonly buffer VolumeLight {
    vec4 radiance[];
};

vec3 sample_light(vec3 local) {
    if (volume_id < 0) return v_albedo*(1.+emission);
    int at = volume_id*8;
    vec3 u = clamp(.5 + local/1.16, 0., 1.);
    vec4 light = mix(
        mix(mix(radiance[at],radiance[at+1],u.x),mix(radiance[at+2],radiance[at+3],u.x),u.y),
        mix(mix(radiance[at+4],radiance[at+5],u.x),mix(radiance[at+6],radiance[at+7],u.x),u.y),
        u.z);
    return light.rgb;
}

// A rotating curl field folds the density contours instead of sliding
// a fixed pattern over the sphere. Filter fine octaves on small cards.
vec2 billow(vec2 p, float seed, float age, float pixels) {
    vec2 offset = vec2(mod(seed,17.),floor(seed/17.));
    float phase = age*2.4;
    vec2 q = p*1.75 + offset;
    vec2 curl = vec2(noise(q+phase), noise(q.yx-vec2(phase,7.))) - .5;
    vec2 uv = q + .89*curl + .23*vec2(-p.y,p.x)*phase;
    mat2 turn = mat2(.8,.6,-.6,.8);
    float n = noise(uv);
    uv = turn*uv*2.17 + vec2(phase,1.);
    n += .55*(noise(uv)-.5);
    uv = turn*uv*2.17 - phase;
    n += .32*(noise(uv)-.5)*smoothstep(5.,14.,pixels);
    const float detail_radius_px = 10.;
    if (pixels > detail_radius_px) {
        uv = turn*uv*2.17 + phase;
        n += .27*(noise(uv)-.5)*smoothstep(detail_radius_px,24.,pixels);
        n += .18*(noise(turn*uv*2.17)-.5)*smoothstep(20.,48.,pixels);
    }
    // Raised folds scatter more light on their exposed crests.
    return vec2(smoothstep(.23,.75,n), n);
}

vec4 cloud(float pixels) {
    vec3 dir = normalize(vec3(ray,1.));
    float t = dot(sphere.xyz,dir);
    vec3 local = (dir*t-sphere.xyz)/sphere.w;
    float chord = 1.-dot(local,local);
    if (chord <= 0.) return vec4(0.);
    float halfLength = sqrt(chord)*sphere.w;
    float start = max(0., t-halfLength);
    float end = t+halfLength;
    if (material.w > 0.) {
        // Clip to the nearest opaque surface of the whole footprint.
        // A single corner can miss thin cover and leave a clear outline.
        uvec2 pixel = uvec2(gl_FragCoord.xy) * stride_px;
        uint width = uint(material.w);
        uint index = pixel.y*width+pixel.x;
        end = min(end,abs(unpackHalf2x16(scene.px[index].y).y));
        if (stride_px == 2u) {
            end = min(end,abs(unpackHalf2x16(scene.px[index+1u].y).y));
            end = min(end,abs(unpackHalf2x16(scene.px[index+width].y).y));
            end = min(end,abs(unpackHalf2x16(scene.px[index+width+1u].y).y));
        }
    }
    if (end <= start) return vec4(0.);
    const float shard_base = 131072.;
    if (material.y >= shard_base) {
        float c = cos(material.x), s = sin(material.x);
        vec2 p = mat2(c,s,-s,c)*local.xy;
        float seed = floor((material.y-shard_base)/256.);
        float width = .22 + .32*fract(seed*.73);
        float edge = max(abs(p.y+.18*p.x)-width*(1.-.48*p.x), abs(p.x-.21*p.y)-.79);
        float a = v_shade*(1.-smoothstep(-.03,.05+.36/max(1.,pixels),edge));
        const float shard_ridge_slope = .13;
        return vec4(a*sample_light(local)*(p.y > shard_ridge_slope*p.x ? 1.3 : .62),a);
    }
    if (material.z <= 0.) {
        float a = v_shade*smoothstep(0.,.2,chord);
        return vec4(a*sample_light(local),a);
    }
    float c = cos(material.x), s = sin(material.x);
    vec2 uv = mat2(c,s,-s,c)*local.xy;
    float density;
    float relief = 1.;
    const float billow_base = 65536.;
    if (material.y >= billow_base) {
        float packed = material.y-billow_base;
        float age = mod(packed,256.)/255.;
        vec2 fold = billow(uv, floor(packed/256.), age, pixels);
        float edge = smoothstep(.05,.56,chord+.51*(fold.y-.5)-.2*age);
        density = edge*(.055+1.41*fold.x);
        relief = (.38+.92*smoothstep(.28,.93,fold.y))*(1.+.38*local.y);
    } else {
        uv += vec2(mod(material.y,113.), mod(material.y,79.));
        density = .56*noise(uv*3.)+.28*noise(uv*7.)+.16*noise(uv*17.);
    }
    float step_m = (end-start)*.25;
    float optical = material.z*v_shade*step_m/sphere.w*density*2.7;
    float through = 1.;
    vec3 scatter = vec3(0.);
    for (int i=0;i<4;i++) {
        float distance_m = start + (float(i)+.5)*step_m;
        vec3 p = (dir*distance_m-sphere.xyz)/sphere.w;
        float absorbed = 1.-exp(-optical*max(0.,1.-dot(p,p)));
        scatter += through*absorbed*sample_light(p);
        through *= 1.-absorbed;
    }
    return vec4(scatter*relief, 1.-through);
}

void main() {
    if (volume_id == -2) {
        uint index = uint(gl_FragCoord.y)*uint(material.w)+uint(gl_FragCoord.x);
        float depth = abs(unpackHalf2x16(scene.px[index].y).y);
        float distance_m = length(sphere.xyz + ray.x * material.xyz);
        float a = v_shade * smoothstep(0., .025, depth - distance_m)
                * max(0., 1. - ray.y*ray.y) * (1. - smoothstep(.12, 1., abs(ray.x)));
        out_color = vec4(v_albedo*a, a);
        return;
    }
    if (material.w == 0.) {
        float a = clamp(v_shade,0.,1.);
        out_color = vec4(v_albedo*a,a);
        return;
    }
    float pixels = sphere.w/max(1.e-6,abs(sphere.z)*abs(dFdx(ray.x)));
    out_color = cloud(pixels);
    const float min_unpremultiply_alpha = .0001;
    if (material.w < 0. && out_color.a > min_unpremultiply_alpha) {
        vec3 linear = out_color.rgb/out_color.a;
        out_color.rgb = pow(linear/(1.+linear),vec3(1./2.2))*out_color.a;
    }
}
