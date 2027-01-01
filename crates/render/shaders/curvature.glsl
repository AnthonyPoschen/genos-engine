#ifndef GENOS_CURVATURE
#define GENOS_CURVATURE
// Matches genos_math::curvature. Stay relative to the observer for precision.
const float PLANET_RADIUS_M = 6371000.0;
float curve_drop(vec2 dxz) {
    float d2 = dot(dxz, dxz);
    return d2 / (PLANET_RADIUS_M + sqrt(max(0., PLANET_RADIUS_M * PLANET_RADIUS_M - d2)));
}
vec3 curve_relative(vec3 relative) {
    relative.y -= curve_drop(relative.xz);
    return relative;
}
#endif
