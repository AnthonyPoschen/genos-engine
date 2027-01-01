// Direction bins: 2 theta columns of azimuth by theta rows of z.
uint cone_dir_bin(vec3 d, uint theta) {
    float u = fract(atan(d.y, d.x) / CONE_TAU);
    float v = clamp(CONE_HALF * (d.z + 1.0), 0.0, 1.0);
    uint x = min(uint(u * float(2u * theta)), 2u * theta - 1u);
    uint y = min(uint(v * float(theta)), theta - 1u);
    return y * 2u * theta + x;
}
vec3 cone_bin_dir(uint bin, uint theta) {
    float u = (float(bin % (2u * theta)) + CONE_HALF) / float(2u * theta);
    float v = (float(bin / (2u * theta)) + CONE_HALF) / float(theta);
    float phi = u * CONE_TAU;
    // The midpoint rows have mean z² = (1 - 1/theta²)/3. Restore the
    // sphere's second moment without leaving any row (theta >= 2).
    float t = float(theta);
    float z = (v * CONE_HALVES - 1.0) * inversesqrt(1.0 - 1.0 / (t * t));
    float r = sqrt(max(1.0 - z * z, 0.0));
    return vec3(r * cos(phi), r * sin(phi), z);
}
