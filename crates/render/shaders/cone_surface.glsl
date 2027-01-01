#ifdef GENOS_GLASS
#define CONE_TABLE_BINDING 11
#define CONE_COARSE_BINDING 12
#else
#define CONE_TABLE_BINDING 1
#define CONE_COARSE_BINDING 4
#endif

// head holds atlas dimensions and coarse count. Level k + 2 uses lv[2k]
// for brick origin and offset, lv[2k + 1] for brick counts and pages_x.
// clip[k] is FieldLevel::clip. info holds fine and coarse origin offsets
// in table[], then their counts. Each origin is xyz and level.
layout(std430, set = 0, binding = CONE_TABLE_BINDING) readonly buffer ConeTable {
    uvec4 head;
    ivec4 lv[16];
    ivec4 clip[8];
    uvec4 info;
    uint table[];
} ctab;
// 26 words a coarse voxel (the last three each way's front along its axis): light and area for each way and the lamps
// (2 words each, 7 of them), then the occupancy word, the seat word, the
// albedo (2 words), each way's surface along its axis (3 words), each way's
// sun share (2 words). The light and the sun share are written by the light
// pass (cone_light.comp).
layout(std430, set = 0, binding = CONE_COARSE_BINDING)
#ifdef GENOS_GLASS
readonly
#endif
buffer ConeCoarse {
    uint cw[];
} ccoarse;
const float CONE_BASE = 1.0 / 64.0;
const int CONE_FINEST = 2;
const int CONE_COARSEST = 9;
// The first level the field holds for the whole scene; finer ones are clip
// volumes about the eye (cone_field.rs WHOLE_FINEST).
const int CONE_WHOLE_FINEST = 5;
// The levels a crossing reads, and the refine level of the walk.
const int CONE_REFINE = 3;
const int CONE_BRICK = 8;
const int CONE_PADDED = 10;
const uint CONE_NO_BRICK = 0xffffffffu;
const uint CONE_VOXEL_SEAT = 15u;
const uint CONE_VOXEL_PLANES = 18u; // half2 a pair of ways: each way's surface along its axis, in voxels
const uint CONE_VOXEL = 26u;
const float CONE_HALF = 0.5;
// A seat's position in its voxel: 10 bits an axis over two voxels' span.
const float CONE_SEAT_STEP = 2.0 / 1023.0;
float cone_size(int level) {
    return CONE_BASE * exp2(float(level));
}
// Whether the field holds `level` at `cell`: inside the level's clip volume.
// Past a fine level's volume the next coarser level stands in.
bool cone_held(int level, ivec3 cell) {
    if (level > CONE_COARSEST) {
        return true;
    }
    ivec4 c = ctab.clip[level - CONE_FINEST];
    return c.w == 0 || (all(greaterThanEqual(cell, c.xyz)) && all(lessThan(cell, c.xyz + ivec3(c.w))));
}
// The finest level from `level` up that holds the point `at`.
int cone_held_level(int level, vec3 at) {
    while (level < CONE_COARSEST && !cone_held(level, ivec3(floor(at / cone_size(level))))) {
        level++;
    }
    return level;
}

// The table entry of a voxel's brick, or CONE_NO_BRICK.
uint cone_entry(int level, ivec3 cell) {
    int k = level - CONE_FINEST;
    ivec4 o = ctab.lv[2 * k];
    ivec4 dims = ctab.lv[2 * k + 1];
    ivec3 rel = (cell >> 3) - o.xyz;
    if (any(greaterThanEqual(uvec3(rel), uvec3(dims.xyz)))) {
        return CONE_NO_BRICK;
    }
    if (dims.w != 0) {
        ivec3 p = rel >> 3;
        uint base = ctab.table[uint(o.w) + uint((p.z * ((dims.y + 7) >> 3) + p.y) * dims.w + p.x)];
        ivec3 b = rel & 7;
        return base == CONE_NO_BRICK ? base : ctab.table[base + uint(b.z * 64 + b.y * 8 + b.x)];
    }
    return ctab.table[uint(o.w) + uint((rel.z * dims.y + rel.y) * dims.x + rel.x)];
}
// A coarse voxel (first word) of the padded brick that holds `cell`, at the
// brick-relative padded index `local` (0..9), or CONE_NO_BRICK.
uint cone_coarse_voxel(uint slot, ivec3 local) {
    uint side = uint(CONE_PADDED);
    uvec3 t = uvec3(local);
    return (((slot * side + t.z) * side + t.y) * side + t.x) * CONE_VOXEL;
}

vec3 cone_axis(int d) {
    float s = (d % 2 == 0) ? 1.0 : -1.0;
    int a = d / 2;
    return a == 0 ? vec3(s, 0.0, 0.0) : (a == 1 ? vec3(0.0, s, 0.0) : vec3(0.0, 0.0, s));
}

vec3 cone_mean_point(uint word, ivec3 cell, float size) {
    uvec3 q = uvec3(word, word >> 10u, word >> 20u) & uvec3(1023u);
    return (vec3(cell) + vec3(q) * CONE_SEAT_STEP - CONE_HALF) * size;
}

// The horizon of the cone being marched: the point on its probe's own
// surface it starts from and that surface's way (cone_trace.comp sets them
// for a cone that leaves the surface; `on` false: no horizon). A coarse
// voxel is read by the area that faces the cone, wherever in the voxel that
// area is: on a pleated curtain or a thin two-sided wall the probe's own
// voxels hold area that faces its outward cones (pleat sides, the back
// face), and past the 12.5 cm clip volume, where no crossing test tells in
// front from behind, those cones closed on the cloth they started from and
// the curtain was black from 8 m off (Anthony, 25 Nov 2026; cone_pick showed
// seated probes whose own cones passed 2% to 15% on, against 50%). A voxel
// whose surface (its mean point) is not in front of the horizon, and is
// within CONE_HORIZON_NEAR voxels of it, cannot cover a cone that starts on
// it and leaves: the surface the cone starts from, not something far off
// that a grazing cone does reach. The same holds for the thin rays of the
// sun march and of what passes between a reader and a probe.
const float CONE_HORIZON_NEAR = 2.0;
bool cone_horizon_on = false;
vec3 cone_horizon_at = vec3(0.0);
vec3 cone_horizon_n = vec3(0.0);
float cone_reads = 0.0;

const float CONE_HORIZON_EPS = 0.01;
// No seat means no face area, even in an apron. Skip the face reads
// before testing the horizon. Lamp coverage is sampled separately.
bool cone_past_horizon(uint t, ivec3 cell, float size) {
    uint word = ccoarse.cw[t + CONE_VOXEL_SEAT];
    if ((word & 0x80000000u) == 0u) {
        return false;
    }
    if (!cone_horizon_on) {
        return true;
    }
    vec3 mean = cone_mean_point(word, cell, size);
    vec3 away = mean - cone_horizon_at;
    return dot(away, cone_horizon_n) > CONE_HORIZON_EPS * size || dot(away, away) > CONE_HORIZON_NEAR * CONE_HORIZON_NEAR * size * size;
}

// A coarse face whose area fills this share of its voxel blocks a thin ray
// fully; less, in proportion. A face's area is an estimate, and a solid roof
// read 0.94 of a 25 cm voxel: 4% of the sun came through it, and the shade
// under the hall's roof showed bands of sun 8 m and more from the eye.
const float CONE_COARSE_SOLID = 0.75;
const float CONE_BACK_SIDES = 2.0;
// Set by cone_coarse: a back that faces the cone lies in the voxels about
// the point, on either side of it. The march walks such a step finely: a
// back before the step's middle gives the point no cover, and the step was
// passed whole, floor and all.
bool cone_back_near = false;

// Whether the field holds no surface in the voxel of whole level `level`
// (CONE_WHOLE_FINEST or coarser) that holds `at`, nor in the 26 beside it:
// the voxel has no brick, or its occupancy (a surface in it or beside it,
// cone_field.rs) is clear. A point is filed at every level within 6.25 cm of
// where it is, so no finer level holds a surface in that voxel either.
bool cone_clear(int level, vec3 at) {
    ivec3 cell = ivec3(floor(at / cone_size(level)));
    uint slot = cone_entry(level, cell);
    if (slot == CONE_NO_BRICK) {
        return true;
    }
    return (ccoarse.cw[cone_coarse_voxel(slot, (cell & ivec3(CONE_BRICK - 1)) + ivec3(1)) + 14u] & 1u) == 0u;
}
#ifndef GENOS_GLASS
bool cone_check_walls = false;
bool cone_face_hidden(uint t, ivec3 cell, float size, int face);
#endif

void cone_surface(int level, vec3 at, vec3 dir, bool use_light, out float cover, out vec3 light) {
    cone_back_near = false;
    cover = 0.0;
    light = vec3(0.0);
    float size = cone_size(level);
    ivec3 home = ivec3(floor(at / size));
    vec3 g = at / size - CONE_HALF;
    ivec3 base = ivec3(floor(g));
    vec3 f = g - vec3(base);
    float cross_section = size * size;
    uint slot = cone_entry(level, home);
    if (slot == CONE_NO_BRICK) {
        return;
    }
    ivec3 origin = (home >> 3) * CONE_BRICK;
    // Match cone_field/packed.rs. The three faces on the incoming
    // side include back blockers. Ignore the other side and empty cells.
    uint faces = (dir.x > 0.0 ? 4u : 2u) | (dir.y > 0.0 ? 16u : 8u) | (dir.z > 0.0 ? 64u : 32u);
    float facing = 0.0;
    vec3 sent = vec3(0.0);
    for (int k = 0; k < 8; k++) {
        ivec3 o = ivec3(k & 1, (k >> 1) & 1, (k >> 2) & 1);
        vec3 wv = mix(vec3(1.0) - f, f, vec3(o));
        float wt = wv.x * wv.y * wv.z;
        if (wt <= 0.0) {
            continue;
        }
        uint t = cone_coarse_voxel(slot, base + o - origin + ivec3(1));
        cone_reads += 1.0;
        if ((ccoarse.cw[t + 14u] & faces) == 0u) continue;
        if (!cone_past_horizon(t, base + o, size)) {
            continue;
        }
        for (int ax = 0; ax < 3; ax++) {
            int d = 2 * ax + (dir[ax] > 0.0 ? 1 : 0);
            float toward = abs(dir[ax]);
            if (toward <= 0.0) {
                continue;
            }
            vec2 ba = unpackHalf2x16(ccoarse.cw[t + uint(2 * d + 1)]);
            if (ba.y == 0.0) {
                continue;
            }
            if (ba.y < 0.0) {
                // A surface's back (cone_field.rs written_area) covers a
                // cone that comes at it from behind and sends no light. Only
                // from behind: this read has no crossing, and a cone that
                // leaves the surface's front goes the same way through the
                // same voxel.
                cone_back_near = true;
                vec2 pair = unpackHalf2x16(ccoarse.cw[t + CONE_VOXEL_PLANES + uint(ax)]);
                float plane = (float((base + o)[ax]) + ((d & 1) == 0 ? pair.x : pair.y)) * size;
                if ((at[ax] - plane) * cone_axis(d)[ax] > 0.0) {
                    // Twice over: a surface is counted by the points on
                    // both sides of it (their weights add to one crossing),
                    // a back by those behind it alone. Counted once, a floor
                    // covered half of each cone that came up through it.
                    facing += CONE_BACK_SIDES * wt * -ba.y * toward;
                }
                continue;
            }
            facing += wt * ba.y * toward;
            if (!use_light) {
                continue;
            }
#ifndef GENOS_GLASS
            if (cone_check_walls && cone_face_hidden(t, base + o, size, d)) {
                continue;
            }
#endif
            vec3 colour = vec3(unpackHalf2x16(ccoarse.cw[t + uint(2 * d)]), ba.x);
            sent += wt * colour * toward;
        }
    }
    if (facing > 0.0) {
        cover = min(facing / cross_section, 1.0);
        light = sent / facing;
    }
}
