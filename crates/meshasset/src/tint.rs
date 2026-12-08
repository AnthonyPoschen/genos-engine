//! Runtime tint: recolour the tintable materials of a baked base colour image
//! without a new bake.
//!
//! The mesh build writes a tint mask (`<name>_tint_mask.png`): channel `c`
//! (R, G, B, A) is 1 on the clean texels of the `c`-th tintable material and 0
//! elsewhere and under edge wear. A slot's `tints` are one colour per channel.
//! The result is `base × mix(1, tint[c], mask[c])` per channel, in linear
//! light, so a white tint changes nothing and a tint can only darken or shift
//! the hue. The record is `docs/systems/material-recipes.md`.

/// Most tint colours a slot holds: one per mask channel.
pub const MAX_TINTS: usize = 4;

/// Multiply the sRGB `rgba` base colour image by `tints` through the RGBA
/// `mask` of the same size, in place. Alpha is kept. A missing tint is white.
///
/// # Errors
/// The images differ in size, or are not whole RGBA pixels.
pub fn apply_tint(rgba: &mut [u8], mask: &[u8], tints: &[[f64; 3]]) -> Result<(), String> {
    if rgba.len() != mask.len() || !rgba.len().is_multiple_of(4) {
        return Err(format!("the colour image ({} bytes) and the tint mask ({} bytes) are not the same RGBA size", rgba.len(), mask.len()));
    }
    if tints.iter().take(MAX_TINTS).all(|t| t.iter().all(|c| (*c - 1.0).abs() < 1.0e-9)) {
        return Ok(());
    }
    let decode: Vec<f64> = (0..=255_u8).map(|b| to_linear(f64::from(b) / 255.0)).collect();
    for (px, m) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(mask.as_chunks::<4>().0) {
        let mut factor = [1.0_f64; 3];
        for (c, tint) in tints.iter().take(MAX_TINTS).enumerate() {
            let w = f64::from(m[c]) / 255.0;
            if w > 0.0 {
                for k in 0..3 {
                    factor[k] *= 1.0 + (tint[k].clamp(0.0, 1.0) - 1.0) * w;
                }
            }
        }
        for k in 0..3 {
            let linear = decode[usize::from(px[k])] * factor[k];
            px[k] = byte(to_srgb(linear) * 255.0);
        }
    }
    Ok(())
}

fn to_linear(c: f64) -> f64 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// The nearest byte to `v` (0 to 255), without a float-to-integer cast.
fn byte(v: f64) -> u8 {
    let x = v.round().clamp(0.0, 255.0);
    let (mut lo, mut hi) = (0_u8, 255_u8);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if f64::from(mid) < x {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}
