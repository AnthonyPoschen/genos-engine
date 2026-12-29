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

float hash(vec2 p) {
    vec3 q = fract(p.xyx * vec3(.1031,.1030,.0973));
    q += dot(q,q.yzx+33.33);
    return fract((q.x+q.y)*q.z);
}

float noise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = smoothstep(vec2(0.), vec2(1.), fract(p));
    return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),
               mix(hash(i+vec2(0,1)),hash(i+vec2(1)),f.x),f.y);
}

layout(location = 7) flat in int volume_id;
layout(location = 8) flat in float emission;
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

vec4 cloud() {
    vec3 dir = normalize(vec3(ray,1.));
    float t = dot(sphere.xyz,dir);
    vec3 local = (dir*t-sphere.xyz)/sphere.w;
    float chord = 1.-dot(local,local);
    if (chord <= 0.) return vec4(0.);
    float halfLength = sqrt(chord)*sphere.w;
    float start = max(0., t-halfLength);
    float end = t+halfLength;
    if (material.w > 0.) {
        uint index = uint(gl_FragCoord.y)*uint(material.w)+uint(gl_FragCoord.x);
        end = min(end,abs(unpackHalf2x16(scene.px[index].y).y));
    }
    if (end <= start) return vec4(0.);
    if (material.z <= 0.) {
        float a = v_shade*smoothstep(0.,.2,chord);
        return vec4(a*sample_light(local),a);
    }
    float c = cos(material.x), s = sin(material.x);
    vec2 uv = mat2(c,s,-s,c)*local.xy + vec2(mod(material.y,113.), mod(material.y,79.));
    float billow = .56*noise(uv*3.)+.28*noise(uv*7.)+.16*noise(uv*17.);
    float step_m = (end-start)*.25;
    float optical = material.z*v_shade*step_m/sphere.w*billow*2.7;
    float through = 1.;
    vec3 scatter = vec3(0.);
    for (int i=0;i<4;i++) {
        float distance_m = start + (float(i)+.5)*step_m;
        vec3 p = (dir*distance_m-sphere.xyz)/sphere.w;
        float absorbed = 1.-exp(-optical*max(0.,1.-dot(p,p)));
        scatter += through*absorbed*sample_light(p);
        through *= 1.-absorbed;
    }
    return vec4(scatter, 1.-through);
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
    out_color = cloud();
    if (material.w < 0. && out_color.a > .0001) {
        vec3 linear = out_color.rgb/out_color.a;
        out_color.rgb = pow(linear/(1.+linear),vec3(1./2.2))*out_color.a;
    }
}
