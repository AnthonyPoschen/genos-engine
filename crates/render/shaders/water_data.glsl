// Same count as REFLECTOR_CAP in crates/render/src/reflections.rs.
const int PLANE_CAP = 12;
const int WAKE_CAP = 6;

struct Wake {
    vec4 origin; // camera-relative XZ, half beam, region
    vec4 motion; // relative heading XZ, speed, overlap
};

struct Plane {
    vec4 origin_hu;
    vec4 normal_hv;
    vec4 color;
    vec4 tangent;
    vec4 bitangent;
};

layout(std430, set = 0, binding = 0) readonly buffer WaterData {
    vec4 eye;
    vec4 forward;  // unit forward, screen-space reflection step budget
    vec4 right;    // unit right, caustics enabled
    vec4 up;
    vec4 params;
    vec4 sky;
    vec4 surface;
    Plane planes[PLANE_CAP];
    Wake wakes[WAKE_CAP];
    vec4 sun;      // unit vector towards the scene sun, w enables terrain curvature
    vec4 sunlight; // incident light on a horizontal patch
    vec4 ambient;  // scaled sky RGB, crest foam enabled
    vec4 clouds;
    vec4 lens;   // local surface normal, near distance (0 outside the crossing)
    vec4 scope_mask;   // NDC centre, height-relative radius, magnification
    vec4 scope_offset;
    vec4 display; // exposure scale, AgX, linear background, intensifier stops
    vec4 grid;   // columns (0 for CPU geometry), rows, wave count, shore cap
    vec4 sea;    // camera-relative level, depth, ocean shade, total amplitude
    vec4 wave_data[16]; // 8 pairs of vec4, see OceanWave
    vec2 axes[252];
    vec4 beach;
    float bed[4225];
    vec4 tiles[880];
} water;
