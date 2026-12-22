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

float coverage() {
    vec3 dir = normalize(vec3(ray,1.));
    float t = dot(sphere.xyz,dir);
    vec3 local = (dir*t-sphere.xyz)/sphere.w;
    float chord = 1.-dot(local,local);
    if (chord <= 0.) return 0.;
    float halfLength = sqrt(chord)*sphere.w;
    float start = max(0., t-halfLength);
    float end = t+halfLength;
    if (material.w > 0.) {
        uint index = uint(gl_FragCoord.y)*uint(material.w)+uint(gl_FragCoord.x);
        end = min(end,abs(unpackHalf2x16(scene.px[index].y).y));
    }
    if (end <= start) return 0.;
    if (material.z <= 0.) return v_shade*smoothstep(0.,.2,chord);
    float c = cos(material.x), s = sin(material.x);
    vec2 uv = mat2(c,s,-s,c)*local.xy + vec2(mod(material.y,113.), mod(material.y,79.));
    float billow = .56*noise(uv*3.)+.28*noise(uv*7.)+.16*noise(uv*17.);
    float thickness = (end-start)/sphere.w * chord;
    return 1.-exp(-material.z*v_shade*thickness*billow*1.8);
}

void main() {
    float fade = clamp(material.w == 0. ? v_shade : coverage(), 0., 1.);
    out_color = vec4(v_albedo * fade, fade);
}
