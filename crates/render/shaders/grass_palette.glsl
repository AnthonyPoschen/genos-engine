// The mean canopy colour for each stand. As blades fall below pixel
// width they approach the same colour used by the terrain underneath.
vec3 grass_palette(float dry) {
    const vec3 fescue = vec3(0.165, 0.272, 0.121);
    const vec3 rye = vec3(0.199, 0.301, 0.093);
    const vec3 oats = vec3(0.252, 0.315, 0.118);
    const vec2 green_range = vec2(-0.53, 0.02);
    const vec2 ripe_range = vec2(0.04, 0.67);
    vec3 grass = mix(fescue, rye, smoothstep(green_range.x, green_range.y, dry));
    return mix(grass, oats, smoothstep(ripe_range.x, ripe_range.y, dry));
}

// One world-space pattern for every patch size and the ground beneath it.
vec2 grass_bands(vec2 p) {
    const vec2 colour_scale = vec2(0.045, 0.064);
    const vec2 colour_curl = vec2(1.74, 2.31);
    const vec2 broad = vec2(0.016, 0.009);
    const float drift = 2.7;
    return sin(p * colour_scale + colour_curl * cos(p.yx * colour_scale + drift * sin(p * broad)));
}

float grass_density(vec2 band) {
    const vec2 fringe = vec2(-0.84, 1.14);
    return smoothstep(fringe.x, fringe.y, band.x - band.y);
}

vec3 grass_stand(vec2 band, float dry, float footprint) {
    const float ripeness = 0.125;
    const vec2 fade = vec2(3., 20.);
    return grass_palette(dry + ripeness * (band.x + band.y) * (1. - smoothstep(fade.x, fade.y, footprint)));
}
