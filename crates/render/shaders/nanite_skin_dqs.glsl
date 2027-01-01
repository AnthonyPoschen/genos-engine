// Dual Quaternion Skinning + sparse corrective cache lookup for Nanite shaders.
// Expects `nanite_skin_bones` (NaniteBoneDq items[]) and `nanite_skin_transforms`
// (NaniteSkinTransform items[]) to be declared before including this file.
// Matches `skin_dqs.glsl:27-130` bit-for-bit.
#ifndef NANITE_SKIN_DQS_GLSL
#define NANITE_SKIN_DQS_GLSL

NaniteSkinTransform nanite_blend_dqs(uint base, uint count, uvec4 joints, vec4 weights) {
    float wsum = weights.x + weights.y + weights.z + weights.w;
    if (count == 0u || wsum <= NANITE_SKIN_WEIGHT_EPS) {
        return NaniteSkinTransform(vec4(0.0, 0.0, 0.0, 1.0), vec4(0.0));
    }
    vec4 w = weights / wsum;
    uint j0 = base + min(joints.x, count - 1u);
    vec4 q0 = nanite_skin_bones.items[j0].real;
    vec4 d0 = nanite_skin_bones.items[j0].dual;
    vec4 br = q0 * w.x;
    vec4 bd = d0 * w.x;
    if (w.y > 0.0) {
        uint j1 = base + min(joints.y, count - 1u);
        vec4 q1 = nanite_skin_bones.items[j1].real;
        vec4 d1 = nanite_skin_bones.items[j1].dual;
        float s1 = dot(q0, q1) < 0.0 ? -w.y : w.y;
        br += q1 * s1;
        bd += d1 * s1;
    }
    if (w.z > 0.0) {
        uint j2 = base + min(joints.z, count - 1u);
        vec4 q2 = nanite_skin_bones.items[j2].real;
        vec4 d2 = nanite_skin_bones.items[j2].dual;
        float s2 = dot(q0, q2) < 0.0 ? -w.z : w.z;
        br += q2 * s2;
        bd += d2 * s2;
    }
    if (w.w > 0.0) {
        uint j3 = base + min(joints.w, count - 1u);
        vec4 q3 = nanite_skin_bones.items[j3].real;
        vec4 d3 = nanite_skin_bones.items[j3].dual;
        float s3 = dot(q0, q3) < 0.0 ? -w.w : w.w;
        br += q3 * s3;
        bd += d3 * s3;
    }
    float inv_len = inversesqrt(max(dot(br, br), NANITE_SKIN_NORM_EPS));
    vec4 qr = br * inv_len;
    vec4 qd = bd * inv_len;
    vec3 t = NANITE_SKIN_DOUBLE * (qr.w * qd.xyz - qd.w * qr.xyz + cross(qr.xyz, qd.xyz));
    return NaniteSkinTransform(qr, vec4(t, 0.0));
}

NaniteSkinTransform nanite_corrected_dqs(uint base, uvec4 header, uint vertex) {
    uint table = uint(nanite_skin_bones.items.length()) - header.z;
    NaniteBoneDq binding = nanite_skin_bones.items[table + vertex];
    uvec4 data = floatBitsToUint(binding.real);
    uvec4 original = uvec4(data.x & 65535u, data.x >> 16u, data.y & 65535u, data.y >> 16u);
    NaniteSkinTransform result = nanite_blend_dqs(base, header.x, original, binding.dual);
    if (header.w == 0u) {
        return result;
    }
    for (uint i = data.z; i < data.z + data.w; ++i) {
        NaniteBoneDq pair = nanite_skin_bones.items[table + header.y + (i >> 1u)];
        vec4 delta = (i & 1u) == 0u ? pair.real : pair.dual;
        NaniteBoneDq driver = nanite_skin_bones.items[base + header.x + floatBitsToUint(delta.w)];
        if (driver.dual.x > NANITE_SKIN_WEIGHT_EPS) {
            vec4 q = driver.real;
            vec3 rotated = delta.xyz + NANITE_SKIN_DOUBLE * cross(q.xyz, cross(q.xyz, delta.xyz) + q.w * delta.xyz);
            result.translation.xyz += driver.dual.x * rotated;
        }
    }
    return result;
}

NaniteSkinTransform nanite_vertex_transform(uint base, uint count, uvec4 joints, vec4 weights) {
    if ((count & 0x40000000u) == 0u) {
        return nanite_blend_dqs(base, count, joints, weights);
    }
    uvec4 header = floatBitsToUint(nanite_skin_bones.items[base].real);
    uint vertex = joints.x - header.x;
    if (vertex >= header.y) {
        return nanite_blend_dqs(base + 1u, header.x, joints, weights);
    }
    uvec4 cache = floatBitsToUint(nanite_skin_bones.items[base].dual);
    if (cache.y != 0u) {
        uint source = floatBitsToUint(nanite_skin_bones.items[cache.y - 1u].dual.x);
        if (source != 0u) {
            uint table = uint(nanite_skin_bones.items.length()) - header.z;
            NaniteBoneDq group = nanite_skin_bones.items[table + cache.z + vertex / 8u];
            uvec4 ids = floatBitsToUint((vertex & 4u) == 0u ? group.real : group.dual);
            return nanite_skin_transforms.items[source - 1u + ids[vertex & 3u]];
        }
    } else if (cache.x != 0u) {
        return nanite_skin_transforms.items[cache.x - 1u + vertex];
    }
    return nanite_corrected_dqs(base + 1u, header, vertex);
}

void nanite_apply_dqs_skin(GpuInstanceTransform inst, uvec4 cs, inout vec3 pos, inout vec3 norm) {
    uint flags = nanite_inst_flags(inst);
    uint dqs_count = nanite_inst_skin_count(inst)
        | (((flags & NANITE_INST_FLAG_SKIN_CORRECTIVE) != 0u) ? 0x40000000u : 0u);
    if (dqs_count == 0u) {
        return;
    }
    uvec4 joints = uvec4(cs.y & 0xFFFFu, cs.y >> 16u, cs.z & 0xFFFFu, cs.z >> 16u);
    vec4 weights = unpackUnorm4x8(cs.w);
    NaniteSkinTransform xf = nanite_vertex_transform(nanite_inst_skin_base(inst), dqs_count, joints, weights);
    nanite_apply_skin_transform(xf, pos, norm);
}

#endif
