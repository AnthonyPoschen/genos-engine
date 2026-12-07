// Dual Quaternion Skinning (Kavan et al., 2008) shared by scene.vert and gbuffer.vert.
// Both passes transform positions identically so depth prepass and G-buffer match bit-for-bit.
//
// Each BoneDq is 32 bytes (std430):
//   real = (x, y, z, w) unit rotation quaternion
//   dual = (x, y, z, w) dual translation quaternion = 0.5 * (t_quat * real)
struct BoneDq {
    vec4 real;
    vec4 dual;
};

layout(std430, set = 0, binding = 8) readonly buffer Bones {
    BoneDq items[];
} bones;

const float SKIN_WEIGHT_EPS = 1e-6;
const float SKIN_NORM_EPS = 1e-12;
const float SKIN_DOUBLE = 2.0;

void skin_dqs(
    uint base,
    uint count,
    uvec4 joints,
    vec4 weights,
    inout vec3 pos,
    inout vec3 norm
) {
    if (count == 0u) {
        return;
    }
    float wsum = weights.x + weights.y + weights.z + weights.w;
    if (wsum <= SKIN_WEIGHT_EPS) {
        return;
    }
    vec4 w = weights / wsum;
    uint j0 = base + min(joints.x, count - 1u);
    vec4 q0 = bones.items[j0].real;
    vec4 d0 = bones.items[j0].dual;
    vec4 br = q0 * w.x;
    vec4 bd = d0 * w.x;
    if (w.y > 0.0) {
        uint j1 = base + min(joints.y, count - 1u);
        vec4 q1 = bones.items[j1].real;
        vec4 d1 = bones.items[j1].dual;
        float s1 = dot(q0, q1) < 0.0 ? -w.y : w.y;
        br += q1 * s1;
        bd += d1 * s1;
    }
    if (w.z > 0.0) {
        uint j2 = base + min(joints.z, count - 1u);
        vec4 q2 = bones.items[j2].real;
        vec4 d2 = bones.items[j2].dual;
        float s2 = dot(q0, q2) < 0.0 ? -w.z : w.z;
        br += q2 * s2;
        bd += d2 * s2;
    }
    if (w.w > 0.0) {
        uint j3 = base + min(joints.w, count - 1u);
        vec4 q3 = bones.items[j3].real;
        vec4 d3 = bones.items[j3].dual;
        float s3 = dot(q0, q3) < 0.0 ? -w.w : w.w;
        br += q3 * s3;
        bd += d3 * s3;
    }
    float inv_len = inversesqrt(max(dot(br, br), SKIN_NORM_EPS));
    vec4 qr = br * inv_len;
    vec4 qd = bd * inv_len;
    vec3 t = SKIN_DOUBLE * (qr.w * qd.xyz - qd.w * qr.xyz + cross(qr.xyz, qd.xyz));
    pos = pos + SKIN_DOUBLE * cross(qr.xyz, cross(qr.xyz, pos) + qr.w * pos) + t;
    norm = norm + SKIN_DOUBLE * cross(qr.xyz, cross(qr.xyz, norm) + qr.w * norm);
}
