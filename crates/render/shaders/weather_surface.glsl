bool surface_cell(uint at, vec2 world, out vec2 position) {
    uvec4 grid = scene.tail[at];
    vec2 origin = uintBitsToFloat(grid.zw);
    float spacing = uintBitsToFloat(scene.tail[at + 1u].x);
    position = (world - origin) / spacing;
    vec2 cell = floor(position);
    if (any(lessThan(cell, vec2(0))) || any(greaterThanEqual(cell, vec2(grid.xy)))) return false;
    return true;
}

// Reconstruct the visible response from cell centres. Apply each
// material's saturation curve before mixing so a sealed neighbour cannot
// turn soil moisture into standing water. Masked parents carry no weight.
void surface_sample(uint at, vec2 position, bool pavement, float drain, out vec4 water, out vec4 material) {
    ivec2 size = ivec2(scene.tail[at].xy);
    vec2 q = position - 0.5;
    ivec2 lo = ivec2(floor(q));
    vec2 f = fract(q);
    water = vec4(0.0);
    material = vec4(0.0);
    uint reservoirs = 0u;
    if (pavement) {
        uint trailer = scene.tail[scene.weather_at + 1u].w >> 8u;
        if (trailer != 0u) reservoirs = scene.tail[scene.weather_at + trailer].w;
    }
    float total = 0.0;
    for (int i = 0; i < 4; ++i) {
        ivec2 offset = ivec2(i & 1, i >> 1);
        ivec2 cell = clamp(lo + offset, ivec2(0), size - 1);
        uint column = at + 3u + 4u * uint(cell.y * size.x + cell.x);
        uvec4 state = scene.tail[column + 2u];
        if (state.y == 0u) continue;
        vec2 weights = mix(1.0 - f, f, vec2(offset));
        float w = weights.x * weights.y;
        vec4 value = unpackUnorm4x8(state.z);
        vec4 response = unpackUnorm4x8(state.w);
        // Decode the sealed flag before interpolation. Low bits hold fog width.
        response.z = float((state.w >> 23u) & 1u);
        if (pavement) {
            value.yw = vec2(0.0);
            if (reservoirs != 0u) {
                uint i = (column - scene.weather_at) >> 2u;
                uvec4 depths = scene.tail[scene.weather_at + reservoirs + (i >> 2u)];
                vec4 d = unpackUnorm4x8(depths[i & 3u]);
                value.yw = mix(d.xz * d.xz, d.yw * d.yw, drain);
            }
            response.z = 1.0;
        }
        value.x = max(smoothstep(0.35,1.0,value.x) * (1.0 - response.z),
                      smoothstep(0.0,0.02,value.y));
        water += w * value;
        material += w * response;
        total += w;
    }
    water /= max(total, 1e-6);
    material /= max(total, 1e-6);
}

// Match the actual support height so a road below a deck cannot wet
// the deck. Feather the outer routing halo into the coarse response.
void surface_runoff(vec3 world, inout vec4 water, inout vec4 material) {
    uint offset = scene.tail[scene.weather_at + 1u].w >> 8u;
    if (offset == 0u) return;
    uint at = scene.weather_at + offset;
    vec3 grid = uintBitsToFloat(scene.tail[at].xyz);
    if (grid.z == 0.0) return;
    vec2 q = world.xz - grid.xy - 0.5;
    vec2 bound = min(q, grid.z - 1.0 - q);
    float fade = smoothstep(8.0, 16.0, min(bound.x, bound.y));
    if (fade <= 0.0) return;
    uvec2 lo = uvec2(floor(q));
    vec2 f = fract(q);
    vec3 local = vec3(0.0);
    for (uint i = 0u; i < 4u; ++i) {
        uvec2 d = uvec2(i & 1u, i >> 1u);
        vec2 w = mix(1.0 - f, f, vec2(d));
        uvec2 p = lo + d;
        vec4 c = uintBitsToFloat(scene.tail[at + 1u + p.y * uint(grid.z) + p.x]);
        float match_height = 1.0 - smoothstep(0.18, 0.48, abs(c.x - world.y));
        local += vec3(c.yz,1.) * (w.x*w.y*c.w*match_height);
    }
    if (local.z <= 0.) return;
    float weight = fade * local.z;
    float sealed = local.y / local.z;
    float free = clamp(local.x / local.z * 0.1,0.,1.);
    water.x = mix(water.x, max(water.x*(1.-sealed),smoothstep(0.,0.02,free)),weight);
    water.y = mix(water.y,free,weight);
    material.z = mix(material.z,sealed,weight);
}

bool mesh_sheltered(vec3 world) {
    const float MIN_SHELTER_CLEARANCE_M = 0.04;
    const float MAX_SHELTER_CLEARANCE_M = 32.0;

    uvec4 config = scene.tail[scene.weather_at - 3u];
    if (config.x == 0u) return false;
    vec2 q = (world.xz - uintBitsToFloat(config.yw))*4.0;
    if (any(lessThan(q,vec2(0))) || any(greaterThanEqual(q,vec2(256)))) return false;
    vec4 plane = uintBitsToFloat(scene.tail[config.x + uint(q.y)*256u + uint(q.x)]);
    float clearance = plane.x + dot(plane.yz, (fract(q)-0.5)*0.25) - world.y;
    return plane.w > 0.0 && clearance > MIN_SHELTER_CLEARANCE_M && clearance <= MAX_SHELTER_CLEARANCE_M;
}

float weather_surface(vec3 world, vec3 geometric, bool foliage, uint flags, float drain, inout vec3 color,
                     inout vec3 normal, inout float roughness, inout float metallic) {
    const float MIN_WET_SURFACE_NORMAL_Y = 0.05;
    uint at = scene.weather_at;
    if (at == 0u || geometric.y <= MIN_WET_SURFACE_NORMAL_Y) return 0.0;
    uint count = scene.tail[at + 1u].w & 255u;
    uint child = at + 3u + 4u * scene.tail[at].x * scene.tail[at].y;
    vec2 position;
    for (uint i = 0u; i < count; ++i) {
        if (surface_cell(child, world.xz, position)) {
            at = child;
            break;
        }
        child += 3u + 4u * scene.tail[child].x * scene.tail[child].y;
    }
    if (!surface_cell(at, world.xz, position)) return 0.0;
    vec4 water, material;
    surface_sample(at, position, (flags & (1u << 31u)) != 0u, drain, water, material);
    if (!foliage) surface_runoff(world,water,material);
    if (all(equal(water,vec4(0.0))) && material.x == 0.0) return 0.0;
    if (mesh_sheltered(world)) return 0.0;
    if (has_roof() && world.y <= scene.ceiling.x && floor_span(world.xz)) return 0.0;
    if (!occ_grid_empty() && scene_segment_blocked(world + vec3(0,0.04,0),
                                                  world + vec3(0,32,0))) return 0.0;
    float loose = material.y;
    float sealed = material.z;
    float wet = foliage ? material.x : max(water.x, smoothstep(0.0,0.02,water.y));
    float upward = smoothstep(0.05,0.75,geometric.y);
    wet *= upward;
    float coarse = cloud_noise(world.xz * 0.78);
    float relief = 0.74 * coarse + 0.26 * cloud_noise(world.xz * 3.2);
    float retention = mix(0.8 - 0.4 * loose,1.0,sealed);
    float level = smoothstep(0.982,0.999,geometric.y);
    // Free water is encoded over 10 mm. Wet the whole exposed patch
    // first (Surface::FILM_MM = 0.2 mm). Small depressions fill before
    // the broad ones. Near-level sealed ground can eventually flood.
    float standing = max(0.0, (water.y - 0.02) / 0.98);
    float basin = 0.94 * relief * mix(0.7, 1.0, relief);
    float pool = foliage ? 0.0 : level * step(0.999, wet)
        * smoothstep(basin, basin + 0.06, standing * retention);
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
    // Continuous coverage of the air/water interface. Porous materials
    // absorb most of the water until a puddle covers them.
    float film = wet * wet * mix(0.22, 0.85, sealed);
    return max(film, pool) * (1.0 - snow) * (1.0 - ice);
}

// Weather uses two low bits per oct coordinate for four bits of coverage.
// Leave the full precision layout untouched for scenes without weather.
uint weather_normal(uint bits, float film) {
    if (scene.weather_at == 0u) return bits;
    uint level = uint(round(clamp(film, 0.0, 1.0) * 15.0));
    return (bits & 0xfffcfffcu) | (level & 3u) | ((level >> 2u) << 16u);
}
