#include "clouds.glsl"
// Probe word 21 is free between compaction and the merge weight pass.
// All directions leaving this probe have the same ray to the moon.
const uint CONE_PROBE_LUNAR = 21u;
// Free until merge weights are written. One test covers every direction.
const uint CONE_PROBE_EMPTY = 22u;

// Sky light for the uncovered part of a cone. Include after cone_common.glsl.
bool cone_sky_on() {
    return (pc.lamp.x & CONE_SKY_FLAG) != 0u && any(greaterThan(scene.sky.rgb, vec3(0.0)));
}

// The local field covers nearby ground. A cone that
// escapes below its horizon sees sky light reflected by the ground.
// Diffuse bins split at the horizon. A glossy cone can straddle it.
vec3 cone_environment(float elevation, float half_width) {
    if (scene.eye.w <= 0.0) return scene.sky.rgb;
    vec3 ground = scene.sky.rgb * unpackUnorm4x8(pc.lamp.z).rgb;
    float sky = half_width > 0.0 ? smoothstep(-half_width, half_width, elevation)
                                 : step(0.0, elevation);
    return mix(ground, scene.sky.rgb, sky);
}
