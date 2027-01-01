// Project sparse jittered points from a thin spherical shell. Work in
// equatorial space so camera translation and yaw never reseed the sky.
vec3 stellar_light(vec3 ray, vec4 spin) {
    float north = spin.x * ray.y - spin.y * ray.z;
    float meridian = spin.y * ray.y + spin.x * ray.z;
    vec3 p = vec3(spin.w * ray.x + spin.z * meridian, north,
                  spin.w * meridian - spin.z * ray.x) * 64.0;
    uvec3 cell = uvec3(floor(p + 65.0));
    uint h = (cell.x * 73856093u) ^ (cell.y * 19349663u) ^ (cell.z * 83492791u); // visual noise: stars can share brightness and jitter
    h ^= h >> 16u;
    h *= 0x7feb352du;
    h ^= h >> 15u;
    if ((h & 7u) != 0u) return vec3(0.);
    vec3 centre = vec3((uvec3(h) >> uvec3(3, 10, 17)) & 127u) / 127.0;
    vec3 d = fract(p) - (0.18 + 0.64 * centre);
    float bright = float(h >> 24u) / 255.0;
    float energy = (0.08 + 1.8 * pow(bright, 6.0)) * exp(-dot(d,d) * 170.0);
    return energy * mix(vec3(1.,0.8,0.6), vec3(0.68,0.84,1.), centre.z);
}

// Only infinite camera and reflection rays see these sources. Cloud and
// local weather transmission are applied to the whole sky by the caller.
vec3 night_radiance(vec3 ray, vec3 sun, float extinction) {
    vec4 moon = uintBitsToFloat(scene.tail[scene.night_at]);
    vec4 spin = uintBitsToFloat(scene.tail[scene.night_at + 1u]);
    float night = smoothstep(0.06, 0.22, -sun.y);
    float clear = smoothstep(0.0, 0.12, ray.y) * exp(-0.12 * extinction / max(ray.y, 0.04));
    float glare = moon.w * max(moon.y, 0.0);
    vec3 stars = stellar_light(ray, spin) * (1.0 - 0.62 * glare);
    vec3 delta = ray - moon.xyz;
    float r2 = dot(delta,delta);
    vec3 glow = vec3(0.04,0.055,0.08) * glare * exp(-r2 * 85.);
    // A half-degree sphere. Its surface normal faces the viewer at
    // disc centre. The actual sun vector sets the terminator orientation.
    vec3 limb = delta / 0.00465;
    float radius = length(limb);
    float mask = 1.0 - smoothstep(0.86, 1.14, radius);
    vec3 normal = limb - moon.xyz * sqrt(max(0.0, 1.0-radius*radius));
    float lit = smoothstep(-0.04, 0.04, dot(normal,sun));
    vec3 disc = vec3(2.3,2.35,2.2) * lit * smoothstep(0.,0.005,moon.w);
    return night * clear * (mix(stars,disc,mask) + glow);
}
