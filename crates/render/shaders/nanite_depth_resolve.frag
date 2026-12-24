#version 450
#extension GL_EXT_shader_explicit_arithmetic_types_int64 : require

// Fullscreen depth-resolve fragment shader: populates the hardware D32_SFLOAT depth
// attachment from the 64-bit Visibility Buffer (Reversed-Z; empty pixels write 0.0).

layout(push_constant) uniform DepthResolvePush {
    uvec2 dims;
} pc;

layout(std430, binding = 0) readonly buffer VisibilityBuffer {
    uint64_t vis_buffer[];
};

void main() {
    uvec2 px = uvec2(gl_FragCoord.xy);
    if (px.x >= pc.dims.x || px.y >= pc.dims.y) {
        gl_FragDepth = 0.0;
        return;
    }
    uint64_t packed = vis_buffer[px.y * pc.dims.x + px.x];
    float d = (packed != 0ul) ? uintBitsToFloat(uint(packed >> 32ul)) : 0.0;
    gl_FragDepth = d;
}
