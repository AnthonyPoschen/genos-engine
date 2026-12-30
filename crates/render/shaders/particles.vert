#version 450
// Six vertices, one instance per compacted particle. The card faces the camera.
// right.w is the card width in metres.
layout(location = 1) out vec3 v_albedo;
layout(location = 3) out float v_shade;

layout(push_constant) uniform Push {
    mat4 view_proj;
    vec4 right;
    vec4 up;
} pc;

struct Compact {
    vec4 position_age;
    vec4 velocity_life;
    vec4 albedo_fade;
};

layout(std430, set = 0, binding = 0) readonly buffer CompactBuf {
    Compact items[];
} compact;

layout(std430, set = 0, binding = 1) readonly buffer Effects {
    Compact items[];
} effects;
layout(location = 4) out vec2 ray;
layout(location = 5) flat out vec4 sphere;
layout(location = 6) flat out vec4 material;
layout(location = 7) flat out int volume_id;
layout(location = 8) flat out float emission;

layout(location = 9) flat out uint stride_px;
const float HALF = 0.5;

void main() {
    stride_px = 1u;
    int id = gl_VertexIndex;
    float x = (id == 1 || id == 4 || id == 5) ? 1.0 : -1.0;
    float y = (id == 2 || id == 3 || id == 5) ? 1.0 : -1.0;
    material = vec4(0);
    volume_id = -1;
    emission = 0.;
    sphere = vec4(0);
    ray = vec2(0);
    if (pc.up.w != 0.0) {
        stride_px = uint(pc.view_proj[1].x);
        Compact fx = effects.items[gl_InstanceIndex];
        sphere = fx.position_age;
        volume_id = pc.right.w > 0. ? gl_InstanceIndex : -1;
        emission = fx.velocity_life.w;
        material = vec4(fx.velocity_life.xyz, pc.up.w);
        v_albedo = fx.albedo_fade.rgb;
        v_shade = fx.albedo_fade.a;
        vec4 projection = pc.view_proj[0];
        float r = sphere.w;
        if (r <= 0.) {
            gl_Position = vec4(0.,0.,-1.,1.);
            return;
        }
        float z = sphere.z;
        vec2 corner = vec2(x, y);
        if (pc.right.w < 0.) {
            // The streak lies in the image plane at its centre depth.
            // Project its velocity as well as its position.
            volume_id = -2;
            vec2 motion = material.xy - (sphere.xy / z) * material.z;
            float pixel = 2. * projection.x * z / pc.up.w;
            float len = length(motion);
            const float min_motion_length = 1.e-7;
            vec2 along = len > min_motion_length ? motion / len : vec2(0., 1.);
            float width = max(r, .75 * pixel);
            v_shade *= r / width;
            vec2 offset = along * (x * (len + width)) + vec2(-along.y, along.x) * y * width;
            ray = corner;
            gl_Position = vec4((sphere.xy + offset) / (vec2(projection.x,-projection.y) * z),
                               projection.z / max(z, projection.z), 1.);
            return;
        }
        if (z <= r) {
            ray = projection.xy * corner;
        } else {
            vec2 extent = sqrt(sphere.xy*sphere.xy + (z*z-r*r));
            ray = clamp((sphere.xy*z + corner*r*extent)/(z*z-r*r), -projection.xy, projection.xy);
        }
        float depth = projection.z / max(z, projection.z);
        gl_Position = vec4(ray / vec2(projection.x,-projection.y), depth, 1.);
        return;
    }
    Compact item = compact.items[gl_InstanceIndex];
    float size = pc.right.w;
    vec3 world = item.position_age.xyz
        + pc.right.xyz * (x * size * HALF)
        + pc.up.xyz * (y * size * HALF);
    gl_Position = pc.view_proj * vec4(world, 1.0);
    v_albedo = item.albedo_fade.rgb;
    v_shade = item.albedo_fade.a;
}
