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

// March evenly along the beam to 120 km altitude. This reference uses
// neither the production table nor the production integration variable.
fn mass_ratio(sine: f64, scale_m: f64) -> f64 {
    let r = f64::from(genos_math::curvature::RADIUS_M);
    let stop = ((r + 120_000.).powi(2) - r * r * (1. - sine * sine)).sqrt() - r * sine;
    let samples = 65536;
    let step = stop / f64::from(samples);
    let mut sum = 0.;
    for i in 0..samples {
        let d = (f64::from(i) + 0.5) * step;
        let altitude = (r * r + 2. * r * d * sine + d * d).sqrt() - r;
        sum += (-altitude / scale_m).exp();
    }
    sum * step / scale_m
}

#[test]
fn direct_sun_matches_a_spherical_air_column() {
    let mut settings = LightingSettings::preset(LightingPreset::High);
    let mut worst = 0_f64;
    for degrees in [5_f32, 20., 60.] {
        let sine = degrees.to_radians().sin();
        let gas = mass_ratio(sine.into(), 8000.) - 1.;
        let mist = mass_ratio(sine.into(), 350.) - 1.;
        for haze in [0.01_f32, 0.14, 0.65] {
            settings.atmosphere_per_km = haze;
            let actual = settings.solar_irradiance([1.; 3], sine);
            let expected =
                [0.045, 0.098, 0.215].map(|tau| (-gas * tau - mist * 0.35 * f64::from(haze)).exp());
            eprintln!("sun {degrees} haze {haze} actual {actual:?} expected {expected:?}");
            for (x, y) in actual.into_iter().zip(expected) {
                worst = worst.max((f64::from(x) - y).abs());
            }
        }
    }
    assert!(worst < 0.003, "peak absolute error {worst}");
}
