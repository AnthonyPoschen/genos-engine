use genos_scene::{LightingPreset, LightingSettings};

#[test]
fn low_sun_warms_and_dims_only_when_the_atmosphere_is_enabled() -> Result<(), String> {
    let mut settings = LightingSettings::preset(LightingPreset::High);
    let white = [1.; 3];
    assert_eq!(
        settings.solar_irradiance(white, 0.1).map(f32::to_bits),
        white.map(f32::to_bits)
    );
    for invalid in ["NaN", "inf", "-2", "101"] {
        assert!(settings.set_key("atmosphere_per_km", invalid).is_err());
    }
    settings.set_key("atmosphere_per_km", "0.18")?;
    let restored = LightingSettings::parse(&settings.to_text())?;
    let sun = |angle: f32| restored.solar_irradiance(white, angle.to_radians().sin());
    for (lower, higher) in [(5., 20.), (20., 60.)] {
        let [r, g, b] = sun(lower);
        let [red, green, blue] = sun(higher);
        assert!(r < red && g < green && b < blue);
        assert!(r / b > red / blue);
    }
    assert!(sun(-1.).iter().all(|c| c.abs() < f32::EPSILON));
    assert!(restored.cone.enabled);
    Ok(())
}
