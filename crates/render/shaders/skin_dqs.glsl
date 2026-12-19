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

// The cached transform stores a normalised rotation and the final
// translation, including post-skin deltas, in the same 32-byte footprint.
struct SkinTransform {
    vec4 rotation;
    vec4 translation;
};

SkinTransform blend_dqs(uint base, uint count, uvec4 joints, vec4 weights) {
    float wsum = weights.x + weights.y + weights.z + weights.w;
    if (count == 0u || wsum <= SKIN_WEIGHT_EPS) {
        return SkinTransform(vec4(0., 0., 0., 1.), vec4(0.));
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
    return SkinTransform(qr, vec4(t, 0.));
}

// The immutable table grows down from the end of the palette buffer.
// The same code runs in compute and in the uncached vertex fallback.
SkinTransform corrected_dqs(uint base, uvec4 header, uint vertex) {
    uint table = uint(bones.items.length()) - header.z;
    BoneDq binding = bones.items[table + vertex];
    uvec4 data = floatBitsToUint(binding.real);
    uvec4 original = uvec4(data.x & 65535u, data.x >> 16u, data.y & 65535u, data.y >> 16u);
    SkinTransform result = blend_dqs(base, header.x, original, binding.dual);
    if (header.w == 0u) return result;
    for (uint i = data.z; i < data.z + data.w; ++i) {
        BoneDq pair = bones.items[table + header.y + (i >> 1u)];
        vec4 delta = (i & 1u) == 0u ? pair.real : pair.dual;
        BoneDq driver = bones.items[base + header.x + floatBitsToUint(delta.w)];
        if (driver.dual.x > SKIN_WEIGHT_EPS) {
            vec4 q = driver.real;
            vec3 rotated = delta.xyz + SKIN_DOUBLE * cross(q.xyz, cross(q.xyz, delta.xyz) + q.w * delta.xyz);
            result.translation.xyz += driver.dual.x * rotated;
        }
    }
    return result;
}

#ifndef SKIN_COMPUTE
layout(std430, set = 0, binding = 9) readonly buffer Transforms {
    SkinTransform items[];
} transforms;

SkinTransform vertex_transform(uint base, uint count, uvec4 joints, vec4 weights) {
    if ((count & 0x40000000u) == 0u) {
        return blend_dqs(base, count, joints, weights);
    }
    uvec4 header = floatBitsToUint(bones.items[base].real);
    uint vertex = joints.x - header.x;
    if (vertex >= header.y) {
        return blend_dqs(base + 1u, header.x, joints, weights);
    }
    // Offsets are one-based so zero always selects the direct shader path.
    // An equivalent garment binding may share the body's cached transform.
    uvec4 cache = floatBitsToUint(bones.items[base].dual);
    if (cache.y != 0u) {
        uint source = floatBitsToUint(bones.items[cache.y - 1u].dual.x);
        if (source != 0u) {
            uint table = uint(bones.items.length()) - header.z;
            BoneDq group = bones.items[table + cache.z + vertex / 8u];
            uvec4 ids = floatBitsToUint((vertex & 4u) == 0u ? group.real : group.dual);
            return transforms.items[source - 1u + ids[vertex & 3u]];
        }
    } else if (cache.x != 0u) {
        return transforms.items[cache.x - 1u + vertex];
    }
    return corrected_dqs(base + 1u, header, vertex);
}

void skin_dqs(uint base, uint count, uvec4 joints, vec4 weights,
              inout vec3 pos, inout vec3 norm) {
    if (count == 0u) return;
    SkinTransform skin = vertex_transform(base, count, joints, weights);
    vec4 qr = skin.rotation;
    pos = pos + SKIN_DOUBLE * cross(qr.xyz, cross(qr.xyz, pos) + qr.w * pos) + skin.translation.xyz;
    norm = norm + SKIN_DOUBLE * cross(qr.xyz, cross(qr.xyz, norm) + qr.w * norm);
}
#endif
