// The lens of a weapon optic, drawn on the scene-referred image in the display
// pass (docs/systems/scopes.md, scope.rs lens_words). One camera rendered the
// frame; a magnified optic zoomed that camera, so a lens pixel reads the pixel
// under it (residual 1). There is no second view and no lens texture.
//
// Apparent direction q: the pixel's tangent under the 1x projection, from the
// optic's axis (the camera's forward). The world direction is q / M.
//   s0: mode (0 none, 1 magnified, 2 reflex), residual zoom, base tangent, aspect
//   s1: lens centre (tangent), lens half size (tangent, x and y)
//   s2: reticle centre (tangent), reticle size (tangent), shape (+16 etched)
//   s3: halves (reticle rgb x2, periphery, tint rgb, fringe)
//   s4: halves (eye offset x y m, eye past the eye relief m, exit pupil radius m,
//       eye pupil radius m, distortion, field stop tangent, high quality)
#ifndef SCOPE_LENS_GLSL
#define SCOPE_LENS_GLSL

const float SCOPE_SOFT_PX = 1.0;
const float SCOPE_WORLD_FROM = 1.5;
const float SCOPE_BLUR_PX = 6.0;
const float SCOPE_RING_DARK = 0.02;
const float SCOPE_EDGE_FALL = 0.15;
const float SCOPE_LINE = 0.11;
// The lit reticle's light over the exposed image (display-referred, before the curve).
const float SCOPE_RETICLE_GAIN = 1.5;
// The thinnest reticle line, in pixels.
const float SCOPE_MIN_LINE_PX = 1.5;

// Half; a pixel's centre; the half-pixel edge of a one-pixel coverage ramp.
const float SCOPE_HALF = 0.5;
const float SCOPE_TWO = 2.0;
// Codes in s0.x and s2.w (scope.rs): the mode, and the reticle shape (+16 etched).
const float SCOPE_MODE_MAGNIFIED_BELOW = 1.5;
const float SCOPE_SHAPE_DOT_BELOW = 1.5;
const float SCOPE_SHAPE_CHEVRON_BELOW = 2.5;
const float SCOPE_ETCHED = 16.0;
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

struct ScopeLens {
    float mode;
    float residual;
    float base_tan;
    float aspect;
    vec2 centre;
    vec2 half_size;
    vec2 reticle;
    float size;
    float shape;
    vec3 reticle_rgb;
    float periphery;
    vec3 tint;
    float fringe;
    vec2 eye;
    float dz;
    float exit_r;
    float eye_r;
    float distortion;
    float field;
    bool high;
};

ScopeLens scope_lens_read(vec4 s0, vec4 s1, vec4 s2, uvec4 s3, uvec4 s4) {
    ScopeLens l;
    l.mode = s0.x;
    l.residual = s0.y;
    l.base_tan = s0.z;
    l.aspect = s0.w;
    l.centre = s1.xy;
    l.half_size = s1.zw;
    l.reticle = s2.xy;
    l.size = s2.z;
    l.shape = s2.w;
    vec2 a = unpackHalf2x16(s3.x);
    vec2 b = unpackHalf2x16(s3.y);
    vec2 c = unpackHalf2x16(s3.z);
    vec2 d = unpackHalf2x16(s3.w);
    l.reticle_rgb = vec3(a, b.x);
    l.periphery = b.y;
    l.tint = vec3(c, d.x);
    l.fringe = d.y;
    vec2 e = unpackHalf2x16(s4.x);
    vec2 f = unpackHalf2x16(s4.y);
    vec2 g = unpackHalf2x16(s4.z);
    vec2 h = unpackHalf2x16(s4.w);
    l.eye = e;
    l.dz = f.x;
    l.exit_r = f.y;
    l.eye_r = g.x;
    l.distortion = g.y;
    l.field = h.x;
    l.high = h.y > SCOPE_HALF;
    return l;
}

// Tangent of one pixel's height under the 1x projection.
float scope_px(ScopeLens l, uvec2 dims) {
    return SCOPE_TWO * l.base_tan / float(dims.y);
}

vec2 scope_apparent(ScopeLens l, vec2 pixel, uvec2 dims) {
    vec2 ndc = vec2(pixel.x / float(dims.x) * SCOPE_TWO - 1.0, 1.0 - pixel.y / float(dims.y) * SCOPE_TWO);
    return vec2(ndc.x * l.base_tan * l.aspect, ndc.y * l.base_tan);
}

// The scene pixel (centre-relative, fractional) that holds apparent direction q.
vec2 scope_source(ScopeLens l, vec2 q, uvec2 dims) {
    vec2 ndc = q / (l.residual * l.base_tan * vec2(l.aspect, 1.0));
    return vec2((ndc.x + 1.0) * SCOPE_HALF * float(dims.x), (1.0 - ndc.y) * SCOPE_HALF * float(dims.y));
}

vec3 scope_fetch(ivec2 p, uvec2 dims) {
    p = clamp(p, ivec2(0), ivec2(dims) - 1);
    return scene_load(uint(p.y) * dims.x + uint(p.x)).rgb;
}

vec3 scope_bilinear(vec2 at, uvec2 dims) {
    vec2 t = at - SCOPE_HALF;
    ivec2 i = ivec2(floor(t));
    vec2 f = t - vec2(i);
    vec3 a = mix(scope_fetch(i, dims), scope_fetch(i + ivec2(1, 0), dims), f.x);
    vec3 b = mix(scope_fetch(i + ivec2(0, 1), dims), scope_fetch(i + ivec2(1, 1), dims), f.x);
    return mix(a, b, f.y);
}

float scope_segment(vec2 p, vec2 a, vec2 b) {
    vec2 pa = p - a;
    vec2 ba = b - a;
    float h = clamp(dot(pa, ba) / max(dot(ba, ba), SCOPE_TINIER), 0.0, 1.0);
    return length(pa - ba * h);
}

// Coverage of the reticle at apparent direction q (0..1), one-pixel soft.
float scope_reticle(ScopeLens l, vec2 q, float px) {
    vec2 p = q - l.reticle;
    float shape = mod(l.shape, SCOPE_ETCHED);
    float s = l.size;
    float line = max(s * SCOPE_LINE, SCOPE_MIN_LINE_PX * px);
    float d = SCOPE_FAR;
    if (shape < SCOPE_SHAPE_DOT_BELOW) {
        // A lit dot reads at least three pixels across, with a faint glow.
        float r = max(SCOPE_HALF * s, SCOPE_MIN_LINE_PX * px);
        float glow = SCOPE_GLOW * exp(-max(length(p) - r, 0.0) / (SCOPE_GLOW_PX * px));
        return max(clamp(SCOPE_HALF - (length(p) - r) / px, 0.0, 1.0), glow);
    } else if (shape < SCOPE_SHAPE_CHEVRON_BELOW) {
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
    return clamp(SCOPE_HALF - d / px, 0.0, 1.0);
}

// Light through the exit pupil: the overlap of the eye's pupil with the
// optic's exit pupil where the ray at q crosses its plane.
float scope_pupil(ScopeLens l, vec2 q) {
    if (!(l.exit_r > 0.0)) {
        return 1.0;
    }
    vec2 at = l.eye + l.dz * q;
    float gap = length(at);
    return clamp((l.exit_r + l.eye_r - gap) / (SCOPE_TWO * l.eye_r), 0.0, 1.0);
}

// The lens over `scene` at `pixel`. `post` receives the reticle's light,
// added after the exposure so its brightness does not follow the meter.
vec3 scope_apply(ScopeLens l, uvec2 p, uvec2 dims, vec3 scene, float dist, out vec3 post) {
    post = vec3(0.0);
    if (l.mode < SCOPE_HALF) {
        return scene;
    }
    float px = scope_px(l, dims);
    vec2 q = scope_apparent(l, vec2(p) + SCOPE_HALF, dims);
    vec2 from_lens = (q - l.centre) / max(l.half_size, vec2(SCOPE_TINY));
    float lens_r = length(from_lens);
    float soft = px / max(min(l.half_size.x, l.half_size.y), SCOPE_TINY) * SCOPE_SOFT_PX;
    float inside = clamp((1.0 - lens_r) / soft + SCOPE_HALF, 0.0, 1.0);
    vec3 outside = scene;
    if (dist > SCOPE_WORLD_FROM && l.periphery > 0.0) {
        if (l.high) {
            vec3 sum = scene;
            for (int i = 0; i < 4; i++) {
                vec2 o = vec2(i == 0 ? 1.0 : (i == 1 ? -1.0 : 0.0), i == 2 ? 1.0 : (i == 3 ? -1.0 : 0.0));
                sum += scope_fetch(ivec2(p) + ivec2(o * SCOPE_BLUR_PX), dims);
            }
            outside = mix(scene, sum / SCOPE_BLUR_TAPS, l.periphery);
        }
        outside *= 1.0 - SCOPE_PERIPHERY_DIM * l.periphery;
    }
    if (inside <= 0.0) {
        return outside;
    }
    vec3 image;
    float cover = scope_reticle(l, q, px);
    float etched = l.shape >= SCOPE_ETCHED ? 1.0 : 0.0;
    if (l.mode < SCOPE_MODE_MAGNIFIED_BELOW) {
        // Magnified: the field stop is centred on the axis; light passes the
        // exit pupil; the image is the zoomed frame under this pixel.
        float r = length(q) / max(l.field, SCOPE_TINY);
        float field = clamp((1.0 - r) * l.field / px + SCOPE_HALF, 0.0, 1.0);
        float k = l.distortion * r * r;
        vec2 base = scope_source(l, q * (1.0 + k), dims);
        if (l.high) {
            vec3 c = scope_bilinear(base, dims);
            if (l.fringe > 0.0) {
                float f = SCOPE_FRINGE * l.fringe * r * r;
                c.r = scope_bilinear(scope_source(l, q * (1.0 + k + f), dims), dims).r;
                c.b = scope_bilinear(scope_source(l, q * (1.0 + k - f), dims), dims).b;
            }
            image = c;
        } else {
            image = scope_fetch(ivec2(floor(base)), dims);
        }
        float edge = 1.0 - SCOPE_EDGE_FALL * r * r * r * r;
        image *= l.tint * edge * scope_pupil(l, q);
        image *= 1.0 - etched * cover * SCOPE_ETCH_DARK;
        image = mix(scene * SCOPE_RING_DARK, image, field);
        post = l.reticle_rgb * cover * field * scope_pupil(l, q);
    } else {
        // Reflex: 1x through the window; the dot at its parallax-free point.
        image = scene * l.tint;
        post = l.reticle_rgb * cover;
    }
    post *= inside * SCOPE_RETICLE_GAIN;
    return mix(outside, image, inside);
}

#endif
