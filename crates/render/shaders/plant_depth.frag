#version 450
#extension GL_GOOGLE_include_directive : require
#include "scope_portal.glsl"
void main() {
    if (scope_portal_cuts(vec3(0), 0u)) discard;
}
