// The lens of a weapon optic: a screen-space lens in the display pass
// (docs/systems/scopes.md, ADR 0052, scope.rs lens_words). The world is
// rendered once at 1x. Each lens pixel traces the eye's ray through a simple
// model of the optic and reads the 1x frame (colour and depth) in the
// refracted direction. There is no second view and no lens image: the lens
// history is a storage buffer (binding 21), two halves, one per frame parity.
//
// Apparent direction q: the pixel's tangent under the 1x projection, from the
// optic's axis (the camera's forward). The true direction is q / M, then the
// reticle's parallax for the eye's offset and the depth.
//   s0: base tangent, aspect, magnification, the frame's camera tangent
//   s1: reticle centre (tangent), reticle size (tangent), flags
//   s2: halves (lens centre, lens half size, field stop and distortion, eye x y m)
//   s3: halves (eye past the eye relief and exit pupil radius m, fringe and
//       parallax-free distance m, reticle rgb, tint r)
//   s4: halves (tint g b, coating and history cap, jitter px, history or native shift px)
// Flags: bits 0-1 mode (1 magnified, 2 reflex), 2-3 reticle shape, 4 etched,
// 5 high, 6 temporal, 7 history valid, 8 parity, 9 parallax, 10 jittered,
// 11 steady, 12 native raster, 16-23 periphery, 24-31 dirt (0..255).
#ifndef SCOPE_LENS_GLSL
#define SCOPE_LENS_GLSL

layout(std430, set = 0, binding = 21) buffer ScopeHistory {
    uvec2 cells[];
} scope_hist;

const float SCOPE_SOFT_PX = 1.0;
const float SCOPE_WORLD_FROM = 1.5;
const float SCOPE_BLUR_PX = 6.0;
const float SCOPE_RING_DARK = 0.02;
const float SCOPE_RIM = 0.008;
const float SCOPE_EDGE_FALL = 0.15;
const float SCOPE_LINE = 0.11;
// The lit reticle's light over the exposed image (display-referred, before the curve).
const float SCOPE_RETICLE_GAIN = 1.5;
// The thinnest reticle line, in pixels.
const float SCOPE_MIN_LINE_PX = 1.5;
const float SCOPE_HALF = 0.5;
const float SCOPE_TWO = 2.0;
const float SCOPE_THREE = 3.0;
// Guards against a zero divisor.
const float SCOPE_TINY = 1.0e-6;
const float SCOPE_TINIER = 1.0e-12;
const float SCOPE_FAR = 1.0e9;
// The dot's glow: its strength and its fall in pixels.
const float SCOPE_GLOW = 0.35;
const float SCOPE_GLOW_PX = 1.5;
// The chevron, in reticle sizes: the arm's drop, the stem's top and foot, the
// stadia's first drop, spacing, half width, shrink per stadia, and the thin line.
const float SCOPE_ARM_DROP = 0.55;
const float SCOPE_STEM_TOP = 0.9;
const float SCOPE_STEM_FOOT = 3.0;
const float SCOPE_STADIA_TOP = 1.5;
const float SCOPE_STADIA_STEP = 0.6;
const float SCOPE_STADIA_HALF = 0.35;
const float SCOPE_STADIA_SHRINK = 0.25;
const float SCOPE_THIN = 0.35;
const float SCOPE_THIN_MIN_PX = 0.75;
// The holographic ring: the dot is 1/68 and the line 1/90 of the 68 MOA ring.
const float SCOPE_RING_DOT = 68.0;
const float SCOPE_RING_LINE = 90.0;
// Blur taps outside the eyepiece (the pixel and four neighbours), and the dimming.
const float SCOPE_BLUR_TAPS = 5.0;
const float SCOPE_PERIPHERY_DIM = 0.7;
// The colour fringe's spread at the field stop, and the etched line's darkness.
const float SCOPE_FRINGE = 0.004;
const float SCOPE_ETCH_DARK = 0.92;
// Radius of the eye's own pupil (metres): it softens the exit pupil's edge.
const float SCOPE_EYE_PUPIL = 0.002;
// Catmull-Rom's tension.
const float SCOPE_CR = 0.5;
// The history: a jittered sample's Gaussian width in lens pixels, the weight
// at which the history replaces the bicubic sample, and the 8-bit fractions.
const float SCOPE_SIGMA_LENS_PX = 0.3;
const float SCOPE_SHOW_WEIGHT = 0.5;
const float SCOPE_BYTE = 255.0;
// A sample outside the frame fades out over this many pixels.
const float SCOPE_EDGE_FADE_PX = 8.0;
// The glass: dirt pattern scales, its threshold, haze and dimming; the
// coating's reflection colour, gain, and where it starts (lens radius).
const float SCOPE_DIRT_COARSE = 5.0;
const float SCOPE_DIRT_FINE = 13.0;
const float SCOPE_DIRT_MIX = 0.35;
const float SCOPE_DIRT_FROM = 0.55;
const float SCOPE_DIRT_TO = 0.85;
const float SCOPE_DIRT_HAZE = 0.06;
const float SCOPE_DIRT_DIM = 0.12;
const vec3 SCOPE_COAT_FACE = vec3(0.16, 0.48, 0.52);
const vec3 SCOPE_COAT_RIM = vec3(0.41, 0.27, 0.68);
const vec3 SCOPE_LUMA = vec3(0.2126, 0.7152, 0.0722);
const vec2 SCOPE_HASH_K = vec2(127.1, 311.7);
const float SCOPE_HASH_SCALE = 43758.5453;

const uint SCOPE_MODE_MAGNIFIED = 1u;
const uint SCOPE_MODE_REFLEX = 2u;
const uint SCOPE_SHAPE_HORSESHOE = 0u;
const uint SCOPE_SHAPE_DOT = 1u;
const uint SCOPE_SHAPE_CHEVRON = 2u;
const uint SCOPE_F_ETCHED = 16u;
const uint SCOPE_F_HIGH = 32u;
const uint SCOPE_F_TEMPORAL = 64u;
const uint SCOPE_F_VALID = 128u;
const uint SCOPE_F_PARITY = 256u;
const uint SCOPE_F_PARALLAX = 512u;
const uint SCOPE_F_JITTERED = 1024u;
const uint SCOPE_F_NATIVE = 4096u;
const uint SCOPE_F_STEADY = 2048u;
// How far a steady view's history moves toward the samples' range in one
// frame. A line thinner than a 1x pixel is missed by some jittered frames;
// a full clamp then wipes it out of the history.
const float SCOPE_STEADY_CLAMP = 0.1;

struct ScopeLens {
    uint mode;
    uint shape;
    uint flags;
    float base_tan;
    float aspect;
    float mag;
    float camera_tan;
    vec2 reticle;
    float size;
    vec2 centre;
    vec2 half_size;
    float field;
    float distortion;
    vec2 eye;
    float dz;
    float exit_r;
    float fringe;
    float parallax_free;
    vec3 reticle_rgb;
    vec3 tint;
    float coating;
    float keep;
    vec2 jitter;
    vec2 shift;
    float periphery;
    float dirt;
};

ScopeLens scope_lens_read(uvec4 s0, uvec4 s1, uvec4 s2, uvec4 s3, uvec4 s4) {
    ScopeLens l;
    l.base_tan = uintBitsToFloat(s0.x);
    l.aspect = uintBitsToFloat(s0.y);
    l.mag = uintBitsToFloat(s0.z);
    l.camera_tan = uintBitsToFloat(s0.w);
    l.reticle = uintBitsToFloat(s1.xy);
    l.size = uintBitsToFloat(s1.z);
    l.flags = s1.w;
    l.mode = l.flags & 3u;
    l.shape = (l.flags >> 2u) & 3u;
    l.periphery = float((l.flags >> 16u) & 255u) / SCOPE_BYTE;
    l.dirt = float(l.flags >> 24u) / SCOPE_BYTE;
    l.centre = unpackHalf2x16(s2.x);
    l.half_size = unpackHalf2x16(s2.y);
    vec2 a = unpackHalf2x16(s2.z);
    l.field = a.x;
    l.distortion = a.y;
    l.eye = unpackHalf2x16(s2.w);
    vec2 b = unpackHalf2x16(s3.x);
    l.dz = b.x;
    l.exit_r = b.y;
    vec2 c = unpackHalf2x16(s3.y);
    l.fringe = c.x;
    l.parallax_free = c.y;
    vec2 d = unpackHalf2x16(s3.z);
    vec2 e = unpackHalf2x16(s3.w);
    l.reticle_rgb = vec3(d, e.x);
    vec2 f = unpackHalf2x16(s4.x);
    l.tint = vec3(e.y, f);
    vec2 g = unpackHalf2x16(s4.y);
    l.coating = g.x;
    l.keep = g.y;
    l.jitter = unpackHalf2x16(s4.z);
    l.shift = unpackHalf2x16(s4.w);
    return l;
}

bool scope_on(ScopeLens l, uint flag) {
    return (l.flags & flag) != 0u;
}

// Tangent of one pixel's height under the 1x projection.
float scope_px(ScopeLens l, uvec2 dims) {
    return SCOPE_TWO * l.base_tan / float(dims.y);
}

vec2 scope_apparent(ScopeLens l, vec2 pixel, uvec2 dims) {
    vec2 ndc = vec2(pixel.x / float(dims.x) * SCOPE_TWO - 1.0, 1.0 - pixel.y / float(dims.y) * SCOPE_TWO);
    return vec2(ndc.x * l.base_tan * l.aspect, ndc.y * l.base_tan);
}

// The pixel (continuous, un-jittered) where the frame holds true direction t.
vec2 scope_pixel_of(ScopeLens l, vec2 t, uvec2 dims) {
    vec2 ndc = t / (l.camera_tan * vec2(l.aspect, 1.0));
    return vec2((ndc.x + 1.0) * SCOPE_HALF * float(dims.x), (1.0 - ndc.y) * SCOPE_HALF * float(dims.y));
}

vec4 scope_fetch4(ivec2 p, uvec2 dims) {
    p = clamp(p, ivec2(0), ivec2(dims) - 1);
    return scene_load(uint(p.y) * dims.x + uint(p.x));
}

vec3 scope_fetch(ivec2 p, uvec2 dims) {
    return scope_fetch4(p, dims).rgb;
}

// The jittered frame's pixel that holds un-jittered position `at`.
ivec2 scope_nearest(ScopeLens l, vec2 at) {
    return ivec2(floor(at + l.jitter));
}

vec3 scope_bilinear(ScopeLens l, vec2 at, uvec2 dims) {
    vec2 t = at + l.jitter - SCOPE_HALF;
    ivec2 i = ivec2(floor(t));
    vec2 f = t - vec2(i);
    vec3 a = mix(scope_fetch(i, dims), scope_fetch(i + ivec2(1, 0), dims), f.x);
    vec3 b = mix(scope_fetch(i + ivec2(0, 1), dims), scope_fetch(i + ivec2(1, 1), dims), f.x);
    return mix(a, b, f.y);
}

vec4 scope_cr_weights(float f) {
    float f2 = f * f;
    float f3 = f2 * f;
    return SCOPE_CR * vec4(
        -f3 + SCOPE_TWO * f2 - f,
        SCOPE_THREE * f3 - (SCOPE_TWO + SCOPE_THREE) * f2 + SCOPE_TWO,
        -SCOPE_THREE * f3 + (SCOPE_TWO + SCOPE_TWO) * f2 + f,
        f3 - f2);
}

// Catmull-Rom over 4 x 4 pixels of the jittered frame at un-jittered `at`,
// clamped to its four nearest pixels so a bright edge does not ring.
vec3 scope_cubic(ScopeLens l, vec2 at, uvec2 dims) {
    vec2 t = at + l.jitter - SCOPE_HALF;
    ivec2 i = ivec2(floor(t));
    vec2 f = t - vec2(i);
    vec4 wx = scope_cr_weights(f.x);
    vec4 wy = scope_cr_weights(f.y);
    vec3 sum = vec3(0.0);
    vec3 lo = vec3(SCOPE_FAR);
    vec3 hi = vec3(-SCOPE_FAR);
    for (int y = 0; y < 4; y++) {
        vec3 row = vec3(0.0);
        for (int x = 0; x < 4; x++) {
            vec3 v = scope_fetch(i + ivec2(x - 1, y - 1), dims);
            row += wx[x] * v;
            if ((x == 1 || x == 2) && (y == 1 || y == 2)) {
                lo = min(lo, v);
                hi = max(hi, v);
            }
        }
        sum += wy[y] * row;
    }
    return clamp(sum, lo, hi);
}

vec4 scope_hist_load(uint cell) {
    uvec2 w = scope_hist.cells[cell];
    return vec4(unpackHalf2x16(w.x), unpackHalf2x16(w.y));
}

// The lens history at lens pixel `p`: this frame's jittered samples near the
// source point `at`, each weighted by its distance (a Gaussian half a lens
// pixel wide), added to the last frame's history (moved by the camera's turn,
// clamped to the samples' range). Shown over the bicubic `fallback` as its
// weight grows.
vec3 scope_accumulate(ScopeLens l, uvec2 p, uvec2 dims, vec2 at, vec3 fallback) {
    vec2 t = at + l.jitter;
    ivec2 c = ivec2(floor(t));
    float sigma = SCOPE_SIGMA_LENS_PX / max(l.mag, 1.0);
    float k = SCOPE_HALF / (sigma * sigma);
    vec3 sum = vec3(0.0);
    float wsum = 0.0;
    vec3 lo = vec3(SCOPE_FAR);
    vec3 hi = vec3(-SCOPE_FAR);
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            ivec2 i = c + ivec2(x, y);
            vec3 v = scope_fetch(i, dims);
            vec2 d = vec2(i) + SCOPE_HALF - t;
            float w = exp(-dot(d, d) * k);
            sum += w * v;
            wsum += w;
            lo = min(lo, v);
            hi = max(hi, v);
        }
    }
    uint pixels = dims.x * dims.y;
    bool odd = scope_on(l, SCOPE_F_PARITY);
    uint write_at = (odd ? pixels : 0u) + p.y * dims.x + p.x;
    uint read_base = odd ? 0u : pixels;
    vec4 h = vec4(0.0);
    if (scope_on(l, SCOPE_F_VALID)) {
        vec2 from = vec2(p) + l.shift;
        ivec2 b = ivec2(floor(from));
        vec2 f = from - vec2(b);
        float hw = 0.0;
        for (int y = 0; y < 2; y++) {
            for (int x = 0; x < 2; x++) {
                ivec2 q = b + ivec2(x, y);
                if (q.x < 0 || q.y < 0 || q.x >= int(dims.x) || q.y >= int(dims.y)) {
                    continue;
                }
                float w = (x == 0 ? 1.0 - f.x : f.x) * (y == 0 ? 1.0 - f.y : f.y);
                h += w * scope_hist_load(read_base + uint(q.y) * dims.x + uint(q.x));
                hw += w;
            }
        }
        h = hw > 0.0 ? h / hw : vec4(0.0);
    }
    vec3 past = mix(h.rgb, clamp(h.rgb, lo, hi), scope_on(l, SCOPE_F_STEADY) ? SCOPE_STEADY_CLAMP : 1.0);
    float kept = min(h.a, l.keep);
    float total = kept + wsum;
    vec3 acc = total > SCOPE_TINY ? (past * kept + sum) / total : fallback;
    scope_hist.cells[write_at] = uvec2(packHalf2x16(finite_half2(acc.rg)), packHalf2x16(finite_half2(vec2(acc.b, total))));
    return mix(fallback, acc, clamp(total / SCOPE_SHOW_WEIGHT, 0.0, 1.0));
}

float scope_segment(vec2 p, vec2 a, vec2 b) {
    vec2 pa = p - a;
    vec2 ba = b - a;
    float h = clamp(dot(pa, ba) / max(dot(ba, ba), SCOPE_TINIER), 0.0, 1.0);
    return length(pa - ba * h);
}

const float SCOPE_ARC_WIDTH = 0.039;
const float SCOPE_ARC_MIN_PX = 0.64;
const float SCOPE_ARC_CUTOFF = 0.29;
const float SCOPE_TIP_EXTENT = 0.12;
const float SCOPE_TIP_WIDTH = 0.022;
const float SCOPE_TIP_MIN_PX = 0.52;
const float SCOPE_HAIR_WIDTH = 0.009;
const float SCOPE_HAIR_MIN_PX = 0.58;
const float SCOPE_HAIR_START = 0.69;
const float SCOPE_TICK_SPACING = 0.2;
const float SCOPE_TICK_LENGTH = 0.06;
const float SCOPE_TICK_CLEAR_PX = 5.0;
const float SCOPE_TICK_FIRST = 4.0;
const float SCOPE_TICK_LAST = 15.0;
const float SCOPE_MARK_GLOW = 0.11;
const float SCOPE_GHOST_RANGE = 4.0;
const float SCOPE_GHOST_MARGIN_PX = 16.0;
const float SCOPE_GHOST_X_PX = 1.7;
const float SCOPE_GHOST_Y_PX = 3.3;
const float SCOPE_GHOST_TILT = 0.13;
const float SCOPE_GHOST_SCALE = 1.09;
const float SCOPE_GHOST_GAIN = 0.085;
const float SCOPE_GHOST_DECAY = 1.2;
const float SCOPE_REFLECTION_CLEAR = 1.2;
const float SCOPE_INCIDENCE_CURVE = 0.51;
const float SCOPE_RIM_START = 0.35;
const float SCOPE_FILM_BASE = 0.012;
const float SCOPE_FILM_RIM = 0.15;
const float SCOPE_FILM_TILT = 0.16;
const float SCOPE_FROST_START = 0.25;
const float SCOPE_FROST_WEIGHT = 0.92;
const float SCOPE_SKY_OFFSET = 0.74;
const float SCOPE_HORIZON_OFFSET = 0.32;
const float SCOPE_GROUND_OFFSET = -0.38;
const float SCOPE_CURVE_TILT = 0.18;
const float SCOPE_GRAZE_GAIN = 0.42;
const float SCOPE_ARC_SCALE = 0.64;
const float SCOPE_ARC_CURVE = 0.25;
const float SCOPE_OUTER_TILT = 0.28;
const float SCOPE_INNER_SCALE = 0.58;
const float SCOPE_INNER_TILT = 0.4;
const float SCOPE_INNER_MIX = 0.25;
const float SCOPE_SPOT_X = 0.15;
const float SCOPE_SPOT_Y = 0.62;
const float SCOPE_SPOT_TILT = 0.31;
const float SCOPE_SPOT_RADIUS_SQ = 0.025;
const float SCOPE_TOP_X = 0.15;
const float SCOPE_TOP_Y = 0.67;
const float SCOPE_TOP_TILT = 0.15;
const float SCOPE_SPOT_WIDTH_SCALE = 16.0;
const float SCOPE_SPOT_HEIGHT_SCALE = 24.0;
const float SCOPE_FRINGE_RED = 0.37;
const float SCOPE_FRINGE_GREEN = 0.11;
const float SCOPE_FRINGE_BLUE = 0.33;
const float SCOPE_SPOT_KNEE = 0.45;
const float SCOPE_SHINE_COMPRESSION = 0.22;
const float SCOPE_EDGE_DIM = 0.67;
const float SCOPE_EDGE_START = 0.72;

// Signed distance to the nearest mark, in pixels.
float scope_mark(ScopeLens l, vec2 p, float px) {
    float s = l.size;
    float line = max(s * SCOPE_LINE, SCOPE_MIN_LINE_PX * px);
    float d = SCOPE_FAR;
    if (l.shape == SCOPE_SHAPE_HORSESHOE) {
        // The horseshoe is open at the bottom to leave the drop marks clear.
        float arc = max(abs(length(p) - SCOPE_HALF * s) - max(SCOPE_ARC_WIDTH * s, SCOPE_ARC_MIN_PX * px), -p.y - SCOPE_ARC_CUTOFF * s);
        vec2 folded = vec2(abs(p.x), p.y);
        float tip = scope_segment(folded, vec2(0.0), vec2(SCOPE_TIP_EXTENT, -SCOPE_TIP_EXTENT) * s) - max(SCOPE_TIP_WIDTH * s, SCOPE_TIP_MIN_PX * px);
        return min(arc, tip) / px;
    } else if (l.shape == SCOPE_SHAPE_DOT) {
        // A lit dot reads at least three pixels across, with a faint glow.
        float r = max(SCOPE_HALF * s, SCOPE_MIN_LINE_PX * px);
        return (length(p) - r) / px;
    } else if (l.shape == SCOPE_SHAPE_CHEVRON) {
        // Inverted V: the tip is the aim point, the arms run down and out.
        vec2 left = vec2(-SCOPE_HALF * s, -SCOPE_ARM_DROP * s);
        vec2 right = vec2(SCOPE_HALF * s, -SCOPE_ARM_DROP * s);
        d = min(scope_segment(p, vec2(0.0), left), scope_segment(p, vec2(0.0), right)) - SCOPE_HALF * line;
        // The bullet-drop stem and its stadia, thinner.
        float thin = max(SCOPE_THIN * line, px * SCOPE_THIN_MIN_PX);
        d = min(d, scope_segment(p, vec2(0.0, -SCOPE_STEM_TOP * s), vec2(0.0, -SCOPE_STEM_FOOT * s)) - SCOPE_HALF * thin);
        for (int i = 0; i < 3; i++) {
            float y = -SCOPE_STADIA_TOP * s - SCOPE_STADIA_STEP * s * float(i);
            float w = SCOPE_STADIA_HALF * s * (1.0 - SCOPE_STADIA_SHRINK * float(i));
            d = min(d, scope_segment(p, vec2(-w, y), vec2(w, y)) - SCOPE_HALF * thin);
        }
    } else {
        float dot_r = max(s / SCOPE_RING_DOT, px);
        float ring = abs(length(p) - SCOPE_HALF * s) - max(s / SCOPE_RING_LINE, SCOPE_HALF * px);
        d = min(length(p) - dot_r, ring);
    }
    return d / px;
}

// The etched crosshair receives no illumination. Keep the hairline legible
// at low power and resolve the fine graduations only once they separate.
float scope_crosshair(vec2 p, float s, float px) {
    vec2 a = abs(p);
    float along = max(a.x, a.y);
    float across = min(a.x, a.y);
    float width = max(SCOPE_HAIR_WIDTH * s, SCOPE_HAIR_MIN_PX * px);
    float hair = max(across - width, SCOPE_HAIR_START * s - along);
    float spacing = SCOPE_TICK_SPACING * s;
    float index = round(along / max(spacing, SCOPE_TINY));
    float major = 1.0 - mod(index, SCOPE_TWO);
    float tick = max(abs(along - index * spacing) - width, across - (SCOPE_TICK_LENGTH + major * SCOPE_TICK_LENGTH) * s);
    float marks = smoothstep(SCOPE_TWO, SCOPE_TICK_CLEAR_PX, spacing / px) * step(SCOPE_TICK_FIRST, index) * step(index, SCOPE_TICK_LAST);
    return max(clamp(SCOPE_HALF - hair / px, 0.0, 1.0), marks * clamp(SCOPE_HALF - tick / px, 0.0, 1.0));
}

float scope_reticle(ScopeLens l, vec2 p, float px, vec2 tilt, out float ink) {
    float d = scope_mark(l, p, px);
    ink = clamp(SCOPE_HALF - d, 0.0, 1.0);
    float gain = l.shape == SCOPE_SHAPE_DOT ? SCOPE_GLOW : SCOPE_MARK_GLOW;
    float halo = gain * exp(-max(d, 0.0) / SCOPE_GLOW_PX);
    float ghost = 0.0;
    if (l.coating > 0.0 && scope_on(l, SCOPE_F_HIGH) && length(p) < SCOPE_GHOST_RANGE * l.size + SCOPE_GHOST_MARGIN_PX * px) {
        vec2 offset = px * vec2(SCOPE_GHOST_X_PX, SCOPE_GHOST_Y_PX) - SCOPE_GHOST_TILT * tilt * l.half_size;
        float reflected = scope_mark(l, (p - offset) * SCOPE_GHOST_SCALE, px);
        ghost = SCOPE_GHOST_GAIN * l.coating * exp(-max(reflected, 0.0) / SCOPE_GHOST_DECAY);
    }
    return max(ink, halo) + ghost;
}

// Light through the exit pupil: the overlap of the eye's pupil with the
// optic's exit pupil where the ray at q crosses its plane.
float scope_pupil(ScopeLens l, vec2 q) {
    if (!(l.exit_r > 0.0)) {
        return 1.0;
    }
    vec2 at = l.eye + l.dz * q;
    float gap = length(at);
    return clamp((l.exit_r + SCOPE_EYE_PUPIL - gap) / (SCOPE_TWO * SCOPE_EYE_PUPIL), 0.0, 1.0);
}

float scope_hash(vec2 c) {
    return fract(sin(dot(c, SCOPE_HASH_K)) * SCOPE_HASH_SCALE);
}

float scope_noise(vec2 x) {
    vec2 i = floor(x);
    vec2 f = x - i;
    f = f * f * (SCOPE_THREE - SCOPE_TWO * f);
    float a = mix(scope_hash(i), scope_hash(i + vec2(1.0, 0.0)), f.x);
    float b = mix(scope_hash(i + vec2(0.0, 1.0)), scope_hash(i + vec2(1.0, 1.0)), f.x);
    return mix(a, b, f.y);
}

// An inverted image reflected between two elements. Suppress the nearby
// housing and fade the source out at the border instead of smearing it.
vec3 scope_reflection(ScopeLens l, vec2 t, uvec2 dims) {
    vec2 source = (t - l.centre) / max(l.half_size, vec2(SCOPE_TINY));
    float clear = smoothstep(1.0, SCOPE_REFLECTION_CLEAR, length(source));
    if (clear <= 0.0) return vec3(0.0);
    vec2 at = scope_pixel_of(l, t, dims);
    vec2 border = min(at, vec2(dims) - at);
    float fade = smoothstep(0.0, SCOPE_EDGE_FADE_PX, min(border.x, border.y));
    vec4 sample4 = scope_fetch4(scope_nearest(l, at), dims);
    return sample4.rgb * (clear * fade * smoothstep(SCOPE_HALF, SCOPE_WORLD_FROM, sample4.a));
}

vec3 scope_glass(ScopeLens l, vec3 image, vec2 lens, vec2 tilt, uvec2 dims) {
    float lum = dot(image, SCOPE_LUMA);
    if (l.dirt > 0.0) {
        float n = mix(scope_noise(lens * SCOPE_DIRT_COARSE), scope_noise(lens * SCOPE_DIRT_FINE), SCOPE_DIRT_MIX);
        float m = smoothstep(SCOPE_DIRT_FROM, SCOPE_DIRT_TO, n) * l.dirt;
        image = image * (1.0 - SCOPE_DIRT_DIM * m) + SCOPE_DIRT_HAZE * m * lum;
    }
    if (l.coating <= 0.0) return image;
    float r2 = dot(lens, lens);
    float incidence = clamp(length(tilt + SCOPE_INCIDENCE_CURVE * lens), 0.0, 1.0);
    float rim = smoothstep(SCOPE_RIM_START, 1.0, r2);
    vec3 film = mix(SCOPE_COAT_FACE, SCOPE_COAT_RIM, incidence * incidence);
    float gain = l.coating * (SCOPE_FILM_BASE + SCOPE_FILM_RIM * rim + SCOPE_FILM_TILT * dot(tilt, tilt));
    vec2 centre = l.centre - tilt * l.half_size;
    vec2 arc = lens * (SCOPE_ARC_SCALE + SCOPE_ARC_CURVE * r2);
    vec3 reflected = scope_reflection(l, centre + l.base_tan * (SCOPE_OUTER_TILT * tilt - arc), dims);
    if (scope_on(l, SCOPE_F_HIGH)) {
        vec3 inner = scope_reflection(l, centre + l.base_tan * (arc * SCOPE_INNER_SCALE - SCOPE_INNER_TILT * tilt), dims);
        reflected = mix(reflected, inner, SCOPE_INNER_MIX);
        // A low reflection of overhead light splits at the coating.
        vec2 spot = lens - vec2(-SCOPE_SPOT_X, -SCOPE_SPOT_Y) + tilt * SCOPE_SPOT_TILT;
        if (dot(spot, spot) < SCOPE_SPOT_RADIUS_SQ) {
            vec3 top = scope_reflection(l, centre + l.base_tan * (vec2(SCOPE_TOP_X, SCOPE_TOP_Y) + tilt * SCOPE_TOP_TILT - spot), dims);
            vec2 local = spot * vec2(SCOPE_SPOT_WIDTH_SCALE, SCOPE_SPOT_HEIGHT_SCALE);
            vec3 chroma = vec3(-SCOPE_FRINGE_RED, -SCOPE_FRINGE_GREEN, SCOPE_FRINGE_BLUE) * l.fringe;
            vec3 fall = local.x + chroma;
            vec3 peak = exp(-fall * fall - local.y * local.y);
            float radiance = dot(top, SCOPE_LUMA);
            image += l.coating * radiance / (SCOPE_SPOT_KNEE + radiance) * peak;
        }
    }
    // At grazing angles a sharp screen reflection reproduces the weapon
    // and its silhouette inside its own eyepiece. Gather broad light from
    // either side of the weapon and bend the horizon across the coating.
    float grazing = smoothstep(SCOPE_FROST_START, 1.0, dot(tilt, tilt));
    if (grazing > 0.0 && l.mode == SCOPE_MODE_MAGNIFIED) {
        vec2 side = vec2(l.base_tan * l.aspect * SCOPE_SKY_OFFSET, 0.0);
        vec2 above = vec2(0.0, l.base_tan * SCOPE_SKY_OFFSET);
        vec2 below = vec2(0.0, l.base_tan * SCOPE_GROUND_OFFSET);
        float across = SCOPE_HALF - SCOPE_HALF * lens.x;
        vec3 sky = mix(scope_reflection(l, above - side, dims), scope_reflection(l, above + side, dims), across);
        vec3 ground = mix(scope_reflection(l, below - side, dims), scope_reflection(l, below + side, dims), across);
        float height = lens.y + SCOPE_HORIZON_OFFSET * lens.x * lens.x + SCOPE_CURVE_TILT * tilt.y;
        float horizon = smoothstep(-SCOPE_HORIZON_OFFSET, SCOPE_HORIZON_OFFSET, height);
        vec3 broad = mix(sky, ground, horizon) * (SCOPE_GRAZE_GAIN + rim);
        reflected = mix(reflected, broad, grazing * SCOPE_FROST_WEIGHT);
    }
    vec3 shine = reflected / (1.0 + SCOPE_SHINE_COMPRESSION * dot(reflected, SCOPE_LUMA));
    return image * (1.0 - gain * film) + gain * film * shine;
}

// The magnified image at apparent direction q: the true direction, the
// reticle's parallax from the depth, the frame's pixel there, and the fades
// for a point outside the frame or on the weapon.
vec3 scope_magnified(ScopeLens l, uvec2 p, uvec2 dims, vec2 ray, float r) {
    bool native_zoom = scope_on(l, SCOPE_F_NATIVE);
    vec2 origin = native_zoom ? l.reticle / l.mag + l.shift * scope_px(l, dims) : vec2(0.0);
    vec2 t = native_zoom ? ray + origin : (ray + l.reticle) / l.mag;
    float scale = native_zoom ? l.mag : 1.0;
    if (scope_on(l, SCOPE_F_PARALLAX) && l.parallax_free > 0.0) {
        // The eye's offset at the exit pupil is M times larger at the
        // objective; the target at depth D moves against the reticle (which
        // is sharp at the parallax-free distance P) by M e (1/P - 1/D). The
        // camera already sees from e, so the frame direction takes e (M - 1) / D.
        t -= scale * l.mag * l.eye / l.parallax_free;
        float depth = scope_fetch4(scope_nearest(l, scope_pixel_of(l, t, dims)), dims).a;
        if (depth > SCOPE_WORLD_FROM) {
            t += scale * l.eye * (l.mag - 1.0) / depth;
        }
    }
    vec2 at = scope_pixel_of(l, t, dims);
    vec2 over = max(-at, at - vec2(dims));
    float inside_frame = clamp(1.0 - max(over.x, over.y) / SCOPE_EDGE_FADE_PX, 0.0, 1.0);
    at = clamp(at, vec2(0.0), vec2(dims));
    vec3 c = scope_cubic(l, at, dims);
    if (scope_on(l, SCOPE_F_TEMPORAL)) {
        c = scope_accumulate(l, p, dims, at, c);
    }
    if (scope_on(l, SCOPE_F_HIGH) && l.fringe > 0.0) {
        // The red and blue images move apart by the fringe: add the move,
        // so the sharp image keeps its detail.
        float f = SCOPE_FRINGE * l.fringe * r * r;
        vec3 here = scope_bilinear(l, at, dims);
        c.r += scope_bilinear(l, scope_pixel_of(l, t + (t - origin) * f, dims), dims).r - here.r;
        c.b += scope_bilinear(l, scope_pixel_of(l, t - (t - origin) * f, dims), dims).b - here.b;
        c = max(c, vec3(0.0));
    }
    // The weapon in front of the eye is not in the optic's view: fade it.
    float near = scope_fetch4(scope_nearest(l, at), dims).a < SCOPE_WORLD_FROM ? 1.0 : 0.0;
    return c * inside_frame * mix(1.0, SCOPE_RING_DARK, near);
}

// The lens over `scene` at `pixel`. `post` receives the reticle's light,
// added after the exposure so its brightness does not follow the meter.
vec3 scope_apply(ScopeLens l, uvec2 p, uvec2 dims, vec3 scene, float dist, out vec3 post, out float transmission) {
    post = vec3(0.0);
    transmission = 1.0;
    if (l.mode == 0u) {
        return scene;
    }
    // The frame was jittered for the lens history: show the rest at its place.
    vec3 base = scope_on(l, SCOPE_F_JITTERED) ? scope_cubic(l, vec2(p) + SCOPE_HALF, dims) : scene;
    float px = scope_px(l, dims);
    vec2 q = scope_apparent(l, vec2(p) + SCOPE_HALF, dims);
    vec2 from_lens = (q - l.centre) / max(l.half_size, vec2(SCOPE_TINY));
    float lens_r = length(from_lens);
    float soft = px / max(min(l.half_size.x, l.half_size.y), SCOPE_TINY) * SCOPE_SOFT_PX;
    float inside = clamp((1.0 - lens_r) / soft + SCOPE_HALF, 0.0, 1.0);
    vec3 outside = base;
    if (dist > SCOPE_WORLD_FROM && l.periphery > 0.0) {
        if (scope_on(l, SCOPE_F_HIGH)) {
            vec3 sum = base;
            for (int i = 0; i < 4; i++) {
                vec2 o = vec2(i == 0 ? 1.0 : (i == 1 ? -1.0 : 0.0), i == 2 ? 1.0 : (i == 3 ? -1.0 : 0.0));
                sum += scope_fetch(ivec2(p) + ivec2(o * SCOPE_BLUR_PX), dims);
            }
            outside = mix(base, sum / SCOPE_BLUR_TAPS, l.periphery);
        }
        outside *= 1.0 - SCOPE_PERIPHERY_DIM * l.periphery;
    }
    if (inside <= 0.0) {
        return outside;
    }
    vec3 image;
    vec2 axis = l.reticle / l.mag;
    vec2 tilt = (l.centre - axis) / max(l.half_size, vec2(SCOPE_TINY));
    tilt /= max(1.0, length(tilt));
    float ink;
    float etched = scope_on(l, SCOPE_F_ETCHED) ? 1.0 : 0.0;
    if (l.mode == SCOPE_MODE_MAGNIFIED) {
        // The field stop is centred on the axis; light passes the exit pupil.
        vec2 local = q - axis;
        float field = l.field > 0.0 ? clamp((l.field - length(local)) / px + SCOPE_HALF, 0.0, 1.0) : 0.0;
        float z = length(l.eye) / max(length(l.centre), SCOPE_TINY);
        l.eye += axis * z;
        float pupil = scope_pupil(l, local);
        float through = field * pupil;
        transmission = mix(1.0, through, inside);
        vec3 rim = vec3(SCOPE_RIM);
        image = rim * (1.0 - field);
        if (through > 0.0) {
            // The field and its etched marks pass through the same curved glass.
            float r = length(local) / l.field;
            vec2 ray = local * (1.0 + l.distortion * r * r);
            ray += SCOPE_TWO * l.distortion * dot(local, tilt) * tilt;
            image = scope_magnified(l, p, dims, ray, r);
            float cover = scope_reticle(l, ray, px, tilt, ink);
            float edge = 1.0 - SCOPE_EDGE_FALL * r * r * r * r;
            if (l.shape == SCOPE_SHAPE_HORSESHOE) {
                ink = max(ink, scope_crosshair(ray, l.size, px));
                edge *= 1.0 - SCOPE_EDGE_DIM * smoothstep(SCOPE_EDGE_START, 1.0, r);
            }
            image *= l.tint * edge * (1.0 - etched * ink * SCOPE_ETCH_DARK);
            image = mix(rim, image * pupil, field);
            post = l.reticle_rgb * cover * through;
        }
        image = scope_glass(l, image, from_lens, tilt, dims);
    } else {
        // Reflex: 1x through the window, bent slightly at its edge; the dot
        // at its parallax-free point.
        if (l.distortion != 0.0) {
            vec2 w = l.centre + (q - l.centre) * (1.0 + l.distortion * lens_r * lens_r);
            image = scope_cubic(l, scope_pixel_of(l, w, dims), dims);
        } else {
            image = base;
        }
        image = scope_glass(l, image * l.tint, from_lens, tilt, dims);
        vec2 mark = q - l.reticle;
        mark += SCOPE_TWO * l.distortion * dot(mark, from_lens) * from_lens;
        post = l.reticle_rgb * scope_reticle(l, mark, px, tilt, ink);
    }
    post *= inside * SCOPE_RETICLE_GAIN;
    return mix(outside, image, inside);
}

#endif
