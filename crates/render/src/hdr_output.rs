//! CPU references the HDR passes call. The display pass and the swapchain pick call these.
//!
//! Scalar curves (EV100, exposure, the Karis weight, PQ, the nit map) are
//! [`genos_math::tonemap`]. This file re-exports them and does not keep a second copy.
//! `AgX` follows Eary Chow's `AgX_LUT_Gen` (`AgX_Base_Rec2020` then the sRGB cube path):
//! `Rec.709` to `Rec.2020`, lower guard, inset, [`genos_math::tonemap::agx_curve`],
//! 40% hue mix, outset, back to `Rec.709`, power 2.4 code.

pub use genos_math::tonemap::{
    camera_ev100, ev100_from_luminance, exposure_from_ev100, exposure_with_compensation,
    karis_weight, nits_from_display, pq_st2084, step_exposure, GRAPHICS_WHITE_NITS, HDR_PEAK_NITS,
    SCRGB_NITS_PER_CODE,
};

/// A camera move of more than this in one frame is a cut, not a walk, metres.
pub const EXPOSURE_CUT_DISTANCE: f32 = 2.0;
/// Frames auto exposure waits after a cut for a meter reading of the new view.
/// The meter reads a finished frame, two flights back.
pub const EXPOSURE_CUT_FRAMES: u8 = 4;
/// The exposure scale while it waits: this share of the scale before the cut.
pub const EXPOSURE_CUT_HOLD: f64 = 0.25;
/// The scale it then starts from: this share of the new view's target, one stop
/// under, so the picture comes up to its exposure and never down from a
/// blown-out one.
pub const EXPOSURE_CUT_START: f64 = 0.5;
/// A cut whose new view meters within this many stops of the exposure before
/// it is the same light: exposure goes back to where it was.
pub const EXPOSURE_CUT_SAME_STOPS: f64 = 1.0;

/// Auto exposure across a camera cut. `left` is the frames still to wait
/// (`EXPOSURE_CUT_FRAMES` on the cut frame, 1 on the last). `before` is the
/// scale when the camera cut. `target` is the new view's metered scale.
///
/// Until 23 Nov 2026 a cut kept the old scale and adapted from it. A jump from
/// a dark corner to a sunlit hall started at four times the hall's exposure,
/// with the bloom that goes with it, and fell for 40 frames.
///
/// A view that meters within [`EXPOSURE_CUT_SAME_STOPS`] of `before` goes back
/// to `before`: a scroll-zoom notch in the editor moves the eye past
/// [`EXPOSURE_CUT_DISTANCE`] at 20 m, and started each notch one stop under
/// the same room, which then climbed back for a second (Anthony, 9 Dec 2026:
/// the bounce went away and came back on every scroll).
pub fn cut_exposure(left: u8, before: f64, target: f64) -> f64 {
    if left > 1 {
        before * EXPOSURE_CUT_HOLD
    } else if (target / before.max(f64::MIN_POSITIVE)).log2().abs() <= EXPOSURE_CUT_SAME_STOPS {
        before
    } else {
        target * EXPOSURE_CUT_START
    }
}

pub const FORMAT_BGRA8: i32 = 44;
pub const FORMAT_RGBA8: i32 = 37;
pub const FORMAT_A2R10: i32 = 58;
pub const FORMAT_A2B10: i32 = 64;
pub const FORMAT_R16F: i32 = 97;
pub const COLOR_SPACE_SRGB: i32 = 0;
pub const COLOR_SPACE_SCRGB: i32 = 1_000_104_002;
pub const COLOR_SPACE_HDR10: i32 = 1_000_104_008;

const HUE_MIX: f64 = 0.40;
const GUARD_Y: [f64; 3] = [
    0.258_923_535_568_984_8,
    0.610_498_534_606_652_5,
    0.130_577_929_824_362_84,
];

const BT709_TO_XYZ: [[f64; 3]; 3] = [
    [
        0.412_386_563_252_991_8,
        0.357_591_490_920_625_4,
        0.180_450_491_203_563_7,
    ],
    [
        0.212_636_821_677_323_8,
        0.715_182_981_841_250_7,
        0.072_180_196_481_425_5,
    ],
    [
        0.019_330_620_152_484,
        0.119_197_163_640_208_5,
        0.950_372_587_005_435_5,
    ],
];
const XYZ_TO_BT709: [[f64; 3]; 3] = [
    [
        3.241_003_232_976_359,
        -1.537_398_969_488_785_5,
        -0.498_615_881_996_362_9,
    ],
    [
        -0.969_224_252_202_516_4,
        1.875_929_983_695_176,
        0.041_554_226_340_084_72,
    ],
    [
        0.055_639_419_851_975_47,
        -0.204_011_206_123_909_94,
        1.057_148_977_187_533_3,
    ],
];
const XYZ_TO_BT2020: [[f64; 3]; 3] = [
    [
        1.716_663_427_795_880_5,
        -0.355_673_319_730_139_9,
        -0.253_368_087_890_247_8,
    ],
    [
        -0.666_673_836_198_886_9,
        1.616_455_739_824_698,
        0.015_768_297_096_133_7,
    ],
    [
        0.017_642_481_784_977_2,
        -0.042_776_976_382_753_2,
        0.942_243_281_018_430_8,
    ],
];
const BT2020_TO_XYZ: [[f64; 3]; 3] = [
    [
        0.636_953_506_785_074,
        0.144_619_184_669_233_1,
        0.168_855_853_922_873_4,
    ],
    [
        0.262_698_338_956_556,
        0.678_008_765_772_816_5,
        0.059_292_895_270_627_3,
    ],
    [0.0, 0.028_073_135_847_557, 1.060_827_234_950_570_7],
];
const INSET: [[f64; 3]; 3] = [
    [
        0.856_627_156_288_779_2,
        0.095_121_245_402_534_9,
        0.048_251_598_308_685_8,
    ],
    [
        0.137_318_972_283_551_67,
        0.761_241_987_009_080_6,
        0.101_439_040_707_367_48,
    ],
    [
        0.111_898_208_045_179_53,
        0.076_799_414_562_517_57,
        0.811_302_377_392_303,
    ],
];
const OUTSET: [[f64; 3]; 3] = [
    [
        1.127_100_569_630_12,
        -0.110_606_638_578_260_65,
        -0.016_493_931_051_859_02,
    ],
    [
        -0.141_329_754_421_353_37,
        1.157_823_685_473_212_7,
        -0.016_493_931_051_859_03,
    ],
    [
        -0.141_329_754_421_353_26,
        -0.110_606_638_578_260_59,
        1.251_936_392_999_614,
    ],
];

/// 13-tap dual-filter downsample. Offsets are source texels. Weights sum to 1.
const BLOOM_TAPS: [(i32, i32, f64); 13] = [
    (0, 0, 0.125),
    (-1, 1, 0.125),
    (1, 1, 0.125),
    (-1, -1, 0.125),
    (1, -1, 0.125),
    (0, 2, 0.0625),
    (0, -2, 0.0625),
    (-2, 0, 0.0625),
    (2, 0, 0.0625),
    (-2, 2, 0.03125),
    (2, 2, 0.03125),
    (-2, -2, 0.03125),
    (2, -2, 0.03125),
];

/// Host that presents the swapchain.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PresentHost {
    Linux,
    Windows,
    Mac,
}

/// Steam Deck panel. Desktop and the LCD stay on SDR at Low. The OLED may take HDR10.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeckPanel {
    Desktop,
    Lcd,
    Oled,
}

/// `product_name` from DMI. Galileo is the OLED Deck. Jupiter is the LCD Deck.
#[must_use]
pub fn deck_panel_from_product(name: &str) -> DeckPanel {
    match name.trim() {
        "Galileo" => DeckPanel::Oled,
        "Jupiter" => DeckPanel::Lcd,
        _ => DeckPanel::Desktop,
    }
}

/// This machine's Deck panel. A missing DMI file is a desktop.
#[must_use]
pub fn deck_panel() -> DeckPanel {
    let name =
        std::fs::read_to_string("/sys/devices/virtual/dmi/id/product_name").unwrap_or_default();
    deck_panel_from_product(&name)
}

/// Chosen swapchain.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HdrSwapchain {
    Sdr,
    Hdr10,
    Scrgb,
}

/// One `VkSurfaceFormatKHR` pair the gate can see.
#[derive(Clone, Copy)]
pub struct ListedFormat {
    pub format: i32,
    pub color_space: i32,
}

#[must_use]
pub const fn scrgb_code(nits: f64) -> f64 {
    nits / SCRGB_NITS_PER_CODE
}

/// Compose stores this radiance. No shoulder and no clamp at 1.
#[must_use]
pub const fn scene_referred(radiance: [f64; 3]) -> [f64; 3] {
    radiance
}

/// One read of the scene-referred image. `rgb` is three channels per pixel.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneRead {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<f64>,
    pub distance_m: Vec<f64>,
}

/// Build a grade image from RGBA32F texels. Each pixel goes through [`scene_referred`].
#[must_use]
pub fn scene_read_from_rgba(width: u32, height: u32, rgba: &[f32]) -> SceneRead {
    let pixels = usize::try_from(width)
        .unwrap_or(0)
        .saturating_mul(usize::try_from(height).unwrap_or(0));
    let mut rgb = Vec::with_capacity(pixels.saturating_mul(3));
    let mut distance_m = Vec::with_capacity(pixels);
    for pixel in rgba.chunks(4).take(pixels) {
        let r = f64::from(pixel.first().copied().unwrap_or(0.0));
        let g = f64::from(pixel.get(1).copied().unwrap_or(0.0));
        let b = f64::from(pixel.get(2).copied().unwrap_or(0.0));
        let stored = scene_referred([r, g, b]);
        rgb.push(stored[0]);
        rgb.push(stored[1]);
        rgb.push(stored[2]);
        distance_m.push(f64::from(pixel.get(3).copied().unwrap_or(0.0)));
    }
    SceneRead {
        width,
        height,
        rgb,
        distance_m,
    }
}

/// `|stored − 4| / 4` for one scene-referred channel whose radiance is 4.
#[must_use]
pub fn scene_peak_error(stored: f64) -> f64 {
    (stored - 4.0).abs() / 4.0
}

/// Legacy shoulder. The body is [`crate::mesh::tone`].
#[must_use]
pub fn legacy_display_channel(channel: f64) -> f64 {
    f64::from(crate::mesh::tone(narrow_f32(channel)))
}

/// Legacy shoulder on a scene-referred pixel.
#[must_use]
pub fn legacy_display(scene: [f64; 3]) -> [f64; 3] {
    [
        legacy_display_channel(scene[0]),
        legacy_display_channel(scene[1]),
        legacy_display_channel(scene[2]),
    ]
}

/// Which curve the display pass runs. `Aces` stays empty until the Academy CTL.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DisplayMode {
    Agx,
    Aces,
    Legacy,
}

/// Display transform after exposure. `None` is ACES, which is not the CTL yet.
#[must_use]
pub fn display_transform(scene: [f64; 3], mode: DisplayMode) -> Option<[f64; 3]> {
    match mode {
        DisplayMode::Legacy => Some(legacy_display(scene)),
        DisplayMode::Agx => Some(agx_rec709(scene)),
        DisplayMode::Aces => aces2_rec709(scene),
    }
}

/// Rec.709 relative luminance.
#[must_use]
pub fn rec709_y(rgb: [f64; 3]) -> f64 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

/// Rec.709 `Y` of one scene-referred pixel. The grade calls this.
#[must_use]
pub fn scene_luma(rgb: [f64; 3]) -> f64 {
    rec709_y(scene_referred(rgb))
}

/// Mean relative luminance error. The grade calls this on scene-referred `Y`.
#[must_use]
pub fn grade_relative(candidate: &[f64], reference: &[f64]) -> f64 {
    let mut n = 0.0;
    let mut sum = 0.0;
    for sample in reference {
        sum += *sample;
        n += 1.0;
    }
    let mean = if n == 0.0 { 0.0 } else { sum / n };
    let mut err = 0.0;
    let mut count = 0.0;
    for (cand, refer) in candidate.iter().zip(reference.iter()) {
        let denom = refer.max(0.25 * mean).max(0.02);
        err += (cand - refer).abs() / denom;
        count += 1.0;
    }
    if count == 0.0 {
        1.0
    } else {
        err / count
    }
}

/// Largest channel. A display shoulder peaks near 0.78 and fails the 1.5 floor.
#[must_use]
pub fn grade_peak(values: &[f64]) -> f64 {
    let mut peak = 0.0;
    for value in values {
        if *value > peak {
            peak = *value;
        }
    }
    peak
}

/// Weight of one grade sample. Under 2 m the weight is 4. Farther it is 1.
#[must_use]
pub fn grade_weight(distance_m: f64) -> f64 {
    if distance_m < 2.0 {
        4.0
    } else {
        1.0
    }
}

/// `(4 × e_near + e_far) / 5`. One near sample and one far sample.
#[must_use]
pub fn near_grade(near: f64, far: f64) -> f64 {
    (grade_weight(0.0) * near + grade_weight(3.0) * far) / (grade_weight(0.0) + grade_weight(3.0))
}

/// Round to nearest even, the IEEE `f32` store the shader reads.
///
/// A new `as f32` is a lossy cast. This is the same rounding, in integer shifts.
fn narrow_f32(value: f64) -> f32 {
    let bits = value.to_bits();
    let sign = if bits >> 63 == 0 { 0u32 } else { 1u32 << 31 };
    let exp = (bits >> 52) & 0x7ff;
    let frac = bits & 0x000f_ffff_ffff_ffff;
    if exp == 0 {
        return f32::from_bits(sign);
    }
    if exp == 0x7ff {
        let payload = if frac == 0 { 0 } else { 0x0040_0000 };
        return f32::from_bits(sign | 0x7f80_0000 | payload);
    }
    let exp_i = i64::try_from(exp).unwrap_or(0);
    let f32_exp = exp_i - 1023 + 127;
    if f32_exp >= 0xff {
        return f32::from_bits(sign | 0x7f80_0000);
    }
    if f32_exp > 0 {
        return narrow_normal(sign, f32_exp, frac);
    }
    narrow_subnormal(sign, 1 - f32_exp, frac)
}

fn narrow_normal(sign: u32, f32_exp: i64, frac: u64) -> f32 {
    let mut mant = frac >> 29;
    let rest = frac & 0x1fff_ffff;
    let half = 0x1000_0000;
    let odd = (mant & 1) == 1;
    if rest > half || (rest == half && odd) {
        mant += 1;
    }
    if mant >> 23 != 0 {
        let bumped = f32_exp + 1;
        if bumped >= 0xff {
            return f32::from_bits(sign | 0x7f80_0000);
        }
        let exp_u = u32::try_from(bumped).unwrap_or(0);
        return f32::from_bits(sign | (exp_u << 23));
    }
    let exp_u = u32::try_from(f32_exp).unwrap_or(0);
    let mant_u = u32::try_from(mant).unwrap_or(0);
    f32::from_bits(sign | (exp_u << 23) | mant_u)
}

fn narrow_subnormal(sign: u32, shift: i64, frac: u64) -> f32 {
    if shift > 25 {
        return f32::from_bits(sign);
    }
    let sig = (1u64 << 52) | frac;
    let cut = u32::try_from(29 + shift).unwrap_or(64);
    if cut >= 64 {
        return f32::from_bits(sign);
    }
    let mut mant = sig >> cut;
    let rest_mask = (1u64 << cut) - 1;
    let rest = sig & rest_mask;
    let half = 1u64 << (cut - 1);
    let odd = (mant & 1) == 1;
    if rest > half || (rest == half && odd) {
        mant += 1;
    }
    let mant_u = u32::try_from(mant).unwrap_or(0);
    if mant_u == 0 {
        return f32::from_bits(sign);
    }
    if mant_u >= 0x0080_0000 {
        return f32::from_bits(sign | (1 << 23));
    }
    f32::from_bits(sign | mant_u)
}

/// Host upload of an HDR parameter. The shader stores `f32`.
#[must_use]
pub fn pack_f32(value: f64) -> f32 {
    narrow_f32(value)
}

#[must_use]
pub fn exposure_from_camera(aperture: f64, shutter: f64, iso: f64) -> f64 {
    exposure_from_ev100(camera_ev100(aperture, shutter, iso))
}

/// Log-luminance histogram, 256 bins, outer 10% dropped on each tail.
#[must_use]
pub fn histogram_ev100(samples: &[f64]) -> f64 {
    histogram_ev100_bins(samples, 256)
}

/// Bin counts for [`histogram_ev100_bins`]. The dump writes these counts.
#[must_use]
pub fn histogram_counts(samples: &[f64], bins: usize) -> Vec<u32> {
    let bins = bins.clamp(1, 4096);
    let mut counts = vec![0_u32; bins];
    for sample in samples {
        if *sample <= 0.0 {
            continue;
        }
        let index = bin_of(*sample, bins);
        if let Some(count) = counts.get_mut(index) {
            *count += 1;
        }
    }
    counts
}

/// Same meter as [`histogram_ev100`] with `bins` (Low uses 64, Medium 128, High 256).
#[must_use]
pub fn histogram_ev100_bins(samples: &[f64], bins: usize) -> f64 {
    let bins = bins.clamp(1, 4096);
    histogram_ev100_from_counts(&histogram_counts(samples, bins))
}

/// Clip the outer 10% of bin counts and return EV100. The GPU meter writes the counts.
/// An empty histogram is EV100 0.
#[must_use]
pub fn histogram_ev100_from_counts(counts: &[u32]) -> f64 {
    if counts.is_empty() {
        return 0.0;
    }
    let bins = counts.len().min(4096);
    let counts = &counts[..bins];
    let total = counts.iter().fold(0_u32, |acc, count| acc.saturating_add(*count));
    if total == 0 {
        return 0.0;
    }
    let drop = floor_u32(f64::from(total) * 0.10);
    let mut skip = drop;
    let mut keep = total.saturating_sub(drop.saturating_mul(2));
    if keep == 0 {
        keep = total;
        skip = 0;
    }
    let mut acc = 0.0;
    let mut seen = 0_u32;
    for (index, count) in counts.iter().enumerate() {
        let mut left = *count;
        if skip > 0 {
            let cut = skip.min(left);
            skip -= cut;
            left -= cut;
        }
        if left == 0 || seen >= keep {
            continue;
        }
        let take = left.min(keep - seen);
        acc += f64::from(take) * bin_center(index, bins);
        seen += take;
    }
    if seen == 0 {
        return 0.0;
    }
    acc / f64::from(seen) + 8.0_f64.log2()
}

/// log2 luminance under which `share` of the counted pixels fall (a bin
/// centre). `None` when nothing was counted.
#[must_use]
pub fn histogram_percentile_log2(counts: &[u32], share: f64) -> Option<f64> {
    let bins = counts.len().min(4096);
    let counts = &counts[..bins];
    // Counted in f64: whole counts up to 2^53 add exactly.
    let total: f64 = counts.iter().map(|c| f64::from(*c)).sum();
    if total <= 0.0 {
        return None;
    }
    let want = (share.clamp(0.0, 1.0) * total).ceil().max(1.0);
    let mut seen = 0.0_f64;
    for (index, count) in counts.iter().enumerate() {
        seen += f64::from(*count);
        if seen >= want {
            return Some(bin_center(index, bins));
        }
    }
    Some(bin_center(bins - 1, bins))
}

/// Auto exposure about a slow anchor: the target moves `adapt_share` of the
/// way from `anchor` (the metered EV averaged over seconds, the caller's) to
/// this frame's metered EV, in either direction, and never opens past the
/// highlight key (the EV that puts the `percentile` luminance `stops` above
/// mid-grey). So a step into shade or a look into the light changes exposure
/// by a share of the difference, and the bright areas do not clip.
#[must_use]
pub fn auto_ev100_anchored(counts: &[u32], strength: f64, knee: f64, percentile: f64, stops: f64, anchor: f64) -> f64 {
    let metered = histogram_ev100_from_counts(counts);
    let target = anchor + adapt_share(metered - anchor, strength, knee) * (metered - anchor);
    match histogram_percentile_log2(counts, percentile) {
        Some(high) => target.max(high + 8.0_f64.log2() - stops),
        None => target,
    }
}

/// The share of a difference of `delta` stops from the anchor that exposure
/// follows: `strength` times delta² / (delta² + knee²). A small difference
/// (shade beside sun) moves exposure little, a large one (a black room
/// looking out) most of `strength` (Anthony, 25 Nov 2026). A knee of 0 is a
/// flat `strength`.
#[must_use]
pub fn adapt_share(delta: f64, strength: f64, knee: f64) -> f64 {
    let d2 = delta * delta;
    let k2 = knee * knee;
    let curve = if d2 + k2 > 0.0 { d2 / (d2 + k2) } else { 1.0 };
    strength.clamp(0.0, 1.0) * curve
}

/// Auto exposure about a fixed neutral point: [`auto_ev100_anchored`] from
/// `neutral`, then held within `dark` stops under it and `bright` stops over
/// it (0: no limit on that side). The limits come last, past the highlight
/// key: a dark place stays darker than the neutral point's picture of it by
/// what the limit leaves, however long the eye stays (Anthony, 26 Nov 2026).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn auto_ev100_neutral(counts: &[u32], strength: f64, knee: f64, percentile: f64, stops: f64, neutral: f64, dark: f64, bright: f64) -> f64 {
    let ev = auto_ev100_anchored(counts, strength, knee, percentile, stops, neutral);
    let low = if dark > 0.0 { neutral - dark } else { f64::NEG_INFINITY };
    let high = if bright > 0.0 { neutral + bright } else { f64::INFINITY };
    ev.clamp(low, high)
}

/// Auto exposure's EV100 for one histogram. The meter's EV places the mean
/// at mid-grey ([`histogram_ev100_from_counts`]). The highlight key is the EV
/// that places the `percentile` luminance `stops` above where the mean goes.
/// When the frame meters darker than that key (standing in shadow with sun
/// in view), exposure follows the meter only `strength` of the way from the
/// key, so the lit areas keep their shape. A frame whose highlights sit
/// within `stops` of the mean (a dark room, an even view) adapts fully.
#[must_use]
pub fn auto_ev100(counts: &[u32], strength: f64, percentile: f64, stops: f64) -> f64 {
    let metered = histogram_ev100_from_counts(counts);
    let Some(high) = histogram_percentile_log2(counts, percentile) else {
        return metered;
    };
    let key = high + 8.0_f64.log2() - stops;
    if metered >= key {
        metered
    } else {
        key + strength.clamp(0.0, 1.0) * (metered - key)
    }
}

/// Max relative change over 8 identical frames, starting on the target.
#[must_use]
pub fn exposure_still_change() -> f64 {
    let target = exposure_from_ev100(0.0);
    let mut scale = target;
    let mut worst = 0.0;
    let mut prev = scale;
    for _ in 0..8 {
        scale = step_exposure(scale, target, 1.0 / 60.0, 0.40, 0.80);
        let step = (scale - prev).abs() / prev.abs().max(1.0e-6);
        if step > worst {
            worst = step;
        }
        prev = scale;
    }
    worst
}

/// Distance of the 90% time of a 4-stop darkening outside `[0.40, 2.00]` seconds.
#[must_use]
pub fn exposure_adapt_outside() -> f64 {
    let (t90, _) = adapt_four_stops();
    if t90 < 0.40 {
        0.40 - t90
    } else if t90 > 2.00 {
        t90 - 2.00
    } else {
        0.0
    }
}

/// How far a 4-stop adaptation steps past the target. The exponential stays short of it.
#[must_use]
pub fn exposure_overshoot() -> f64 {
    adapt_four_stops().1
}

fn adapt_four_stops() -> (f64, f64) {
    let dt = 1.0 / 60.0;
    let start = exposure_from_ev100(0.0);
    let target = exposure_from_ev100(4.0);
    let span = start - target;
    let mut scale = start;
    let mut time = 0.0;
    let mut t90 = 10.0;
    let mut saw = false;
    let mut overshoot = 0.0;
    for _ in 0..600 {
        scale = step_exposure(scale, target, dt, 0.40, 0.80);
        time += dt;
        if span != 0.0 {
            let progress = (start - scale) / span;
            if progress > 1.0 {
                let past = progress - 1.0;
                if past > overshoot {
                    overshoot = past;
                }
            }
            if !saw && progress >= 0.90 {
                t90 = time;
                saw = true;
            }
        }
    }
    (t90, overshoot)
}

/// First-downsample response of one white pixel of `centre` in a field of zeros.
/// The inner box is weighted as luma 0. Each outer box sees `centre / 4`.
#[must_use]
pub fn karis_firefly_response(centre: f64) -> f64 {
    let outer = centre / 4.0;
    let centre_w = 0.5 * karis_weight(0.0);
    let outer_w = 0.125 * karis_weight(outer);
    (outer * outer_w * 4.0) / (centre_w + outer_w * 4.0)
}

/// `|bloom(k x) − k bloom(x)|` for the linear 13-tap. Karis is not in this check.
#[must_use]
pub fn bloom_commute_error() -> f64 {
    let mut pixels = vec![0.0; 16];
    if let Some(slot) = pixels.get_mut(5) {
        *slot = 1.0;
    }
    let scale = 2.0;
    let plain = bloom_downsample(&pixels, 4, 4);
    for sample in &mut pixels {
        *sample *= scale;
    }
    let scaled = bloom_downsample(&pixels, 4, 4);
    let mut worst = 0.0;
    for (left, right) in plain.pixels.iter().zip(scaled.pixels.iter()) {
        let err = (right - scale * left).abs();
        if err > worst {
            worst = err;
        }
    }
    worst
}

/// Share of samples whose linear value moves by more than 0.01.
#[must_use]
pub fn still_pop_share(before: &[f64], after: &[f64]) -> f64 {
    let mut n = 0.0;
    let mut moved = 0.0;
    for (before_y, after_y) in before.iter().zip(after.iter()) {
        n += 1.0;
        if (before_y - after_y).abs() > 0.01 {
            moved += 1.0;
        }
    }
    if n == 0.0 {
        1.0
    } else {
        moved / n
    }
}

/// First bloom downsample. Five 2×2 boxes, Karis weights, then renormalized.
/// `rgb` is packed RGB. Later levels use [`bloom_downsample`].
#[must_use]
pub fn karis_downsample_rgb(rgb: &[f64], width: usize, height: usize) -> Image {
    let dst_w = (width / 2).max(1);
    let dst_h = (height / 2).max(1);
    let mut pixels = vec![0.0; dst_w.saturating_mul(dst_h).saturating_mul(3)];
    for y in 0..dst_h {
        for x in 0..dst_w {
            let mut acc = [0.0; 3];
            let mut sum_w = 0.0;
            let mut take = |color: [f64; 3], base: f64| {
                let weight = base * karis_weight(rec709_y(color));
                sum_w += weight;
                acc[0] += color[0] * weight;
                acc[1] += color[1] * weight;
                acc[2] += color[2] * weight;
            };
            let ox = x.saturating_mul(2);
            let oy = y.saturating_mul(2);
            take(box2(rgb, width, height, ox, oy), 0.5);
            take(box2(rgb, width, height, ox.saturating_add(2), oy), 0.125);
            take(
                box2(rgb, width, height, ox.saturating_sub(2), oy),
                0.125,
            );
            take(box2(rgb, width, height, ox, oy.saturating_add(2)), 0.125);
            take(box2(rgb, width, height, ox, oy.saturating_sub(2)), 0.125);
            if sum_w > 0.0 {
                acc[0] /= sum_w;
                acc[1] /= sum_w;
                acc[2] /= sum_w;
            }
            let index = (y.saturating_mul(dst_w).saturating_add(x)).saturating_mul(3);
            if let Some(slot) = pixels.get_mut(index) {
                *slot = acc[0];
            }
            if let Some(slot) = pixels.get_mut(index.saturating_add(1)) {
                *slot = acc[1];
            }
            if let Some(slot) = pixels.get_mut(index.saturating_add(2)) {
                *slot = acc[2];
            }
        }
    }
    Image {
        pixels,
        width: dst_w,
        height: dst_h,
    }
}

fn box2(rgb: &[f64], width: usize, height: usize, x: usize, y: usize) -> [f64; 3] {
    let mut acc = [0.0; 3];
    for dy in 0..2 {
        for dx in 0..2 {
            let sample = rgb_at(rgb, width, height, x.saturating_add(dx), y.saturating_add(dy));
            acc[0] += sample[0];
            acc[1] += sample[1];
            acc[2] += sample[2];
        }
    }
    [acc[0] / 4.0, acc[1] / 4.0, acc[2] / 4.0]
}

fn rgb_at(rgb: &[f64], width: usize, height: usize, x: usize, y: usize) -> [f64; 3] {
    if x >= width || y >= height {
        return [0.0; 3];
    }
    let index = y.saturating_mul(width).saturating_add(x).saturating_mul(3);
    [
        rgb.get(index).copied().unwrap_or(0.0),
        rgb.get(index.saturating_add(1)).copied().unwrap_or(0.0),
        rgb.get(index.saturating_add(2)).copied().unwrap_or(0.0),
    ]
}

/// Full-resolution bloom add, before exposure and before the intensity scale.
/// Level 0 is black. The first downsample is Karis. The rest are the linear 13-tap.
#[must_use]
pub fn bloom_pyramid(rgba: &[f32], width: usize, height: usize, levels: u32) -> Vec<f32> {
    let pixels = width.saturating_mul(height);
    let mut out = vec![0.0_f32; pixels.saturating_mul(4)];
    if levels == 0 || width == 0 || height == 0 {
        return out;
    }
    let mut rgb = Vec::with_capacity(pixels.saturating_mul(3));
    for index in 0..pixels {
        let base = index.saturating_mul(4);
        rgb.push(f64::from(*rgba.get(base).unwrap_or(&0.0)));
        rgb.push(f64::from(*rgba.get(base.saturating_add(1)).unwrap_or(&0.0)));
        rgb.push(f64::from(*rgba.get(base.saturating_add(2)).unwrap_or(&0.0)));
    }
    let mut chain = vec![karis_downsample_rgb(&rgb, width, height)];
    let count = usize::try_from(levels).unwrap_or(1).max(1);
    for _ in 1..count {
        let Some(current) = chain.last() else {
            break;
        };
        chain.push(downsample_rgb_linear(current));
    }
    // The pyramid sum is bloom only. The scene image is not added back.
    let Some(mut acc) = chain.pop() else {
        return out;
    };
    while let Some(finer) = chain.pop() {
        acc = upsample_rgb(&acc, &finer, true);
    }
    let full = upsample_rgb(
        &acc,
        &Image {
            pixels: vec![0.0; rgb.len()],
            width,
            height,
        },
        false,
    );
    for (index, pixel) in full.pixels.as_chunks::<3>().0.iter().enumerate() {
        let slot = index.saturating_mul(4);
        if let Some(r) = out.get_mut(slot) {
            *r = narrow_f32(pixel[0]);
        }
        if let Some(g) = out.get_mut(slot.saturating_add(1)) {
            *g = narrow_f32(pixel[1]);
        }
        if let Some(b) = out.get_mut(slot.saturating_add(2)) {
            *b = narrow_f32(pixel[2]);
        }
    }
    out
}

fn downsample_rgb_linear(current: &Image) -> Image {
    let dst_w = (current.width / 2).max(1);
    let dst_h = (current.height / 2).max(1);
    let mut pixels = vec![0.0; dst_w.saturating_mul(dst_h).saturating_mul(3)];
    for channel in 0..3 {
        let plane: Vec<f64> = current
            .pixels
            .iter()
            .skip(channel)
            .step_by(3)
            .copied()
            .collect();
        let down = bloom_downsample(&plane, current.width, current.height);
        for (index, sample) in down.pixels.iter().enumerate() {
            let slot = index.saturating_mul(3).saturating_add(channel);
            if let Some(dst) = pixels.get_mut(slot) {
                *dst = *sample;
            }
        }
    }
    Image {
        pixels,
        width: dst_w,
        height: dst_h,
    }
}

fn upsample_rgb(coarse: &Image, finer: &Image, add_finer: bool) -> Image {
    let mut pixels = vec![0.0; finer.pixels.len()];
    for channel in 0..3 {
        let plane: Vec<f64> = coarse
            .pixels
            .iter()
            .skip(channel)
            .step_by(3)
            .copied()
            .collect();
        let image = Image {
            pixels: plane,
            width: coarse.width,
            height: coarse.height,
        };
        let up = bloom_upsample(&image, finer.width, finer.height);
        for (index, sample) in up.pixels.iter().enumerate() {
            let slot = index.saturating_mul(3).saturating_add(channel);
            let base = if add_finer {
                finer.pixels.get(slot).copied().unwrap_or(0.0)
            } else {
                0.0
            };
            if let Some(dst) = pixels.get_mut(slot) {
                *dst = base + *sample;
            }
        }
    }
    Image {
        pixels,
        width: finer.width,
        height: finer.height,
    }
}

#[must_use]
pub fn bloom_downsample_weight_sum() -> f64 {
    let mut sum = 0.0;
    for (_, _, weight) in BLOOM_TAPS {
        sum += weight;
    }
    sum
}

#[must_use]
pub fn bloom_upsample_weight_sum() -> f64 {
    0.25 + 4.0 * 0.125 + 4.0 * 0.0625
}

#[must_use]
pub fn bloom_downsample(src: &[f64], width: usize, height: usize) -> Image {
    let dst_w = (width / 2).max(1);
    let dst_h = (height / 2).max(1);
    let mut pixels = vec![0.0; dst_w.saturating_mul(dst_h)];
    for y in 0..dst_h {
        for x in 0..dst_w {
            let u = (usize_to_f64(x) + 0.5) / usize_to_f64(dst_w);
            let v = (usize_to_f64(y) + 0.5) / usize_to_f64(dst_h);
            let mut acc = 0.0;
            for (dx, dy, weight) in BLOOM_TAPS {
                let su = u + f64::from(dx) / usize_to_f64(width.max(1));
                let sv = v + f64::from(dy) / usize_to_f64(height.max(1));
                acc += weight * bilinear(src, width, height, su, sv);
            }
            if let Some(slot) = pixels.get_mut(y.saturating_mul(dst_w).saturating_add(x)) {
                *slot = acc;
            }
        }
    }
    Image {
        pixels,
        width: dst_w,
        height: dst_h,
    }
}

#[must_use]
pub fn bloom_upsample(src: &Image, dst_w: usize, dst_h: usize) -> Image {
    let mut pixels = vec![0.0; dst_w.saturating_mul(dst_h)];
    for y in 0..dst_h {
        for x in 0..dst_w {
            let u = (usize_to_f64(x) + 0.5) / usize_to_f64(dst_w.max(1));
            let v = (usize_to_f64(y) + 0.5) / usize_to_f64(dst_h.max(1));
            let mut acc = 0.0;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let weight = tent_weight(dx, dy);
                    let su = u + f64::from(dx) / usize_to_f64(src.width.max(1));
                    let sv = v + f64::from(dy) / usize_to_f64(src.height.max(1));
                    acc += weight * bilinear(&src.pixels, src.width, src.height, su, sv);
                }
            }
            if let Some(slot) = pixels.get_mut(y.saturating_mul(dst_w).saturating_add(x)) {
                *slot = acc;
            }
        }
    }
    Image {
        pixels,
        width: dst_w,
        height: dst_h,
    }
}

/// One-channel image the bloom reference reads and writes.
pub struct Image {
    pub pixels: Vec<f64>,
    pub width: usize,
    pub height: usize,
}

/// Lattice edge. Log2 from [`AGX_LOG_MIN`] to [`AGX_LOG_MAX`], inclusive.
/// The CPU reference. The display pass evaluates `AgX` and does not upload this.
pub const AGX_LUT_N: usize = 32;
/// Lowest log2 the `AgX` lattice stores.
pub const AGX_LOG_MIN: f64 = -12.0;
/// Highest log2 the `AgX` lattice stores.
pub const AGX_LOG_MAX: f64 = 10.0;
/// Bytes of the `vec4` lattice (`N³ × 16`).
#[cfg(test)]
pub const AGX_LUT_BYTES: u64 = 32 * 32 * 32 * 16;

/// Linear radiance at lattice index `index` along one axis.
#[must_use]
pub fn agx_lut_linear(index: usize) -> f64 {
    let span = AGX_LUT_N.saturating_sub(1).max(1);
    let t = usize_to_f64(index) / usize_to_f64(span);
    (AGX_LOG_MIN + t * (AGX_LOG_MAX - AGX_LOG_MIN)).exp2()
}

/// One lattice texel of the CPU reference.
#[must_use]
pub fn agx_lut_texel(x: usize, y: usize, z: usize) -> [f64; 3] {
    agx_rec709([
        agx_lut_linear(x),
        agx_lut_linear(y),
        agx_lut_linear(z),
    ])
}

/// Packed `vec4` words, x-fastest. `w` is 0. Built once per process.
#[cfg(test)]
#[must_use]
pub fn agx_lut_words() -> &'static [f32] {
    static WORDS: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    WORDS.get_or_init(|| {
        let mut words = Vec::with_capacity(AGX_LUT_N * AGX_LUT_N * AGX_LUT_N * 4);
        for z in 0..AGX_LUT_N {
            for y in 0..AGX_LUT_N {
                for x in 0..AGX_LUT_N {
                    let rgb = agx_lut_texel(x, y, z);
                    words.push(narrow_f32(rgb[0]));
                    words.push(narrow_f32(rgb[1]));
                    words.push(narrow_f32(rgb[2]));
                    words.push(0.0);
                }
            }
        }
        debug_assert_eq!(
            u64::try_from(words.len().saturating_mul(4)).unwrap_or(0),
            AGX_LUT_BYTES
        );
        words
    })
}

/// `AgX` sRGB-cube code for scene-linear `Rec.709`. The display pass calls this for `display=agx`.
#[must_use]
pub fn agx_rec709(scene: [f64; 3]) -> [f64; 3] {
    let rec2020 = mul(XYZ_TO_BT2020, mul(BT709_TO_XYZ, scene));
    let formed = agx_base_rec2020(rec2020);
    let rec709 = mul(XYZ_TO_BT709, mul(BT2020_TO_XYZ, formed));
    let guarded = compensate_low_side(rec709);
    [
        encode_power(guarded[0]),
        encode_power(guarded[1]),
        encode_power(guarded[2]),
    ]
}

/// `AgX` before the power-2.4 code. HDR maps this, not the SDR code.
#[must_use]
pub fn agx_display_linear(scene: [f64; 3]) -> [f64; 3] {
    let rec2020 = mul(XYZ_TO_BT2020, mul(BT709_TO_XYZ, scene));
    let formed = agx_base_rec2020(rec2020);
    let rec709 = mul(XYZ_TO_BT709, mul(BT2020_TO_XYZ, formed));
    compensate_low_side(rec709)
}

/// Display-linear value of scene white `(1, 1, 1)`. The nit map's graphics white.
#[must_use]
pub fn graphics_white_linear() -> f64 {
    static WHITE: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *WHITE.get_or_init(|| {
        let white = agx_display_linear([1.0, 1.0, 1.0]);
        white[0].max(white[1]).max(white[2]).clamp(1.0e-4, 0.999)
    })
}

/// Rec.709 display linear to Rec.2020, still linear.
#[must_use]
pub fn rec2020_from_rec709(rgb: [f64; 3]) -> [f64; 3] {
    mul(XYZ_TO_BT2020, mul(BT709_TO_XYZ, rgb))
}

/// HDR10 PQ of a Rec.709 display-linear colour. Paper white is 203 nits.
#[must_use]
pub fn hdr10_pq(display_rec709: [f64; 3]) -> [f64; 3] {
    let white = graphics_white_linear();
    let rec2020 = rec2020_from_rec709(display_rec709);
    [
        pq_st2084(nits_from_display(rec2020[0], white)),
        pq_st2084(nits_from_display(rec2020[1], white)),
        pq_st2084(nits_from_display(rec2020[2], white)),
    ]
}

/// scRGB code of a Rec.709 display-linear colour. Code 1.0 stays 80 nits.
#[must_use]
pub fn scrgb_from_display(display_rec709: [f64; 3]) -> [f64; 3] {
    let white = graphics_white_linear();
    [
        nits_from_display(display_rec709[0], white) / SCRGB_NITS_PER_CODE,
        nits_from_display(display_rec709[1], white) / SCRGB_NITS_PER_CODE,
        nits_from_display(display_rec709[2], white) / SCRGB_NITS_PER_CODE,
    ]
}

/// ACES 2.0 Rec.709 display (`Output.Academy.Rec709-D65_100nit_in_Rec709-D65_sRGB-Piecewise`).
/// `None` until this body is the Academy CTL. Not a Narkowicz fit.
#[must_use]
pub const fn aces2_rec709(_scene_linear_rec709: [f64; 3]) -> Option<[f64; 3]> {
    None
}

/// This process's present host. Linux and Wayland are [`PresentHost::Linux`].
#[must_use]
pub fn present_host() -> PresentHost {
    if cfg!(target_os = "windows") {
        PresentHost::Windows
    } else if cfg!(target_os = "macos") {
        PresentHost::Mac
    } else {
        PresentHost::Linux
    }
}

/// Format code uploaded with the display params. Unknown formats upload 0.
#[must_use]
pub fn swapchain_format_code(format: i32) -> f32 {
    match format {
        FORMAT_RGBA8 => 37.0,
        FORMAT_BGRA8 => 44.0,
        FORMAT_A2R10 => 58.0,
        FORMAT_A2B10 => 64.0,
        FORMAT_R16F => 97.0,
        _ => 0.0,
    }
}

/// SDR search result, replaced when the resolved HDR pair is actually listed.
/// The SDR search itself is not filtered by color space.
#[must_use]
pub fn surface_choice(
    sdr_format: i32,
    listed: &[ListedFormat],
    host: PresentHost,
    output: genos_scene::OutputMode,
    force_sdr: bool,
) -> (i32, i32, HdrSwapchain) {
    let mode = resolve_swapchain(host, listed, output, force_sdr);
    if let Some((format, space)) = swapchain_pair(mode, listed).filter(|_| mode != HdrSwapchain::Sdr)
    {
        return (format, space, mode);
    }
    (sdr_format, COLOR_SPACE_SRGB, HdrSwapchain::Sdr)
}

/// Host preference, then the output mode. `force_sdr` is Fallback, Low, and `legacy_bytes`.
/// `Auto` calls [`pick_hdr_output`].
#[must_use]
pub fn resolve_swapchain(
    host: PresentHost,
    listed: &[ListedFormat],
    output: genos_scene::OutputMode,
    force_sdr: bool,
) -> HdrSwapchain {
    if force_sdr || matches!(output, genos_scene::OutputMode::Sdr) {
        return HdrSwapchain::Sdr;
    }
    match output {
        genos_scene::OutputMode::Hdr10 => {
            if listed_mode(HdrSwapchain::Hdr10, listed) {
                HdrSwapchain::Hdr10
            } else {
                HdrSwapchain::Sdr
            }
        }
        genos_scene::OutputMode::Scrgb => {
            if listed_mode(HdrSwapchain::Scrgb, listed) {
                HdrSwapchain::Scrgb
            } else {
                HdrSwapchain::Sdr
            }
        }
        genos_scene::OutputMode::Auto => pick_hdr_output(host, listed),
        genos_scene::OutputMode::Sdr => HdrSwapchain::Sdr,
    }
}

fn listed_mode(mode: HdrSwapchain, listed: &[ListedFormat]) -> bool {
    listed.iter().copied().any(|item| matches_mode(mode, item))
}

/// Format and color space for a resolved mode. HDR10 prefers `A2B10G10R10`.
#[must_use]
pub fn swapchain_pair(mode: HdrSwapchain, listed: &[ListedFormat]) -> Option<(i32, i32)> {
    if mode == HdrSwapchain::Hdr10 {
        if let Some(item) = listed.iter().copied().find(|item| {
            item.format == FORMAT_A2B10 && item.color_space == COLOR_SPACE_HDR10
        }) {
            return Some((item.format, item.color_space));
        }
    }
    listed
        .iter()
        .copied()
        .find(|item| matches_mode(mode, *item))
        .map(|item| (item.format, item.color_space))
}

/// Display code for `nits` in the resolved swapchain. SDR is not a nit code.
#[must_use]
pub fn swapchain_nits(mode: HdrSwapchain, nits: f64) -> f64 {
    match mode {
        HdrSwapchain::Hdr10 => pq_st2084(nits),
        HdrSwapchain::Scrgb => scrgb_code(nits),
        HdrSwapchain::Sdr => 0.0,
    }
}

/// Linux/Wayland prefers HDR10, then scRGB, then SDR.
/// Windows prefers scRGB, then HDR10, then SDR.
/// macOS takes the first HDR pair `MoltenVK` listed, else SDR.
#[must_use]
pub fn pick_hdr_output(host: PresentHost, listed: &[ListedFormat]) -> HdrSwapchain {
    match host {
        PresentHost::Linux => prefer(&[HdrSwapchain::Hdr10, HdrSwapchain::Scrgb], listed),
        PresentHost::Windows => prefer(&[HdrSwapchain::Scrgb, HdrSwapchain::Hdr10], listed),
        PresentHost::Mac => first_hdr(listed),
    }
}

fn prefer(order: &[HdrSwapchain], listed: &[ListedFormat]) -> HdrSwapchain {
    for candidate in order {
        if listed
            .iter()
            .copied()
            .any(|item| matches_mode(*candidate, item))
        {
            return *candidate;
        }
    }
    HdrSwapchain::Sdr
}

fn first_hdr(listed: &[ListedFormat]) -> HdrSwapchain {
    for item in listed {
        if matches_mode(HdrSwapchain::Hdr10, *item) {
            return HdrSwapchain::Hdr10;
        }
        if matches_mode(HdrSwapchain::Scrgb, *item) {
            return HdrSwapchain::Scrgb;
        }
    }
    HdrSwapchain::Sdr
}

fn matches_mode(mode: HdrSwapchain, item: ListedFormat) -> bool {
    match mode {
        HdrSwapchain::Hdr10 => {
            item.color_space == COLOR_SPACE_HDR10
                && (item.format == FORMAT_A2B10 || item.format == FORMAT_A2R10)
        }
        HdrSwapchain::Scrgb => item.color_space == COLOR_SPACE_SCRGB && item.format == FORMAT_R16F,
        HdrSwapchain::Sdr => {
            item.color_space == COLOR_SPACE_SRGB
                && (item.format == FORMAT_BGRA8 || item.format == FORMAT_RGBA8)
        }
    }
}

fn agx_base_rec2020(color: [f64; 3]) -> [f64; 3] {
    let guarded = compensate_low_side(color);
    let inset = mul(INSET, guarded);
    let pre = rgb_to_hsv(inset);
    let linear = [
        genos_math::tonemap::agx_curve(inset[0]),
        genos_math::tonemap::agx_curve(inset[1]),
        genos_math::tonemap::agx_curve(inset[2]),
    ];
    let mut post = rgb_to_hsv(linear);
    post[0] = lerp_hue(pre[0], post[0], HUE_MIX);
    mul(OUTSET, hsv_to_rgb(post))
}

fn compensate_low_side(rgb: [f64; 3]) -> [f64; 3] {
    let y = dot(rgb, GUARD_Y);
    let peak = rgb[0].max(rgb[1]).max(rgb[2]);
    let inverse = [peak - rgb[0], peak - rgb[1], peak - rgb[2]];
    let max_inverse = inverse[0].max(inverse[1]).max(inverse[2]);
    let y_inverse = dot(inverse, GUARD_Y);
    let y_compensate = max_inverse - y_inverse + y;

    let min_rgb = rgb[0].min(rgb[1]).min(rgb[2]);
    let offset = (-min_rgb).max(0.0);
    let shifted = [rgb[0] + offset, rgb[1] + offset, rgb[2] + offset];
    let peak_shifted = shifted[0].max(shifted[1]).max(shifted[2]);
    let inverse_shifted = [
        peak_shifted - shifted[0],
        peak_shifted - shifted[1],
        peak_shifted - shifted[2],
    ];
    let max_inverse_shifted = inverse_shifted[0]
        .max(inverse_shifted[1])
        .max(inverse_shifted[2]);
    let y_new = max_inverse_shifted - dot(inverse_shifted, GUARD_Y) + dot(shifted, GUARD_Y);
    let ratio = if y_new > y_compensate {
        y_compensate / y_new
    } else {
        1.0
    };
    [shifted[0] * ratio, shifted[1] * ratio, shifted[2] * ratio]
}

fn encode_power(x: f64) -> f64 {
    let encoded = if x <= 0.0 { 0.0 } else { x.powf(1.0 / 2.4) };
    encoded.clamp(0.0, 1.0)
}

fn rgb_to_hsv(rgb: [f64; 3]) -> [f64; 3] {
    let peak = rgb[0].max(rgb[1]).max(rgb[2]);
    let floor = rgb[0].min(rgb[1]).min(rgb[2]);
    let delta = peak - floor;
    let saturation = if peak == 0.0 { 0.0 } else { delta / peak };
    let hue = if delta == 0.0 {
        0.0
    } else if rgb[0] >= rgb[1] && rgb[0] >= rgb[2] {
        let mut sector = (rgb[1] - rgb[2]) / delta;
        if sector < 0.0 {
            sector += 6.0;
        }
        sector / 6.0
    } else if rgb[1] >= rgb[2] {
        ((rgb[2] - rgb[0]) / delta + 2.0) / 6.0
    } else {
        ((rgb[0] - rgb[1]) / delta + 4.0) / 6.0
    };
    [hue, saturation, peak]
}

fn hsv_to_rgb(hsv: [f64; 3]) -> [f64; 3] {
    let hue = hsv[0].rem_euclid(1.0);
    let saturation = hsv[1];
    let value = hsv[2];
    if saturation == 0.0 {
        return [value, value, value];
    }
    let sector_f = hue * 6.0;
    let sector = sector_f.floor();
    let fraction = sector_f - sector;
    let p = value * (1.0 - saturation);
    let q = value * (1.0 - saturation * fraction);
    let t = value * (1.0 - saturation * (1.0 - fraction));
    if sector < 1.0 {
        [value, t, p]
    } else if sector < 2.0 {
        [q, value, p]
    } else if sector < 3.0 {
        [p, value, t]
    } else if sector < 4.0 {
        [p, q, value]
    } else if sector < 5.0 {
        [t, p, value]
    } else {
        [value, p, q]
    }
}

fn lerp_hue(start: f64, end: f64, t: f64) -> f64 {
    let delta = end - start;
    let wrapped = if delta > 0.5 {
        end - 1.0
    } else if delta < -0.5 {
        end + 1.0
    } else {
        end
    };
    (start + t * (wrapped - start)).rem_euclid(1.0)
}

fn mul(m: [[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn tent_weight(dx: i32, dy: i32) -> f64 {
    if dx == 0 && dy == 0 {
        0.25
    } else if dx == 0 || dy == 0 {
        0.125
    } else {
        0.0625
    }
}

fn bilinear(src: &[f64], width: usize, height: usize, u: f64, v: f64) -> f64 {
    if width == 0 || height == 0 {
        return 0.0;
    }
    let px = u * usize_to_f64(width) - 0.5;
    let py = v * usize_to_f64(height) - 0.5;
    let x0 = floor_i32(px);
    let y0 = floor_i32(py);
    let tx = px - f64::from(x0);
    let ty = py - f64::from(y0);
    let s00 = at(src, width, height, x0, y0);
    let s10 = at(src, width, height, x0.saturating_add(1), y0);
    let s01 = at(src, width, height, x0, y0.saturating_add(1));
    let s11 = at(
        src,
        width,
        height,
        x0.saturating_add(1),
        y0.saturating_add(1),
    );
    s00 * (1.0 - tx) * (1.0 - ty) + s10 * tx * (1.0 - ty) + s01 * (1.0 - tx) * ty + s11 * tx * ty
}

fn at(src: &[f64], width: usize, height: usize, x: i32, y: i32) -> f64 {
    if x < 0 || y < 0 {
        return 0.0;
    }
    let Ok(xu) = usize::try_from(x) else {
        return 0.0;
    };
    let Ok(yu) = usize::try_from(y) else {
        return 0.0;
    };
    if xu >= width || yu >= height {
        return 0.0;
    }
    src.get(yu.saturating_mul(width).saturating_add(xu))
        .copied()
        .unwrap_or(0.0)
}

fn floor_i32(value: f64) -> i32 {
    let mut whole = value.floor();
    let mut acc = 0_i32;
    if whole >= 0.0 {
        while whole >= 1.0 {
            whole -= 1.0;
            acc = acc.saturating_add(1);
        }
    } else {
        while whole <= -1.0 {
            whole += 1.0;
            acc = acc.saturating_sub(1);
        }
    }
    acc
}

fn usize_to_f64(value: usize) -> f64 {
    match u32::try_from(value) {
        Ok(narrow) => f64::from(narrow),
        Err(_) => f64::from(u32::MAX),
    }
}

fn bin_of(luma: f64, bins: usize) -> usize {
    let log_l = luma.log2().clamp(-16.0, 15.999);
    let scaled = (log_l + 16.0) / 32.0 * usize_to_f64(bins);
    let index = floor_usize(scaled);
    if index >= bins {
        bins - 1
    } else {
        index
    }
}

fn bin_center(index: usize, bins: usize) -> f64 {
    let width = 32.0 / usize_to_f64(bins);
    -16.0 + (usize_to_f64(index) + 0.5) * width
}

fn floor_usize(value: f64) -> usize {
    usize::try_from(floor_u32(value)).unwrap_or(0)
}

fn floor_u32(value: f64) -> u32 {
    u32::try_from(floor_i32(value.max(0.0))).unwrap_or(u32::MAX)
}

fn u64_to_f64(value: u64) -> f64 {
    if let Ok(narrow) = u32::try_from(value) {
        return f64::from(narrow);
    }
    let hi = u32::try_from(value >> 32).unwrap_or(u32::MAX);
    let lo = u32::try_from(value & 0xffff_ffff).unwrap_or(0);
    f64::from(hi) * 4_294_967_296.0 + f64::from(lo)
}

/// MiB from a byte count. `1024²`, not `1000²`.
#[must_use]
pub fn bytes_to_mib(bytes: u64) -> f64 {
    u64_to_f64(bytes) / (1024.0 * 1024.0)
}

/// Two-decimal MiB, the precision of the published ceilings.
#[must_use]
pub fn mib_centi(mib: f64) -> f64 {
    (mib * 100.0).round() / 100.0
}

/// Rounded hundredths, as an integer. `28.13` is `2813`.
#[must_use]
pub fn mib_cents(mib: f64) -> f64 {
    (mib * 100.0).round()
}

/// Fallback and Low stay on SDR. The Deck OLED Low chain may take HDR10 when that pair is listed.
///
/// Fallback is checked first, so an edited Fallback stays locked even when its bloom fields look like Low.
/// A chain with four levels and at most 64 bins locks the same way. scRGB stays locked.
#[must_use]
pub fn post_locks_sdr(
    hdr: &genos_scene::HdrSettings,
    preset: genos_scene::LightingPreset,
    panel: DeckPanel,
    hdr10_listed: bool,
) -> bool {
    if hdr.legacy_bytes {
        return true;
    }
    let fallback = preset == genos_scene::LightingPreset::Fallback
        || (hdr.bloom_levels == 0 && matches!(hdr.exposure_mode, genos_scene::ExposureMode::Fixed));
    if fallback {
        return true;
    }
    let low = preset == genos_scene::LightingPreset::Low
        || (hdr.bloom_levels == 4 && hdr.histogram_bins <= 64);
    if low && deck_oled_hdr10(hdr.output, panel, hdr10_listed) {
        return false;
    }
    low
}

/// HDR10 when the Deck OLED lists it. scRGB stays on SDR. Desktop and the LCD stay on SDR.
#[must_use]
pub fn deck_oled_hdr10(
    output: genos_scene::OutputMode,
    panel: DeckPanel,
    hdr10_listed: bool,
) -> bool {
    panel == DeckPanel::Oled
        && hdr10_listed
        && matches!(
            output,
            genos_scene::OutputMode::Hdr10 | genos_scene::OutputMode::Auto
        )
}

/// HDR10 or scRGB keeps an encode image. Fallback, Low, legacy, Auto, and SDR do not.
///
/// This is the desktop rule. A Deck OLED Low HDR10 chain is decided by [`post_locks_sdr`].
#[must_use]
pub fn post_encode_resident(hdr: &genos_scene::HdrSettings) -> bool {
    if post_locks_sdr(
        hdr,
        genos_scene::LightingPreset::High,
        DeckPanel::Desktop,
        false,
    ) {
        return false;
    }
    matches!(
        hdr.output,
        genos_scene::OutputMode::Hdr10 | genos_scene::OutputMode::Scrgb
    )
}

/// `ceiling_mib` × 1024². The gate compares allocation bytes to this, with no rounding.
#[must_use]
pub fn mib_ceiling_bytes(mib: f64) -> f64 {
    mib * 1024.0 * 1024.0
}

/// Base divisor of the bloom pyramid. `0` stores nothing. `4` is the Low
/// pyramid (quarter resolution). Every other level count starts at half resolution.
#[must_use]
pub fn bloom_divisor(levels: u32) -> u32 {
    match levels {
        0 => 0,
        4 => 4,
        _ => 2,
    }
}

/// First downsample. Four levels average four half-resolution Karis samples
/// into a quarter-resolution mip (mode 4). Every other count is one Karis
/// sample into a half-resolution mip (mode 0).
#[must_use]
pub fn bloom_first_mode(levels: u32) -> u32 {
    if bloom_divisor(levels) == 4 {
        4
    } else {
        0
    }
}

/// Downsample and upsample modes, in dispatch order.
///
/// Length is [`bloom_passes`]. The first entry is [`bloom_first_mode`]. Each
/// later downsample is the 13-tap (mode 1). Each upsample is the 3×3 tent (mode 2).
#[must_use]
pub fn bloom_modes(levels: u32) -> Vec<u32> {
    let levels = levels.min(8);
    if levels == 0 {
        return Vec::new();
    }
    let later = usize::try_from(levels.saturating_sub(1)).unwrap_or(0);
    let mut modes = Vec::with_capacity(later.saturating_mul(2).saturating_add(1));
    modes.push(bloom_first_mode(levels));
    modes.extend(std::iter::repeat_n(1, later));
    modes.extend(std::iter::repeat_n(2, later));
    modes
}

/// The three values a look transition blends: the fixed EV100, the
/// compensation in stops, and the bloom intensity the display pass adds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HdrLook {
    pub ev100: f64,
    pub compensation: f64,
    pub bloom_intensity: f64,
}

impl HdrLook {
    /// Where `hdr` asks the look to be. Bloom that is off, or has no level, is intensity 0.
    #[must_use]
    pub fn target(hdr: &genos_scene::HdrSettings) -> Self {
        let bloom_on = hdr.bloom && hdr.bloom_levels > 0;
        Self {
            ev100: hdr.ev100,
            compensation: hdr.compensation,
            bloom_intensity: if bloom_on { hdr.bloom_intensity.max(0.0) } else { 0.0 },
        }
    }
}

/// A blended value this close to its target lands on it.
pub const LOOK_SNAP: f64 = 1.0e-4;

/// One value's step toward `target`: an exponential approach that covers 95%
/// of the distance in `transition` seconds (`1 − e^(−3·dt/transition)` of the
/// rest each step), and lands on `target` once within [`LOOK_SNAP`].
/// `transition` of 0 or less is `target`.
#[must_use]
pub fn step_look_value(current: f64, target: f64, dt: f64, transition: f64) -> f64 {
    if !matches!(transition.partial_cmp(&0.0), Some(std::cmp::Ordering::Greater)) || !current.is_finite() {
        return target;
    }
    let next = current + (target - current) * (1.0 - (-3.0 * dt.max(0.0) / transition).exp());
    if (target - next).abs() <= LOOK_SNAP {
        target
    } else {
        next
    }
}

/// The settings this frame draws with, and the look to carry to the next frame.
///
/// With `transition` 0, with `legacy_bytes`, or on the first frame (`current`
/// is `None`), the settings are `target` unchanged. Otherwise `ev100`,
/// `compensation`, and the bloom intensity are `current` moved one
/// [`step_look_value`] toward `target`. Bloom that was switched off stays on
/// while its intensity fades to 0, and bloom that was switched on rises from 0.
#[must_use]
pub fn step_look(
    current: Option<HdrLook>,
    target: &genos_scene::HdrSettings,
    dt: f64,
) -> (genos_scene::HdrSettings, HdrLook) {
    let goal = HdrLook::target(target);
    let moving = matches!(target.transition.partial_cmp(&0.0), Some(std::cmp::Ordering::Greater));
    let Some(current) = current.filter(|_| moving && !target.legacy_bytes) else {
        return (target.clone(), goal);
    };
    let step = |from: f64, to: f64| step_look_value(from, to, dt, target.transition);
    let look = HdrLook {
        ev100: step(current.ev100, goal.ev100),
        compensation: step(current.compensation, goal.compensation),
        bloom_intensity: step(current.bloom_intensity, goal.bloom_intensity),
    };
    if look == goal {
        // The blend has landed: the scene's own words, bit for bit.
        return (target.clone(), goal);
    }
    let mut drawn = target.clone();
    drawn.ev100 = look.ev100;
    drawn.compensation = look.compensation;
    if look.bloom_intensity > 0.0 && target.bloom_levels > 0 {
        drawn.bloom = true;
        drawn.bloom_intensity = look.bloom_intensity;
    } else if goal.bloom_intensity > 0.0 {
        // Rising from 0 and not above it yet.
        drawn.bloom_intensity = 0.0;
    }
    (drawn, look)
}

/// Levels the GPU actually builds. Legacy bytes, bloom off, or intensity 0 store nothing.
#[must_use]
pub fn bloom_level_count(hdr: &genos_scene::HdrSettings) -> u32 {
    let positive = matches!(
        hdr.bloom_intensity.partial_cmp(&0.0),
        Some(std::cmp::Ordering::Greater)
    );
    if hdr.legacy_bytes || !hdr.bloom || !positive {
        0
    } else {
        hdr.bloom_levels.min(8)
    }
}

/// Downsamples plus in-place upsamples. The full-resolution tent is the display pass.
#[must_use]
pub fn bloom_passes(levels: u32) -> u32 {
    if levels == 0 {
        0
    } else {
        levels.saturating_mul(2).saturating_sub(1)
    }
}

/// One stored bloom mip. `texel` is its first texel. `word` is its first uint.
/// The finest mip (`rgba`) is RGBA16F, 8 bytes a texel. Later mips are RGB16F,
/// two texels in 12 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BloomMip {
    pub width: u32,
    pub height: u32,
    pub texel: u32,
    pub word: u32,
    pub rgba: bool,
}

/// The mip pyramid for `levels`, starting at [`bloom_divisor`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BloomMips {
    pub levels: Vec<BloomMip>,
    pub texels: u32,
    /// Finest mip RGBA16F, later mips RGB16F pairs, including a pad texel on an odd count.
    pub bytes: u64,
}

fn half_dim(value: u32) -> u32 {
    (value / 2).max(1)
}

fn quarter_dim(value: u32) -> u32 {
    (value / 4).max(1)
}

/// Mip table. Level 4 (Low) starts at quarter resolution. Every other count starts at half.
#[must_use]
pub fn bloom_mips(width: u32, height: u32, levels: u32) -> BloomMips {
    let levels = levels.min(8);
    if levels == 0 || width == 0 || height == 0 {
        return BloomMips {
            levels: Vec::new(),
            texels: 0,
            bytes: 0,
        };
    }
    let mut level_w = if bloom_divisor(levels) == 4 {
        quarter_dim(width)
    } else {
        half_dim(width)
    };
    let mut level_h = if bloom_divisor(levels) == 4 {
        quarter_dim(height)
    } else {
        half_dim(height)
    };
    let mut stored = Vec::new();
    let mut cursor = 0u32;
    let mut bytes = 0u64;
    for index in 0..levels {
        let texels = level_w.saturating_mul(level_h);
        let rgba = index == 0;
        let word = u32::try_from(bytes / 4).unwrap_or(u32::MAX);
        stored.push(BloomMip {
            width: level_w,
            height: level_h,
            texel: cursor,
            word,
            rgba,
        });
        let added = if rgba {
            u64::from(texels).saturating_mul(8)
        } else {
            u64::from(texels).div_ceil(2).saturating_mul(12)
        };
        bytes = bytes.saturating_add(added);
        cursor = cursor.saturating_add(texels);
        level_w = half_dim(level_w);
        level_h = half_dim(level_h);
    }
    BloomMips {
        levels: stored,
        texels: cursor,
        bytes,
    }
}

fn meter_active(hdr: &genos_scene::HdrSettings) -> bool {
    !hdr.legacy_bytes && matches!(hdr.exposure_mode, genos_scene::ExposureMode::Auto)
}

fn meter_bins(hdr: &genos_scene::HdrSettings) -> u32 {
    if meter_active(hdr) {
        hdr.histogram_bins.clamp(1, 256)
    } else {
        0
    }
}

fn meter_slots(bins: u32) -> u32 {
    if bins == 0 {
        0
    } else if bins <= 64 {
        32
    } else if bins <= 128 {
        64
    } else {
        128
    }
}

/// Device bytes of the post chain at `width`×`height`, before driver alignment.
///
/// Scene is RGBA16F. The finest bloom mip is RGBA16F. Later mips are RGB16F,
/// two texels per 12 bytes. The encode image is 12 bytes a pixel (RGBA16F
/// codes, then BGRA) only when `encode_full`. There is no lattice buffer.
/// Empty bindings name the params buffer, already counted in `params_bytes`.
/// The meter is empty unless exposure is auto. [`post_device_bytes`] accepts a buffer whose
/// `VkMemoryRequirements.size` is this logical size, or that size rounded up
/// to the alignment Vulkan reported for the same buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostChain {
    pub scene_bytes: u64,
    pub bloom_bytes: u64,
    pub encode_bytes: u64,
    pub lut_bytes: u64,
    pub params_bytes: u64,
    pub meter_bytes: u64,
    pub meter_host_bytes: u64,
    pub bytes: u64,
    pub passes: u32,
    pub base_w: u32,
    pub base_h: u32,
    pub coarse_w: u32,
    pub coarse_h: u32,
    pub bins: u32,
    pub slots: u32,
    pub divisor: u32,
}

impl PostChain {
    /// The chain in MiB.
    #[must_use]
    pub fn mib(&self) -> f64 {
        bytes_to_mib(self.bytes)
    }
}

/// `VkMemoryRequirements.size`. `align` of 0 or 1 leaves `size` unchanged.
/// A zero `size` stays zero: that buffer was not created.
#[must_use]
pub fn align_device_bytes(size: u64, align: u64) -> u64 {
    if size == 0 || align <= 1 {
        return size;
    }
    let rem = size % align;
    if rem == 0 {
        size
    } else {
        size.saturating_add(align.saturating_sub(rem))
    }
}

/// One allocated post buffer: `VkMemoryRequirements.size` and its alignment.
#[derive(Clone, Copy, Debug)]
pub struct PostBuffer {
    pub size: u64,
    pub align: u64,
}

/// The post buffers that are live after layout. `scene_host` is the readback copy and must be empty.
#[derive(Clone, Copy, Debug)]
pub struct PostDevice {
    pub scene: PostBuffer,
    pub scene_host: PostBuffer,
    pub bloom: PostBuffer,
    pub encode: PostBuffer,
    pub lut: PostBuffer,
    pub params: PostBuffer,
    pub meter: PostBuffer,
    pub meter_host: PostBuffer,
}

/// `size` is the logical byte count, or that count rounded up to `align`.
///
/// Alignment is the offset requirement. Lavapipe reports an alignment of 64
/// and a size equal to the request. A 4070 reports the size rounded to 16.
#[must_use]
pub fn device_size_matches(logical: u64, buffer: PostBuffer) -> bool {
    if logical == 0 {
        return buffer.size == 0;
    }
    buffer.size == logical || buffer.size == align_device_bytes(logical, buffer.align)
}

/// Sum of `VkMemoryRequirements.size` when every buffer matches [`device_size_matches`].
#[must_use]
pub fn post_device_bytes(chain: &PostChain, device: PostDevice) -> Option<u64> {
    let matched = device_size_matches(chain.scene_bytes, device.scene)
        && device_size_matches(0, device.scene_host)
        && device_size_matches(chain.bloom_bytes, device.bloom)
        && device_size_matches(chain.encode_bytes, device.encode)
        && device_size_matches(chain.lut_bytes, device.lut)
        && device_size_matches(chain.params_bytes, device.params)
        && device_size_matches(chain.meter_bytes, device.meter)
        && device_size_matches(chain.meter_host_bytes, device.meter_host);
    if !matched {
        return None;
    }
    Some(
        device
            .scene
            .size
            .saturating_add(device.scene_host.size)
            .saturating_add(device.bloom.size)
            .saturating_add(device.encode.size)
            .saturating_add(device.lut.size)
            .saturating_add(device.params.size)
            .saturating_add(device.meter.size)
            .saturating_add(device.meter_host.size),
    )
}

/// Byte sizes the allocator uses. Host scene memory is not included: it is allocated for a readback and freed.
#[must_use]
pub fn post_chain(
    width: u32,
    height: u32,
    hdr: &genos_scene::HdrSettings,
    encode_full: bool,
) -> PostChain {
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    let scene_bytes = pixels.saturating_mul(8);
    let levels = bloom_level_count(hdr);
    let mips = bloom_mips(width, height, levels);
    let bloom_bytes = if levels == 0 { 0 } else { mips.bytes };
    // RGBA16F codes plus one BGRA word. The fp16 region is the scRGB image.
    let encode_bytes = if encode_full { pixels.saturating_mul(12) } else { 0 };
    let bins = meter_bins(hdr);
    let slots = meter_slots(bins);
    let (meter_bytes, meter_host_bytes) = if bins == 0 {
        (0, 0)
    } else {
        let header = u64::from(bins.saturating_add(4)).saturating_mul(4);
        let device = header.saturating_add(u64::from(slots).saturating_mul(8));
        (device, header)
    };
    let params_bytes = 32;
    // AgX is evaluated in the shader. There is no lattice buffer and no stand-in.
    let lut_bytes = 0;
    let (base_w, base_h) = mips
        .levels
        .first()
        .map_or((0, 0), |mip| (mip.width, mip.height));
    let (coarse_w, coarse_h) = mips
        .levels
        .last()
        .map_or((0, 0), |mip| (mip.width, mip.height));
    let bytes = scene_bytes
        .saturating_add(bloom_bytes)
        .saturating_add(encode_bytes)
        .saturating_add(lut_bytes)
        .saturating_add(params_bytes)
        .saturating_add(meter_bytes)
        .saturating_add(meter_host_bytes);
    PostChain {
        scene_bytes,
        bloom_bytes,
        encode_bytes,
        lut_bytes,
        params_bytes,
        meter_bytes,
        meter_host_bytes,
        bytes,
        passes: bloom_passes(levels),
        base_w,
        base_h,
        coarse_w,
        coarse_h,
        bins,
        slots,
        divisor: bloom_divisor(levels),
    }
}

fn mix_tag(sig: u64, value: u64) -> u64 {
    sig.wrapping_mul(0x1000_0000_01b3).wrapping_add(value)
}

/// Changes when the post allocation must be rebuilt.
#[must_use]
pub fn post_signature(
    hdr: &genos_scene::HdrSettings,
    encode_full: bool,
    bloom_probe: bool,
) -> u64 {
    let exposure = match hdr.exposure_mode {
        genos_scene::ExposureMode::Auto => 1,
        genos_scene::ExposureMode::Camera => 2,
        genos_scene::ExposureMode::Fixed => 3,
    };
    let output = match hdr.output {
        genos_scene::OutputMode::Auto => 1,
        genos_scene::OutputMode::Sdr => 2,
        genos_scene::OutputMode::Hdr10 => 3,
        genos_scene::OutputMode::Scrgb => 4,
    };
    let mut sig = mix_tag(0, u64::from(bloom_level_count(hdr)));
    sig = mix_tag(sig, u64::from(hdr.histogram_bins));
    sig = mix_tag(sig, exposure);
    sig = mix_tag(sig, output);
    sig = mix_tag(sig, u64::from(hdr.legacy_bytes));
    sig = mix_tag(sig, u64::from(encode_full));
    mix_tag(sig, u64::from(bloom_probe))
}

/// IEEE binary16 to binary32. Used when a picture readback unpacks the scene image.
#[must_use]
pub fn f32_from_f16(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exp = u32::from((bits >> 10) & 0x1f);
    let frac = u32::from(bits & 0x03ff);
    let out = if exp == 0 {
        if frac == 0 {
            sign
        } else {
            let mut mantissa = frac;
            let mut exponent: i32 = 113;
            while mantissa & 0x0400 == 0 {
                mantissa <<= 1;
                exponent -= 1;
            }
            mantissa &= 0x03ff;
            let exp_bits = u32::try_from(exponent).unwrap_or(0);
            sign | (exp_bits << 23) | (mantissa << 13)
        }
    } else if exp == 31 {
        sign | (0xff << 23) | (frac << 13)
    } else {
        sign | ((exp + (127 - 15)) << 23) | (frac << 13)
    };
    f32::from_bits(out)
}

fn half_at(raw: &[u8], byte: usize) -> f32 {
    let lo = raw.get(byte).copied().unwrap_or(0);
    let hi = raw.get(byte.saturating_add(1)).copied().unwrap_or(0);
    f32_from_f16(u16::from_le_bytes([lo, hi]))
}

/// One RGBA16F bloom texel. The finest mip is stored this way.
fn rgba_texel(raw: &[u8], local: usize) -> [f32; 3] {
    let base = local.saturating_mul(8);
    [
        half_at(raw, base),
        half_at(raw, base.saturating_add(2)),
        half_at(raw, base.saturating_add(4)),
    ]
}

fn f16_pair(raw: &[u8], word: usize) -> [f32; 2] {
    let base = word.saturating_mul(4);
    let lo = u16::from_le_bytes([
        raw.get(base).copied().unwrap_or(0),
        raw.get(base.saturating_add(1)).copied().unwrap_or(0),
    ]);
    let hi = u16::from_le_bytes([
        raw.get(base.saturating_add(2)).copied().unwrap_or(0),
        raw.get(base.saturating_add(3)).copied().unwrap_or(0),
    ]);
    [f32_from_f16(lo), f32_from_f16(hi)]
}

/// RGBA32F texels from an RGBA16F buffer. `w` is the eye distance.
#[must_use]
pub fn rgba_f32_from_rgba16f(raw: &[u8], pixels: usize) -> Vec<f32> {
    let mut out = vec![0.0_f32; pixels.saturating_mul(4)];
    for index in 0..pixels {
        let rg = f16_pair(raw, index.saturating_mul(2));
        let ba = f16_pair(raw, index.saturating_mul(2).saturating_add(1));
        let slot = index.saturating_mul(4);
        if let Some(r) = out.get_mut(slot) {
            *r = rg[0];
        }
        if let Some(g) = out.get_mut(slot.saturating_add(1)) {
            *g = rg[1];
        }
        if let Some(b) = out.get_mut(slot.saturating_add(2)) {
            *b = ba[0];
        }
        if let Some(a) = out.get_mut(slot.saturating_add(3)) {
            *a = ba[1];
        }
    }
    out
}

/// Full-resolution bloom from the finest stored mip. The tent is [`bloom_upsample`].
#[must_use]
pub fn bloom_rgba_from_chain(raw: &[u8], width: u32, height: u32, levels: u32) -> Vec<f32> {
    let mips = bloom_mips(width, height, levels);
    let Some(finest) = mips.levels.first() else {
        return Vec::new();
    };
    let texels = usize::try_from(finest.width.saturating_mul(finest.height)).unwrap_or(0);
    let bytes = texels.saturating_mul(8);
    if texels == 0 || raw.len() < bytes {
        return Vec::new();
    }
    let dst_w = usize::try_from(width).unwrap_or(0);
    let dst_h = usize::try_from(height).unwrap_or(0);
    let src_w = usize::try_from(finest.width).unwrap_or(0);
    let src_h = usize::try_from(finest.height).unwrap_or(0);
    let mut planes = [Vec::new(), Vec::new(), Vec::new()];
    for index in 0..texels {
        let rgb = rgba_texel(raw, index);
        planes[0].push(f64::from(rgb[0]));
        planes[1].push(f64::from(rgb[1]));
        planes[2].push(f64::from(rgb[2]));
    }
    let mut out = vec![0.0_f32; dst_w.saturating_mul(dst_h).saturating_mul(4)];
    for (channel, plane) in planes.iter().enumerate() {
        let up = bloom_upsample(
            &Image {
                pixels: plane.clone(),
                width: src_w,
                height: src_h,
            },
            dst_w,
            dst_h,
        );
        for (index, sample) in up.pixels.iter().enumerate() {
            let slot = index.saturating_mul(4).saturating_add(channel);
            if let Some(dst) = out.get_mut(slot) {
                *dst = narrow_f32(*sample);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_cut_starts_exposure_under_the_new_view_and_never_over_it() {
        // Dark corner (scale 3.0) to a sunlit hall (target 0.7).
        let before = 3.0;
        let target = 0.7;
        let mut left = EXPOSURE_CUT_FRAMES;
        let mut shown = Vec::new();
        while left > 0 {
            shown.push(cut_exposure(left, before, target));
            left -= 1;
        }
        // While it waits for the meter it is dimmer than before the cut.
        assert!(shown[..shown.len() - 1].iter().all(|s| *s < before * 0.5));
        // Then it starts one stop under the new view, and adapts up from there.
        let start = shown[shown.len() - 1];
        assert!((start - target * 0.5).abs() < 1.0e-9);
        let mut scale = start;
        for _ in 0..600 {
            scale = step_exposure(scale, target, 1.0 / 60.0, 0.40, 0.80);
            assert!(scale <= target + 1.0e-6, "exposure rose past the target: {scale}");
        }
        assert!((scale - target).abs() < 0.01);
    }

    #[test]
    fn a_cut_into_the_same_light_goes_back_to_the_exposure_before_it() {
        // A scroll-zoom notch: the same room, metered a little brighter.
        let before = 2.0;
        let target = 2.6;
        let mut left = EXPOSURE_CUT_FRAMES;
        let mut shown = Vec::new();
        while left > 0 {
            shown.push(cut_exposure(left, before, target));
            left -= 1;
        }
        assert_eq!(shown[shown.len() - 1], before);
    }

    #[test]
    fn the_agx_lattice_is_agx_rec709() {
        let lo = agx_lut_linear(0);
        let hi = agx_lut_linear(AGX_LUT_N - 1);
        let corner = agx_lut_texel(0, 0, 0);
        let expect = agx_rec709([lo, lo, lo]);
        let err = (corner[0] - expect[0]).abs()
            + (corner[1] - expect[1]).abs()
            + (corner[2] - expect[2]).abs();
        assert!(err < 1.0e-12);
        let top = agx_lut_texel(AGX_LUT_N - 1, AGX_LUT_N - 1, AGX_LUT_N - 1);
        let expect_hi = agx_rec709([hi, hi, hi]);
        let err_hi = (top[1] - expect_hi[1]).abs();
        assert!(err_hi < 1.0e-9);
        assert_eq!(agx_lut_words().len(), AGX_LUT_N * AGX_LUT_N * AGX_LUT_N * 4);
        assert!(aces2_rec709([1.0, 1.0, 1.0]).is_none());
    }

    fn look_settings() -> genos_scene::HdrSettings {
        let mut hdr = genos_scene::HdrSettings::for_preset(genos_scene::LightingPreset::High);
        hdr.exposure_mode = genos_scene::ExposureMode::Fixed;
        hdr
    }

    /// The settings of each frame at 1/60 s, up to the frame that draws `target`.
    /// A blend that never lands returns 10 000 frames, and the caller's checks fail.
    fn run_look(from: &genos_scene::HdrSettings, target: &genos_scene::HdrSettings) -> Vec<genos_scene::HdrSettings> {
        let mut look = Some(HdrLook::target(from));
        let mut frames = Vec::new();
        for _ in 0..10_000 {
            let (drawn, next) = step_look(look, target, 1.0 / 60.0);
            look = Some(next);
            let landed = drawn == *target;
            frames.push(drawn);
            if landed {
                break;
            }
        }
        frames
    }

    #[test]
    fn a_look_change_blends_and_lands_on_the_target() {
        let from = look_settings();
        let mut target = from.clone();
        target.transition = 1.0;
        target.compensation = -2.0;
        target.ev100 = 4.0;
        target.bloom_intensity = 0.25;
        let frames = run_look(&from, &target);
        // The first frame has left the old look and is nowhere near the new one.
        assert!(frames[0].compensation < 0.0 && frames[0].compensation > -0.2);
        assert!(frames[0].ev100 > 0.0 && frames[0].ev100 < 0.4);
        assert!(frames[0].bloom_intensity > 0.05 && frames[0].bloom_intensity < 0.07);
        // No frame moves a value away from the target or past it.
        let mut last = from.clone();
        for frame in &frames {
            assert!(frame.compensation <= last.compensation && frame.compensation >= -2.0);
            assert!(frame.ev100 >= last.ev100 && frame.ev100 <= 4.0);
            assert!(frame.bloom_intensity >= last.bloom_intensity && frame.bloom_intensity <= 0.25);
            assert!(frame.bloom);
            last = frame.clone();
        }
        // 95% of the way after `transition` seconds: 60 frames.
        let at = &frames[59];
        assert!((at.compensation - -2.0 * (1.0 - (-3.0_f64).exp())).abs() < 1.0e-9);
        assert!((at.ev100 - 4.0 * (1.0 - (-3.0_f64).exp())).abs() < 1.0e-9);
        // The last frame is the target, bit for bit, within a few transitions.
        assert_eq!(frames.last(), Some(&target));
        assert!(frames.len() > 60 && frames.len() < 60 * 5, "{}", frames.len());
        // A step is the same fraction of what is left, whatever the distance.
        let half = step_look_value(0.0, 8.0, 0.5, 1.0);
        assert!((half - 8.0 * (1.0 - (-1.5_f64).exp())).abs() < 1.0e-12);
        assert_eq!(step_look_value(7.999_95, 8.0, 1.0 / 60.0, 1.0).to_bits(), 8.0_f64.to_bits());
    }

    #[test]
    fn zero_transition_steps_at_once() {
        let from = look_settings();
        let mut target = from.clone();
        target.compensation = -2.0;
        target.ev100 = 4.0;
        target.bloom = false;
        let (drawn, look) = step_look(Some(HdrLook::target(&from)), &target, 1.0 / 60.0);
        assert_eq!(drawn, target);
        assert_eq!(look, HdrLook::target(&target));
        // The first frame has nothing to blend from.
        target.transition = 3.0;
        let (drawn, look) = step_look(None, &target, 1.0 / 60.0);
        assert_eq!(drawn, target);
        assert_eq!(look.bloom_intensity.to_bits(), 0.0_f64.to_bits());
        // Legacy bytes never blend.
        let mut legacy = genos_scene::HdrSettings::legacy_bytes();
        legacy.transition = 3.0;
        legacy.compensation = 1.0;
        let (drawn, _) = step_look(Some(HdrLook::target(&from)), &legacy, 1.0 / 60.0);
        assert_eq!(drawn, legacy);
        assert_eq!(step_look_value(1.0, 5.0, 1.0 / 60.0, 0.0).to_bits(), 5.0_f64.to_bits());
        assert_eq!(step_look_value(1.0, 5.0, 1.0 / 60.0, -1.0).to_bits(), 5.0_f64.to_bits());
        assert_eq!(step_look_value(1.0, 5.0, 1.0 / 60.0, f64::NAN).to_bits(), 5.0_f64.to_bits());
    }

    #[test]
    fn bloom_fades_out_before_the_pass_stops_and_fades_in_from_zero() {
        let mut on = look_settings();
        on.transition = 0.5;
        let mut off = on.clone();
        off.bloom = false;

        let frames = run_look(&on, &off);
        assert!(frames.len() > 30);
        let mut last = on.bloom_intensity;
        for frame in &frames[..frames.len() - 1] {
            // The pass still runs, at a falling intensity.
            assert!(frame.bloom);
            assert_eq!(bloom_level_count(frame), on.bloom_levels);
            assert!(frame.bloom_intensity < last && frame.bloom_intensity > 0.0);
            last = frame.bloom_intensity;
        }
        assert!(last <= LOOK_SNAP * 1.2, "{last}");
        assert_eq!(frames.last(), Some(&off));
        assert_eq!(frames.last().map(bloom_level_count), Some(0));

        let frames = run_look(&off, &on);
        assert!(frames[0].bloom && frames[0].bloom_intensity > 0.0);
        assert!(frames[0].bloom_intensity < on.bloom_intensity * 0.2);
        assert!(frames.windows(2).all(|pair| pair[0].bloom_intensity < pair[1].bloom_intensity));
        assert_eq!(frames.last(), Some(&on));
    }

    #[test]
    fn pack_f32_is_round_to_nearest_even() {
        assert_eq!(pack_f32(0.0).to_bits(), 0x0000_0000);
        assert_eq!(pack_f32(-0.0).to_bits(), 0x8000_0000);
        assert_eq!(pack_f32(1.0).to_bits(), 0x3f80_0000);
        assert_eq!(pack_f32(0.05).to_bits(), 0x3d4c_cccd);
        assert_eq!(pack_f32(203.0).to_bits(), 0x434b_0000);
        assert_eq!(pack_f32(1000.0).to_bits(), 0x447a_0000);
        assert_eq!(pack_f32(1.0 / 1.2).to_bits(), 0x3f55_5555);
        assert_eq!(pack_f32(1.0 / 60.0).to_bits(), 0x3c88_8889);
        assert!(pack_f32(f64::NAN).is_nan());
        assert_eq!(pack_f32(f64::INFINITY).to_bits(), 0x7f80_0000);
    }

    /// A frame of `dark` pixels at luminance `low` and `bright` at `high`.
    fn split_counts(dark: usize, low: f64, bright: usize, high: f64) -> Vec<u32> {
        let mut samples = vec![low; dark];
        samples.extend(std::iter::repeat_n(high, bright));
        histogram_counts(&samples, 256)
    }

    #[test]
    fn auto_exposure_in_shadow_with_sun_in_view_holds_back_from_the_mean() {
        // Most of the view in shadow, a fifth of it sunlit 6 stops brighter.
        let counts = split_counts(800, 0.02, 200, 0.02 * 64.0);
        let metered = histogram_ev100_from_counts(&counts);
        let partial = auto_ev100(&counts, 0.7, 0.98, 3.0);
        let full = auto_ev100(&counts, 1.0, 0.98, 3.0);
        let held = auto_ev100(&counts, 0.0, 0.98, 3.0);
        assert!((full - metered).abs() < 1.0e-12, "strength 1 is the plain meter");
        assert!(partial > metered + 0.5, "exposure opens less: {partial} vs {metered}");
        assert!(held > partial, "strength 0 holds the highlight key");
        // At strength 0 the sunlit pixels sit 3 stops above where the mean goes.
        let sun_log2 = (0.02_f64 * 64.0).log2();
        assert!((held - (sun_log2 + 3.0 - 3.0)).abs() < 0.2, "{held}");
    }

    #[test]
    fn auto_exposure_in_an_evenly_dark_room_adapts_fully() {
        let counts = split_counts(900, 0.002, 100, 0.004);
        let metered = histogram_ev100_from_counts(&counts);
        assert!((auto_ev100(&counts, 0.7, 0.98, 3.0) - metered).abs() < 1.0e-12);
        assert_eq!(auto_ev100(&[], 0.7, 0.98, 3.0), 0.0);
    }

    /// Stepping from the neutral point's light into shade a few stops darker
    /// moves exposure only `strength` of the way; the limits hold it within
    /// their stops of the neutral point; and the highlight key still caps how
    /// far exposure opens.
    #[test]
    fn auto_exposure_moves_a_share_of_the_way_from_its_neutral_point_and_no_further_than_its_limits() {
        let shade = split_counts(900, 0.002, 100, 0.004);
        let metered = histogram_ev100_from_counts(&shade);
        let anchor = metered + 3.0;
        let ev = auto_ev100_anchored(&shade, 0.15, 0.0, 0.98, 100.0, anchor);
        assert!((ev - (anchor - 0.15 * 3.0)).abs() < 1.0e-9, "ev {ev}, anchor {anchor}, metered {metered}");
        // With a knee, a small difference moves exposure far less than a large one.
        assert!(adapt_share(1.0, 0.7, 4.0) < 0.05 && adapt_share(7.0, 0.7, 4.0) > 0.5);
        // From a neutral point 6 stops over the meter, a limit of 2 stops
        // holds exposure 2 under it; with no limit it follows the share.
        let neutral = metered + 6.0;
        let held = auto_ev100_neutral(&shade, 1.0, 0.0, 0.98, 100.0, neutral, 2.0, 2.0);
        assert!((held - (neutral - 2.0)).abs() < 1.0e-9, "held {held}, neutral {neutral}");
        let free = auto_ev100_neutral(&shade, 1.0, 0.0, 0.98, 100.0, neutral, 0.0, 0.0);
        assert!((free - metered).abs() < 1.0e-9, "free {free}, metered {metered}");
        // A bright view closes no more than the limit over the neutral point.
        let closed = auto_ev100_neutral(&shade, 1.0, 0.0, 0.98, 100.0, metered - 6.0, 2.0, 1.5);
        assert!((closed - (metered - 6.0 + 1.5)).abs() < 1.0e-9, "closed {closed}");
        // With the key 2 stops above mid-grey, exposure opens no further than it.
        let key_capped = auto_ev100_anchored(&shade, 1.0, 0.0, 0.98, 2.0, metered - 10.0);
        let high = histogram_percentile_log2(&shade, 0.98).unwrap_or(f64::NAN);
        assert!((key_capped - metered.max(high + 1.0)).abs() < 1.0e-9, "{key_capped} {metered} {high}");
    }

    #[test]
    fn histogram_ev100_from_counts_matches_the_sample_meter() {
        let samples = [0.18_f64, 0.18, 0.01, 12.5, 0.0, 4.0];
        for bins in [1_usize, 64, 128, 256, 4096] {
            let from_samples = histogram_ev100_bins(&samples, bins);
            let from_counts = histogram_ev100_from_counts(&histogram_counts(&samples, bins));
            assert!((from_samples - from_counts).abs() < 1.0e-12);
        }
        assert_eq!(histogram_ev100_from_counts(&[]), 0.0);
        assert_eq!(histogram_ev100_from_counts(&[0, 0, 0]), 0.0);
    }

    #[test]
    fn scalar_curves_are_genos_math() {
        let ev: fn(f64) -> f64 = ev100_from_luminance;
        let math_ev: fn(f64) -> f64 = genos_math::tonemap::ev100_from_luminance;
        assert!(std::ptr::fn_addr_eq(ev, math_ev));
        let exposure: fn(f64) -> f64 = exposure_from_ev100;
        let math_exposure: fn(f64) -> f64 = genos_math::tonemap::exposure_from_ev100;
        assert!(std::ptr::fn_addr_eq(exposure, math_exposure));
        let camera: fn(f64, f64, f64) -> f64 = camera_ev100;
        let math_camera: fn(f64, f64, f64) -> f64 = genos_math::tonemap::camera_ev100;
        assert!(std::ptr::fn_addr_eq(camera, math_camera));
        let compensation: fn(f64, f64) -> f64 = exposure_with_compensation;
        let math_compensation: fn(f64, f64) -> f64 = genos_math::tonemap::exposure_with_compensation;
        assert!(std::ptr::fn_addr_eq(compensation, math_compensation));
        let step: fn(f64, f64, f64, f64, f64) -> f64 = step_exposure;
        let math_step: fn(f64, f64, f64, f64, f64) -> f64 = genos_math::tonemap::step_exposure;
        assert!(std::ptr::fn_addr_eq(step, math_step));
        let karis: fn(f64) -> f64 = karis_weight;
        let math_karis: fn(f64) -> f64 = genos_math::tonemap::karis_weight;
        assert!(std::ptr::fn_addr_eq(karis, math_karis));
        let pq: fn(f64) -> f64 = pq_st2084;
        let math_pq: fn(f64) -> f64 = genos_math::tonemap::pq_st2084;
        assert!(std::ptr::fn_addr_eq(pq, math_pq));
        let nits: fn(f64, f64) -> f64 = nits_from_display;
        let math_nits: fn(f64, f64) -> f64 = genos_math::tonemap::nits_from_display;
        assert!(std::ptr::fn_addr_eq(nits, math_nits));
        assert_eq!(
            GRAPHICS_WHITE_NITS.to_bits(),
            genos_math::tonemap::GRAPHICS_WHITE_NITS.to_bits()
        );
        assert_eq!(
            HDR_PEAK_NITS.to_bits(),
            genos_math::tonemap::HDR_PEAK_NITS.to_bits()
        );
        assert_eq!(
            SCRGB_NITS_PER_CODE.to_bits(),
            genos_math::tonemap::SCRGB_NITS_PER_CODE.to_bits()
        );
    }

    /// `AgX_LUT_Gen` sRGB-cube samples. The per-channel curve is `agx_curve`.
    #[test]
    fn agx_rec709_matches_the_published_cube_samples() {
        let samples = [
            ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
            (
                [0.18, 0.18, 0.18],
                [
                    0.489_437_089_573_878_3,
                    0.489_437_089_573_878_3,
                    0.489_437_089_573_878_3,
                ],
            ),
            (
                [1.0, 1.0, 1.0],
                [
                    0.783_034_430_557_485_1,
                    0.783_034_430_557_484_8,
                    0.783_034_430_557_484_9,
                ],
            ),
            (
                [1.0, 0.0, 0.0],
                [
                    0.865_962_537_870_047_6,
                    0.264_522_664_434_557_24,
                    0.177_858_573_873_015_76,
                ],
            ),
            (
                [16.0, 16.0, 16.0],
                [
                    0.999_184_949_265_366_5,
                    0.999_184_949_265_366_4,
                    0.999_184_949_265_366_3,
                ],
            ),
        ];
        for (scene, want) in samples {
            let got = agx_rec709(scene);
            for (left, right) in got.iter().zip(want.iter()) {
                assert!((left - right).abs() < 1.0e-9, "{scene:?} -> {got:?}");
            }
            assert!(got.iter().all(|channel| channel.is_finite()));
        }
    }

    #[test]
    fn post_chain_at_1440p_is_under_the_exact_byte_ceilings() {
        let width = 2560u32;
        let height = 1440u32;
        let fallback = genos_scene::HdrSettings::for_preset(genos_scene::LightingPreset::Fallback);
        let low = genos_scene::HdrSettings::for_preset(genos_scene::LightingPreset::Low);
        let medium = genos_scene::HdrSettings::for_preset(genos_scene::LightingPreset::Medium);
        let high = genos_scene::HdrSettings::for_preset(genos_scene::LightingPreset::High);
        let ultra = genos_scene::HdrSettings::ultra();
        let cases = [
            (&fallback, 28.13, 29_491_232_u64, 0, 0, 0),
            (&low, 37.46, 31_788_832, 7, 640, 80),
            (&medium, 37.49, 38_701_600, 9, 1280, 80),
            (&high, 37.50, 38_708_416, 11, 1280, 40),
            (&ultra, 37.50, 38_709_736, 13, 1280, 20),
        ];
        for (hdr, mib, bytes, passes, base, coarse) in cases {
            let chain = post_chain(width, height, hdr, false);
            assert_eq!(chain.bytes, bytes);
            assert!(
                u64_to_f64(chain.bytes) <= mib_ceiling_bytes(mib),
                "{mib} {}",
                chain.bytes
            );
            assert_eq!(chain.passes, passes);
            assert_eq!(chain.base_w, base);
            assert_eq!(chain.coarse_w, coarse);
        }
        assert_eq!(post_chain(width, height, &fallback, false).encode_bytes, 0);
        assert_eq!(post_chain(width, height, &fallback, false).bloom_bytes, 0);
        assert_eq!(post_chain(width, height, &fallback, false).meter_bytes, 0);
        assert_eq!(post_chain(width, height, &high, false).lut_bytes, 0);
        let pixels = u64::from(width) * u64::from(height);
        let mut high_hdr = high.clone();
        high_hdr.output = genos_scene::OutputMode::Hdr10;
        let mut ultra_hdr = ultra.clone();
        ultra_hdr.output = genos_scene::OutputMode::Scrgb;
        let mut medium_hdr = medium.clone();
        medium_hdr.output = genos_scene::OutputMode::Scrgb;
        assert!(post_encode_resident(&high_hdr));
        assert!(!post_encode_resident(&low));
        let high_chain = post_chain(width, height, &high_hdr, true);
        let ultra_chain = post_chain(width, height, &ultra_hdr, true);
        let medium_chain = post_chain(width, height, &medium_hdr, true);
        assert_eq!(high_chain.encode_bytes, pixels * 12);
        assert_eq!(high_chain.bytes, 82_945_216);
        assert_eq!(ultra_chain.bytes, 82_946_536);
        assert_eq!(medium_chain.bytes, 82_938_400);
        assert!(u64_to_f64(medium_chain.bytes) <= mib_ceiling_bytes(79.68));
        assert!(u64_to_f64(high_chain.bytes) <= mib_ceiling_bytes(79.69));
        assert!(u64_to_f64(ultra_chain.bytes) <= mib_ceiling_bytes(79.69));
        let ultra_mips = bloom_mips(width, height, 7);
        let last = ultra_mips.levels.last().copied().unwrap_or(BloomMip {
            width: 0,
            height: 0,
            texel: 0,
            word: 0,
            rgba: false,
        });
        assert_eq!(last.width, 20);
        assert_eq!(last.height, 11);
        assert!(!last.rgba);
        assert_eq!(u64::from(last.width) * u64::from(last.height) * 6, 1_320);
        let finest = ultra_mips.levels.first().copied().unwrap_or(BloomMip {
            width: 0,
            height: 0,
            texel: 0,
            word: 0,
            rgba: false,
        });
        assert!(finest.rgba);
        assert_eq!(finest.word, 0);
        assert!(post_chain(width, height, &low, false).bytes
            < post_chain(width, height, &medium, false).bytes);
        assert!(post_chain(width, height, &medium, false).passes
            < post_chain(width, height, &high, false).passes);
        assert_eq!(f32_from_f16(0x3c00).to_bits(), 1.0_f32.to_bits());
        assert_eq!(f32_from_f16(0x7bff).to_bits(), 65504.0_f32.to_bits());
    }

    #[test]
    fn device_size_is_the_request_or_that_request_rounded_to_its_alignment() {
        let chain = post_chain(2560, 1440, &genos_scene::HdrSettings::ultra(), false);
        assert_eq!(
            align_device_bytes(chain.bloom_bytes, 16),
            chain.bloom_bytes + 8
        );
        let reported = |align, bloom_size, bloom_align| PostDevice {
            scene: PostBuffer {
                size: chain.scene_bytes,
                align,
            },
            scene_host: PostBuffer { size: 0, align: 0 },
            bloom: PostBuffer {
                size: bloom_size,
                align: bloom_align,
            },
            encode: PostBuffer {
                size: chain.encode_bytes,
                align,
            },
            lut: PostBuffer {
                size: chain.lut_bytes,
                align,
            },
            params: PostBuffer {
                size: chain.params_bytes,
                align,
            },
            meter: PostBuffer {
                size: chain.meter_bytes,
                align,
            },
            meter_host: PostBuffer {
                size: chain.meter_host_bytes,
                align,
            },
        };
        let nvidia = post_device_bytes(&chain, reported(16, chain.bloom_bytes + 8, 16)).unwrap_or(0);
        assert_eq!(nvidia, chain.bytes + 8);
        assert!(u64_to_f64(nvidia) <= mib_ceiling_bytes(37.50));
        // Alignment 64 with the size left at the request. Rounding the request
        // up to that alignment would invent bytes the device did not allocate.
        let same = post_device_bytes(&chain, reported(64, chain.bloom_bytes, 64)).unwrap_or(0);
        assert_eq!(same, chain.bytes);
        assert_eq!(
            post_device_bytes(&chain, reported(16, chain.bloom_bytes + 8, 8)),
            None
        );
    }

    /// Low's quarter-resolution chain. A half-resolution first mip, or a Karis
    /// mode of 0, is the pyramid that missed 0.80 ms.
    #[test]
    fn low_bloom_stays_on_the_quarter_resolution_chain() {
        let low = genos_scene::HdrSettings::for_preset(genos_scene::LightingPreset::Low);
        let chain = post_chain(2560, 1440, &low, false);
        assert_eq!(low.bloom_levels, 4);
        assert_eq!(chain.divisor, 4);
        assert_eq!(chain.passes, 7);
        assert_eq!(chain.base_w, 640);
        assert_eq!(chain.base_h, 360);
        assert_eq!(chain.coarse_w, 80);
        assert_eq!(chain.coarse_h, 45);
        assert_eq!(bloom_modes(4), vec![4, 1, 1, 1, 2, 2, 2]);
        assert_eq!(bloom_modes(4).len(), usize::try_from(chain.passes).unwrap_or(0));
        let mips = bloom_mips(2560, 1440, 4);
        assert_eq!(mips.levels.len(), 4);
        assert_eq!(
            mips.levels.iter().map(|mip| mip.width).collect::<Vec<_>>(),
            vec![640, 320, 160, 80]
        );
        assert!(mips.levels.first().is_some_and(|mip| mip.rgba));
        for levels in [5_u32, 6, 7] {
            assert_eq!(bloom_divisor(levels), 2);
            assert_eq!(bloom_first_mode(levels), 0);
            let modes = bloom_modes(levels);
            assert_eq!(modes.first().copied(), Some(0));
            assert_eq!(modes.len(), usize::try_from(bloom_passes(levels)).unwrap_or(0));
            assert_eq!(
                bloom_mips(2560, 1440, levels)
                    .levels
                    .first()
                    .map(|mip| mip.width),
                Some(1280)
            );
        }
    }

    #[test]
    fn deck_oled_low_may_take_listed_hdr10() {
        let mut low = genos_scene::HdrSettings::for_preset(genos_scene::LightingPreset::Low);
        low.output = genos_scene::OutputMode::Hdr10;
        let preset = genos_scene::LightingPreset::Low;
        assert!(post_locks_sdr(&low, preset, DeckPanel::Desktop, true));
        assert!(post_locks_sdr(&low, preset, DeckPanel::Lcd, true));
        assert!(!post_locks_sdr(&low, preset, DeckPanel::Oled, true));
        assert!(post_locks_sdr(&low, preset, DeckPanel::Oled, false));
        low.output = genos_scene::OutputMode::Scrgb;
        assert!(post_locks_sdr(&low, preset, DeckPanel::Oled, true));
        low.output = genos_scene::OutputMode::Auto;
        assert!(!post_locks_sdr(&low, preset, DeckPanel::Oled, true));
        assert_eq!(deck_panel_from_product("Galileo"), DeckPanel::Oled);
        assert_eq!(deck_panel_from_product("Jupiter"), DeckPanel::Lcd);
        assert_eq!(deck_panel_from_product("  "), DeckPanel::Desktop);
        let mut edited = genos_scene::HdrSettings::for_preset(genos_scene::LightingPreset::Fallback);
        edited.bloom_levels = 4;
        edited.histogram_bins = 64;
        edited.output = genos_scene::OutputMode::Hdr10;
        assert!(post_locks_sdr(
            &edited,
            genos_scene::LightingPreset::Fallback,
            DeckPanel::Oled,
            true,
        ));
        let deck = post_chain(1280, 800, &low, true);
        assert_eq!(deck.encode_bytes, 1_024_000 * 12);
        assert_eq!(deck.bytes, 21_118_832);
        assert!(u64_to_f64(deck.bytes) <= mib_ceiling_bytes(37.46));
    }

    #[test]
    fn software_timestamps_skip_the_hardware_ceiling() {
        let software = crate::gpu::GpuKind::from_vk_device_type(4);
        let integrated = crate::gpu::GpuKind::from_vk_device_type(1);
        let discrete = crate::gpu::GpuKind::from_vk_device_type(2);
        let virtual_gpu = crate::gpu::GpuKind::from_vk_device_type(3);
        let other = crate::gpu::GpuKind::from_vk_device_type(0);
        assert_eq!(software, crate::gpu::GpuKind::Software);
        assert_eq!(integrated, crate::gpu::GpuKind::Hardware);
        assert_eq!(discrete, crate::gpu::GpuKind::Hardware);
        assert_eq!(virtual_gpu, crate::gpu::GpuKind::Hardware);
        assert_eq!(other, crate::gpu::GpuKind::Hardware);
        let ceiling = 1.50;
        assert!(software.post_ms_passes(1.689, ceiling));
        assert!(software.post_ms_passes(1.639, ceiling));
        assert!(!discrete.post_ms_passes(1.689, ceiling));
        assert!(!integrated.post_ms_passes(1.639, ceiling));
        assert!(discrete.post_ms_passes(ceiling, ceiling));
        assert!(!discrete.post_ms_passes(ceiling + f64::EPSILON, ceiling));
        assert!(!software.post_ms_passes(0.0, ceiling));
        assert!(!software.post_ms_passes(-1.0, ceiling));
        assert!(!software.post_ms_passes(f64::NAN, ceiling));
        assert!(!software.post_ms_passes(f64::INFINITY, ceiling));
        assert!(!discrete.post_ms_passes(0.0, ceiling));
    }

    #[test]
    fn a_million_nits_stays_finite_and_blooms_a_little() {
        let side = 16usize;
        let mut rgba = vec![0.0_f32; side * side * 4];
        let hot = 1.0e6_f32.clamp(-65504.0, 65504.0);
        rgba[0] = hot;
        rgba[1] = hot;
        rgba[2] = hot;
        let bloom = bloom_pyramid(&rgba, side, side, 3);
        assert!(bloom.iter().all(|channel| channel.is_finite()));
        let peak = bloom.iter().copied().fold(0.0_f32, f32::max);
        assert!(peak > 0.0, "a finite hot pixel must leave a bloom");
        assert!(f64::from(peak) < 1.0e6 * 0.1);
        let response = karis_firefly_response(1.0e6);
        assert!(response.is_finite());
        assert!(response > 0.0);
        assert!(response < 1.0);
    }
}
