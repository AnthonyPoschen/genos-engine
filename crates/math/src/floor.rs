//! Saturating conversion to a signed grid index.

/// Floor of a finite value, clamped to `i32`. `NaN` is 0.
#[must_use]
pub fn floor_i32(value: f64) -> i32 {
    if value.is_nan() || value <= f64::from(i32::MIN) {
        return if value.is_nan() { 0 } else { i32::MIN };
    }
    if value >= f64::from(i32::MAX) {
        return i32::MAX;
    }
    let bits = value.to_bits();
    let biased = (bits >> 52) & 0x7ff;
    let exp = i32::from(u16::try_from(biased).unwrap_or(0)) - 1023;
    if exp < 0 {
        return if value < 0.0 { -1 } else { 0 };
    }
    let frac = bits & 0x000f_ffff_ffff_ffff;
    let sig = (1_u64 << 52) | frac;
    let shift = u32::try_from(52 - exp).unwrap_or(52);
    let mag = sig >> shift;
    let frac_bits = sig & ((1_u64 << shift) - 1);
    let mag_i = i32::try_from(mag).unwrap_or(i32::MAX);
    if bits >> 63 == 0 {
        mag_i
    } else if frac_bits == 0 {
        mag_i.saturating_neg()
    } else {
        mag_i.saturating_neg().saturating_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::floor_i32;

    #[test]
    fn floor_matches_known_values() {
        assert_eq!(floor_i32(-1.5), -2);
        assert_eq!(floor_i32(-1.0), -1);
        assert_eq!(floor_i32(-0.1), -1);
        assert_eq!(floor_i32(0.0), 0);
        assert_eq!(floor_i32(-0.0), 0);
        assert_eq!(floor_i32(0.9), 0);
        assert_eq!(floor_i32(1.0), 1);
        assert_eq!(floor_i32(1.5), 1);
        assert_eq!(floor_i32(2.5), 2);
        assert_eq!(floor_i32(2_559.7), 2_559);
        assert_eq!(floor_i32(f64::NAN), 0);
        assert_eq!(floor_i32(f64::INFINITY), i32::MAX);
        assert_eq!(floor_i32(f64::NEG_INFINITY), i32::MIN);
    }
}
