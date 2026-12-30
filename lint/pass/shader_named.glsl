#version 450

const float QUARTER = 0.25;
const float BIAS = 0.1;

float shade(float x) {
    return x * QUARTER + BIAS;
}

bool retry(float contrast) {
    const float RETRACE = 0.22;
    return contrast >= RETRACE;
}

vec2 screen_uv(vec2 pos) {
    return pos * 0.5 + 0.5;
}
