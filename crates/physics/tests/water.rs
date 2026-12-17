use genos_math::Vec3;
use genos_physics::water::{GerstnerWave, RiverPoint, Water, WidePos};

#[test]
fn a_sloped_river_under_a_bridge_keeps_its_own_bed_and_banks() -> Result<(), String> {
    let mut water = Water::new();
    let river = water.add_river(vec![
        RiverPoint {
            center: WidePos::new(-24_000.0, 120.25, -15_000.0),
            width: 40.0,
            depth: 2.0,
            speed: 1.0,
        },
        RiverPoint {
            center: WidePos::new(-24_000.0, 100.25, -7_000.0),
            width: 80.0,
            depth: 8.0,
            speed: 3.0,
        },
    ])?;
    let deck = WidePos::new(-24_000.0, 117.25, -11_000.0);
    let air = water.sample(deck, 0.0).ok_or("missing river under deck")?;
    assert_eq!(air.region, river);
    assert!((air.surface_y - 110.25).abs() < 1.0e-9);
    assert!((air.immersion + 7.0).abs() < 1.0e-6);
    assert!((air.depth - 5.0).abs() < 1.0e-6);
    assert!((air.velocity - Vec3::new(0.0, -0.005, 2.0)).length() < 1.0e-5);
    assert!(air.normal.y > 0.99 && air.normal.dot(air.velocity).abs() < 1.0e-6);

    let hull = WidePos { y: 109.75, ..deck };
    let wet = water.sample(hull, 0.0).ok_or("missing water at hull")?;
    assert!((wet.immersion - 0.5).abs() < 1.0e-6);
    let mud = water
        .sample(WidePos { y: 105.0, ..deck }, 0.0)
        .ok_or("missing column")?;
    assert!(mud.immersion > mud.depth);
    let bank = |offset| WidePos {
        x: deck.x + 30.0 + offset,
        ..deck
    };
    assert!(water.sample(bank(-0.000_25), 0.0).is_some());
    assert!(water.sample(bank(0.000_25), 0.0).is_none());
    Ok(())
}

#[test]
fn lakes_and_rivers_override_the_ocean_only_inside_their_boundaries() -> Result<(), String> {
    let mut water = Water::new();
    let lake = water.add_lake(
        vec![[0., 0.], [4., 0.], [4., 1.], [1., 1.], [1., 4.], [0., 4.]],
        7.0,
        3.0,
    )?;
    let sea = water.add_ocean(0.0, 50.0, vec![])?;
    let station = |x, z| RiverPoint {
        center: WidePos::new(x, 6.0, z),
        width: 1.0,
        depth: 2.0,
        speed: 2.0,
    };
    let river = water.add_river(vec![
        station(0.0, 0.5),
        station(6.0, 0.5),
        station(6.0, -6.0),
    ])?;
    let at = |x, z| {
        water
            .sample(WidePos::new(x, 0.0, z), 0.0)
            .ok_or("missing column")
    };
    let still = at(1.0, 3.0)?;
    assert_eq!(still.region, lake);
    assert!((still.surface_y - 7.0).abs() < 1.0e-9);
    assert_eq!(still.velocity, Vec3::ZERO);
    assert_eq!(at(3.0, 3.0)?.region, sea);
    assert_eq!(at(3.0, 0.5)?.region, river);
    assert_eq!(at(6.0, -4.0)?.velocity, -2.0 * Vec3::Z);
    Ok(())
}

fn swell() -> GerstnerWave {
    GerstnerWave {
        direction: [1.0, 0.0],
        amplitude: 0.4,
        wavelength: 8.0,
        speed: 2.0,
        steepness: 0.5,
    }
}

#[test]
fn a_wave_moves_the_water_and_preserves_the_bed_at_world_positions() -> Result<(), String> {
    let mut water = Water::new();
    water.add_ocean(0.0, 4.0, vec![swell()])?;
    let point = WidePos::new(20_002.0, 0.0, 0.0);
    let crest = water.sample(point, 0.0).ok_or("missing crest")?;
    assert!((crest.surface_y - 0.4).abs() < 1.0e-6);
    assert!((crest.velocity - Vec3::X * 0.314_159_27).length() < 1.0e-5);
    assert!((crest.normal - Vec3::Y).length() < 1.0e-5);
    let trough = water.sample(point, 2.0).ok_or("missing trough")?;
    assert!((trough.surface_y + 0.4).abs() < 1.0e-6);
    assert!((trough.depth - 3.6).abs() < 1.0e-6);
    assert_eq!(water.sample(point, 0.0), Some(crest));

    let crossing = WidePos::new(20_000.2, 0.0, 0.0);
    let falling = water.sample(crossing, 0.0).ok_or("missing wave face")?;
    assert!(falling.surface_y.abs() < 1.0e-5);
    assert!((falling.velocity.y + 0.628_318_55).abs() < 1.0e-5);
    assert!(falling.normal.x < -0.29 && falling.normal.y > 0.95);
    Ok(())
}

#[test]
fn a_steep_wave_keeps_its_height_after_horizontal_displacement() -> Result<(), String> {
    let mut water = Water::new();
    let wave = GerstnerWave {
        amplitude: 1.2,
        steepness: 1.0,
        ..swell()
    };
    water.add_ocean(0.0, 4.0, vec![wave])?;
    let at_eighth_wavelength = 1.2 * std::f64::consts::FRAC_1_SQRT_2;
    let displaced = WidePos::new(1.0 + at_eighth_wavelength, 0.0, 0.0);
    let face = water.sample(displaced, 0.0).ok_or("missing steep wave")?;
    assert!(
        (face.surface_y - at_eighth_wavelength).abs() < 1.0e-5,
        "{face:?}"
    );
    Ok(())
}

#[test]
fn shallow_water_caps_vertical_motion_in_both_directions() -> Result<(), String> {
    let mut water = Water::new();
    water.add_ocean(1.0, 0.25, vec![swell()])?;
    for (time, expected) in [(0.0, 1.1875), (2.0, 0.8125)] {
        let wave = water
            .sample(WidePos::new(1.0, 0.0, 0.0), time)
            .ok_or("missing shallows")?;
        assert!((wave.surface_y - expected).abs() < 1.0e-6);
        assert!((wave.surface_y - f64::from(wave.depth) - 0.75).abs() < 1.0e-6);
        assert_eq!(wave.normal, Vec3::Y);
        assert!(wave.velocity.y.abs() < 1.0e-6);
    }
    Ok(())
}

#[test]
fn invalid_regions_leave_the_prior_water_unchanged() -> Result<(), String> {
    let mut water = Water::default();
    let mut wave = swell();
    wave.wavelength = 1.0;
    assert!(water.add_ocean(0.0, 1.0, vec![wave]).is_err());
    assert!(water.add_ocean(f64::NAN, 1.0, vec![]).is_err());
    assert!(water.add_ocean(0.0, 0.0, vec![]).is_err());
    assert!(water.is_empty());
    water.add_ocean(1.0, 10.0, vec![])?;
    let original = water.clone();
    assert!(water.add_ocean(0.0, 10.0, vec![]).is_err());
    assert!(water
        .add_lake(vec![[0., 0.], [1., 1.], [2., 2.]], 0.0, 2.0)
        .is_err());
    let start = RiverPoint {
        center: WidePos::ZERO,
        width: 5.,
        depth: 1.,
        speed: 2.,
    };
    let end = RiverPoint {
        center: WidePos::new(10., 0., 0.),
        ..start
    };
    assert!(water.add_river(vec![start, start]).is_err());
    assert!(water
        .add_river(vec![start, RiverPoint { width: -1., ..end }])
        .is_err());
    assert!(water
        .add_river(vec![
            start,
            RiverPoint {
                speed: f32::NAN,
                ..end
            }
        ])
        .is_err());
    assert_eq!(water, original);
    assert!(water.sample(WidePos::ZERO, f32::NAN).is_none());
    Ok(())
}
