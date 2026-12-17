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
