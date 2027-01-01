// The resident scene block every pass reads (pack.rs scene_bytes writes it).
//
// Fixed fields first, then a tail of 16-byte words that holds the lamps, the
// occluders and the grids over them. The lamps and occluders are read through
// scene_lamp and scene_occ; the grids through the helpers in scene_rays.glsl.

struct Lamp {
    vec4 pos;
    // rgb is the colour. w is the range in metres past which the lamp adds nothing
    // (pack.rs lamp_range); 0 for a sun, which reaches everywhere.
    vec4 color;
};
struct Occ {
    vec4 center_shape;
    vec4 extent;
    vec4 albedo;
    // x is reflectance, an albedo 0..1 (divided by pi where it shades). y is the
    // surface-color mix. Below zero means the game default. z and w are the cosine
    // and sine of the turn about +Y (a square solid's yaw; 1 and 0 for no turn).
    vec4 bounce;
};
#ifndef GENOS_SCENE_BINDING
#define GENOS_SCENE_BINDING 0
#endif
layout(std430, set = 0, binding = GENOS_SCENE_BINDING)
#ifndef GENOS_SHADOW_BUILD
readonly
#endif
buffer SceneData {
    uint lamp_count;
    uint occ_count;
    uint obj_count;
    uint pad0;
    vec4 eye; // xyz position, w terrain horizon in metres (zero disables the fade)
    // xyz the fire's place, w its strength; rgb its colour.
    vec4 fire_pos;
    vec4 fire_color; // w is atmospheric extinction per km (zero for legacy scenes)
    // xyz is the floor center. w is half extent on X.
    vec4 floor_center;
    // x is half extent on Z. yzw is the floor color.
    vec4 floor_data;
    // xyz is the camera basis. w is tan(half fov); the parallel view's half
    // height in metres (0 for a perspective view); aspect.
    vec4 view_right;
    vec4 view_up;
    vec4 view_forward;
    // x is the roof underside height over the floor footprint (0 = no roof). yzw is its color.
    vec4 ceiling;
    // rgb is the sky's radiance (0 = no sky): what a ray that leaves the scene brings.
    vec3 sky;
    float relative_z; // Clip z translation for an eye-relative view. Zero selects world coordinates.
    // Sparse occluder box: origin x, origin z, cell size, origin y.
    vec4 occ_grid;
    // Lamp grid: low x, low z, cell size, projector start word * 4 + count.
    vec4 lamp_grid;
    // Cells: occluder box x and z, lamp grid x and z. The occluder y count is grid word 1.
    uvec4 grid_dims;
    // Tail word where the lamps start (2 per lamp), the occluders (4 each), and the
    // grid words (4 uints per tail word); w is the sun count.
    uvec4 tail_at;
    // Grid word of the occluder directory, the lamp cell table and the sun list.
    // A lamp cell holds (first word, count). The directory layout is in scene_rays.glsl.
    uvec4 grid_at;
    vec4 scope_mask; // NDC centre, radius in half heights, magnification
    vec2 scope_offset; // xy clip translation per unit w
    uint night_at; // moon and stellar rotation, zero when disabled
    uint weather_at; // regional weather tail word, zero when absent
    vec4 monitor_eye; // w is one for a live feed
    vec4 monitor_forward;
    vec4 monitor_right;
    vec4 monitor_down;
    vec4 monitor_inverse[6]; // three inverse homography rows per display
    vec4 clouds; // xz displacement, base altitude, coverage
#ifdef GENOS_TERRAIN_BEACH
    vec4 beach_bounds; // min xz, max xz
    vec4 beach_sand; // dry linear RGB and upper beach height, zero disables
    vec4 beach_sea; // mean level, current level, wave amplitude, seconds
#endif
    layout(offset = 512) uvec4 tail[]; // SCENE_TAIL, including reserved terrain words
} scene;

int monitor_panel(vec2 ndc, out vec2 uv) {
    vec3 p = vec3(ndc, 1.);
    for (int i = 0; i < 6; i += 3) {
        vec3 q = vec3(dot(scene.monitor_inverse[i].xyz, p),
                      dot(scene.monitor_inverse[i+1].xyz, p),
                      dot(scene.monitor_inverse[i+2].xyz, p));
        if (max(abs(q.x), abs(q.y)) < q.z) {
            uv = q.xy / q.z;
            return i / 3;
        }
    }
    return -1;
}

vec3 scene_world(vec3 p) {
    return scene.relative_z != 0.0 ? p + scene.eye.xyz : p;
}

Lamp scene_lamp(uint i) {
    uint at = scene.tail_at.x + i * 2u;
    Lamp lamp;
    lamp.pos = uintBitsToFloat(scene.tail[at]);
    lamp.color = uintBitsToFloat(scene.tail[at + 1u]);
    return lamp;
}

Occ scene_occ(uint i) {
    uint at = scene.tail_at.y + i * 4u;
    Occ occ;
    occ.center_shape = uintBitsToFloat(scene.tail[at]);
    occ.extent = uintBitsToFloat(scene.tail[at + 1u]);
    occ.albedo = uintBitsToFloat(scene.tail[at + 2u]);
    occ.bounce = uintBitsToFloat(scene.tail[at + 3u]);
    return occ;
}

uint grid_word(uint u) {
    uvec4 v = scene.tail[scene.tail_at.z + (u >> 2u)];
    return v[u & 3u];
}
