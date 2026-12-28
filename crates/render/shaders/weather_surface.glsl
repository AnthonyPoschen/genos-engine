bool surface_cell(uint at, vec2 world, out uint column) {
    uvec4 grid = scene.tail[at];
    vec2 origin = uintBitsToFloat(grid.zw);
    float spacing = uintBitsToFloat(scene.tail[at + 1u].x);
    vec2 cell = floor((world - origin) / spacing);
    if (any(lessThan(cell, vec2(0))) || any(greaterThanEqual(cell, vec2(grid.xy)))) return false;
    column = uint(cell.y) * grid.x + uint(cell.x);
    return true;
}

// Read the same cell as the weather ray. Exposed horizontal surfaces can
// retain water. A canopy uses interception instead of the soil store.
void weather_surface(vec3 world, vec3 geometric, bool foliage, inout vec3 color,
                     inout vec3 normal, inout float roughness, inout float metallic) {
    uint at = scene.weather_at;
    if (at == 0u || geometric.y <= 0.05) return;
    uint count = scene.tail[at + 1u].w;
    uint child = at + 3u + 3u * scene.tail[at].x * scene.tail[at].y;
    uint column;
    for (uint i = 0u; i < count; ++i) {
        if (surface_cell(child, world.xz, column)) {
            at = child;
            break;
        }
        child += 3u + 3u * scene.tail[child].x * scene.tail[child].y;
    }
    if (!surface_cell(at, world.xz, column)) return;
    uvec2 state = scene.tail[at + 5u + 3u * column].zw;
    if (state.x == 0u && (state.y & 255u) == 0u) return;
    if (has_roof() && world.y <= scene.ceiling.x && floor_span(world.xz)) return;
    if (!occ_grid_empty() && scene_segment_blocked(world + vec3(0,0.04,0),
                                                  world + vec3(0,32,0))) return;
    vec4 water = unpackUnorm4x8(state.x);
    vec4 material = unpackUnorm4x8(state.y);
    float loose = material.y;
    float sealed = material.z;
    float wet = foliage ? material.x : max(smoothstep(0.35,1.0,water.x) * (1.0 - sealed),
                                            smoothstep(0.0,0.07,water.y));
    float upward = smoothstep(0.05,0.75,geometric.y);
    wet *= upward;
    float coarse = cloud_noise(world.xz * 0.78);
    float relief = 0.74 * coarse + 0.26 * cloud_noise(world.xz * 3.2);
    float retention = mix(0.8 - 0.4 * loose,1.0,sealed);
    float level = smoothstep(0.982,0.999,geometric.y);
    float pool = foliage ? 0.0 : level * smoothstep(relief,relief + 0.08,water.y * retention);
    float ice = foliage ? 0.0 : upward * smoothstep(0.0,0.3,water.w);
    float snow = upward * smoothstep(0.52 * relief,0.52 * relief + 0.48,
                                    water.z * (foliage ? material.w : 1.0));
    float slick = max(pool,ice);
    float darkening = foliage ? 0.22 : mix(0.45 + 0.15 * loose,0.27,sealed);
    color *= (1.0 - wet * darkening) * (1.0 - 0.34 * pool);
    color = mix(color,vec3(0.30,0.44,0.53),ice * 0.54);
    color = mix(color,vec3(0.79,0.85,0.91) * (0.91 + 0.09 * relief),snow);
    roughness = mix(roughness, min(roughness,0.34),wet);
    roughness = mix(roughness,0.085,slick);
    roughness = mix(roughness,0.82,snow);
    metallic *= (1.0 - snow) * (1.0 - slick);
    normal = normalize(mix(normal, geometric,0.88 * max(snow,slick)));
}
