// lamp.x bits 27 and 28, shared with gpu/view_quality.rs.
// Direct shadows only. Bounced light still respects walls.
bool cone_shadow_off() {
    return ((pc.lamp.x >> 27u) & 3u) == 3u;
}
bool cone_skip_shadow(vec3 pos) {
    uint range = (pc.lamp.x >> 27u) & 3u;
    if (range == 0u) return false;
    if (range == 3u) return true;
    const float nearShadowMetres = 75.0;
    const float mediumShadowMetres = 300.0;
    float reach = range == 1u ? nearShadowMetres : mediumShadowMetres;
    vec3 d = pos - scene.eye.xyz;
    return dot(d, d) > reach * reach;
}
