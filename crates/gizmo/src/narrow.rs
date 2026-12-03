//! Number conversions that do not use a lossy cast.

/// Picture sizes fit in `u16`. A larger value saturates.
#[must_use]
pub fn f32_from_u32(value: u32) -> f32 {
    match u16::try_from(value) {
        Ok(small) => f32::from(small),
        Err(_) => f32::from(u16::MAX),
    }
}

/// A JSON number into `f32`. Values outside the editor's metre and pixel
/// range are refused so a non-finite payload cannot land in a component.
pub fn f32_from_f64(value: f64) -> Result<f32, String> {
    if !value.is_finite() || value.abs() > 1.0e6 {
        return Err(format!("number {value} is out of range"));
    }
    let text = format!("{value:.8}");
    text.parse::<f32>()
        .map_err(|_| format!("number {value} is out of range"))
}
