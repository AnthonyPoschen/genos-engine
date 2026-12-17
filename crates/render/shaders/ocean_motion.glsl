// Mirrors genos_math::optics::gerstner_motion. The CPU has already reduced
// phase at the eye in f64. Solve for the horizontal offset in local meters.
struct OceanWave {
    vec4 axis;  // unit travel direction, wave number, phase at eye
    vec4 shape; // amplitude, steepness, speed, reserved
};
OceanWave ocean_wave(int i);

struct OceanSample {
    float height;
    vec3 normal;
    vec2 velocity;
    float compression;
};

OceanSample ocean_sample(vec2 relative_xz, int wave_count, float depth, float shore_cap) {
    const float residual_limit = 1.0e-14;
    const float determinant_floor = 1.0e-12;
    const float half_step = 0.5;
    const int iteration_cap = 16;
    const vec3 up = vec3(0.0, 1.0, 0.0);
    vec2 delta = vec2(0.0);
    vec2 accepted = delta;
    float best_error = uintBitsToFloat(0x7f800000u);
    OceanSample best = OceanSample(0.0, up, vec2(0.0), 0.0);
    for (int iteration = 0; iteration < iteration_cap; ++iteration) {
        vec2 residual = delta;
        vec3 jacobian = vec3(1.0, 0.0, 1.0); // xx, xz, zz
        float height = 0.0;
        vec3 normal = up;
        vec2 velocity = vec2(0.0);
        for (int i = 0; i < wave_count; ++i) {
            OceanWave w = ocean_wave(i);
            vec2 axis = w.axis.xy;
            float k = w.axis.z;
            float amplitude = w.shape.x;
            float steepness = w.shape.y;
            float phase = w.axis.w + k * dot(axis, relative_xz) + k * dot(axis, delta);
            float s = sin(phase);
            float c = cos(phase);
            float slope = k * amplitude;
            float compression = slope * steepness * s;
            jacobian -= compression * axis.xxy * axis.xyy;
            residual += amplitude * (axis * (steepness * c));
            height += amplitude * s;
            normal.xz -= slope * (axis * c);
            normal.y -= compression;
            velocity += w.shape.z * slope * (axis * (steepness * s));
        }
        float error = dot(residual, residual);
        if (error >= best_error) {
            delta = (delta + accepted) * half_step;
            continue;
        }
        best = OceanSample(height, normal, velocity, 1.0 - normal.y);
        best_error = error;
        if (error < residual_limit) break;
        accepted = delta;
        float det = jacobian.x * jacobian.z - jacobian.y * jacobian.y;
        if (abs(det) < determinant_floor) break;
        delta -= (jacobian.zx * residual - jacobian.y * residual.yx) / det;
    }
    float limit = depth * shore_cap;
    best.normal = abs(best.height) > limit ? up : normalize(best.normal);
    best.height = clamp(best.height, -limit, limit);
    return best;
}
