// The share of a lamp a pixel is lit by, from the blended share its probes
// see: the edge where the blend crosses a half, CONE_LAMP_EDGE either side.
float cone_lamp_share(float blended) {
    return smoothstep(CONE_HALF - CONE_LAMP_EDGE, CONE_HALF + CONE_LAMP_EDGE, blended);
}
// The low 15 bits hold the one-based ID (MAX_LAMPS is 4096).
// Only an exactly unit share may skip the float plane. A value that
// rounds to 65535 in the high half still needs its original float.
const uint CONE_LAMP_WORD_ID = 0x7fffu;
const uint CONE_UNIT_SHARE = 0x8000u;
const uint CONE_LAMP_WORD_SHIFT = 16u;
const float CONE_LAMP_WORD_STEPS = 65535.0;
uint cone_lamp_word(uint id, float seen) {
    return (seen == 1.0 ? CONE_UNIT_SHARE : 0u) | (id & CONE_LAMP_WORD_ID) | (uint(clamp(seen, 0.0, 1.0) * CONE_LAMP_WORD_STEPS + CONE_HALF) << CONE_LAMP_WORD_SHIFT);
}
uint cone_lamp_word_id(uint word) {
    return word & CONE_LAMP_WORD_ID;
}
float cone_lamp_word_seen(uint word) {
    return float(word >> CONE_LAMP_WORD_SHIFT) / CONE_LAMP_WORD_STEPS;
}
