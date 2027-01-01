// The lens of a magnified optic is a hole in the weapon (docs/systems/scopes.md).
// A surface with MAT_VIEWMODEL that lies in the portal's depth range along its
// axis, and whose line to the eye crosses the lens plane inside the lens disc,
// is discarded, so the world behind the optic is rasterized there. The block
// follows the vertex stage's view_proj (scope.rs ScopePortal).
//   a: lens centre (world), lens radius (0 = no portal)
//   b: axis (world, unit, away from the eye), nearest depth along the axis
//   c: eye (world), farthest depth along the axis
#ifndef SCOPE_PORTAL_GLSL
#define SCOPE_PORTAL_GLSL

layout(push_constant) uniform ScopePortal {
    layout(offset = 64) vec4 a;
    vec4 b;
    vec4 c;
    vec4 raster; // pixel centre, squared radius, +1 outside / -1 inside / 0 all
} scope_portal;

const uint MAT_VIEWMODEL = 32u;
const float SCOPE_PORTAL_EPS = 1.0e-5;

bool scope_portal_cuts(vec3 p, uint mat) {
    float side = scope_portal.raster.w;
    if (abs(side) > 1.) {
        vec2 uv;
        int panel = monitor_panel(gl_FragCoord.xy * scope_portal.raster.xy - 1., uv);
        if (side > 0.) return panel >= 0;
        return panel != int(-side) - 2 || (mat & MAT_VIEWMODEL) != 0u;
    }
    if (scope_portal.raster.w != 0.0) {
        vec2 offset = gl_FragCoord.xy - scope_portal.raster.xy;
        bool inside = dot(offset, offset) < scope_portal.raster.z;
        if (inside == (scope_portal.raster.w > 0.0)) return true;
        return inside && (mat & MAT_VIEWMODEL) != 0u;
    }
    if ((mat & MAT_VIEWMODEL) == 0u || !(scope_portal.a.w > 0.0)) {
        return false;
    }
    vec3 centre = scope_portal.a.xyz;
    vec3 axis = scope_portal.b.xyz;
    vec3 eye = scope_portal.c.xyz;
    float depth = dot(p - centre, axis);
    if (depth < scope_portal.b.w || depth > scope_portal.c.w) {
        return false;
    }
    float to_lens = dot(centre - eye, axis);
    float to_point = dot(p - eye, axis);
    if (to_point <= SCOPE_PORTAL_EPS) {
        return false;
    }
    vec3 crossing = eye + (p - eye) * (to_lens / to_point);
    return length(crossing - centre) < scope_portal.a.w;
}

#endif
