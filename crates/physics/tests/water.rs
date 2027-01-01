use genos_math::Vec3;
use genos_physics::water::{GerstnerWave, RiverPoint, Water, WaterAppearance, WidePos};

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
fn appearance_changes_preserve_wave_motion() -> Result<(), String> {
    let mut water = Water::new();
    let sea = water.add_ocean(1.0, 4.0, vec![swell()])?;
    let original = water.clone();
    assert_eq!(
        water.appearance(sea),
        Some(WaterAppearance {
            color: [0.046, 0.39, 0.49],
            clarity: 1.0,
        })
    );
    let point = WidePos::new(2.0, 1.0, 0.0);
    let before = water.sample_with_compression(point, 0.5).ok_or("no wave")?;
    for clarity in [0.05, 20.0] {
        let appearance = WaterAppearance {
            color: [0.0, 0.25, 1.0],
            clarity,
        };
        water.set_appearance(sea, appearance)?;
        assert_eq!(water.appearance(sea), Some(appearance));
        assert_ne!(water, original);
        assert!(water.same_columns(&original));
        assert_eq!(water.sample_with_compression(point, 0.5), Some(before));
    }
    let mut flat = Water::new();
    flat.add_ocean(1.0, 4.0, vec![])?;
    assert!(!water.same_columns(&flat));
    Ok(())
}

#[test]
fn invalid_appearance_keeps_the_previous_region_values() -> Result<(), String> {
    let mut water = Water::new();
    let sea = water.add_ocean(1.0, 4.0, vec![])?;
    let previous = WaterAppearance {
        color: [0.4, 0.3, 0.2],
        clarity: 0.5,
    };
    water.set_appearance(sea, previous)?;
    assert_eq!(water.appearance(1), None);
    assert!(water.set_appearance(1, previous).is_err());
    for (color, clarity) in [
        ([-0.01, 0.1, 0.1], 1.0),
        ([0.2, 1.01, 0.1], 1.0),
        ([0.1, 0.1, f32::NAN], 1.0),
        ([0.1; 3], 0.049),
        ([0.1; 3], 20.01),
        ([0.1; 3], f32::NAN),
        ([0.1; 3], f32::INFINITY),
    ] {
        assert!(water
            .set_appearance(sea, WaterAppearance { color, clarity })
            .is_err());
        assert_eq!(water.appearance(sea), Some(previous));
    }
    Ok(())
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

#[test]
fn wind_and_fetch_build_a_directional_sea_with_bounded_steepness() -> Result<(), String> {
    use genos_physics::water::WindSea;
    let wind = WindSea {
        speed: 12.0,
        heading_degrees: 0.0,
        fetch: 5000.0,
    };
    let calm = WindSea { speed: 0.0, ..wind };
    assert_eq!(calm.waves(3.0)?, Vec::<GerstnerWave>::new());
    let short = WindSea {
        fetch: 1000.0,
        ..wind
    }
    .waves(3.0)?;
    let waves = wind.waves(3.0)?;
    let energy = |sea: &[GerstnerWave]| sea.iter().map(|w| w.amplitude.powi(2)).sum::<f32>();
    assert!(energy(&waves) > 2.0 * energy(&short));
    assert!(energy(&waves) > 2.0 * energy(&WindSea { speed: 6.0, ..wind }.waves(3.0)?));
    let across = WindSea {
        heading_degrees: 90.0,
        ..wind
    }
    .waves(3.0)?;
    let mut first = Water::new();
    first.add_ocean(3.0, 3.0, waves)?;
    let mut second = Water::new();
    second.add_ocean(3.0, 3.0, across)?;
    let along = first
        .sample(WidePos::new(40.0, 3.0, 5.0), 2.25)
        .ok_or("missing sea")?;
    let side = second
        .sample(WidePos::new(-5.0, 3.0, 40.0), 2.25)
        .ok_or("missing sea")?;
    assert!((along.surface_y - side.surface_y).abs() < 1.0e-5);
    assert!(along.velocity.length() > 0.05);
    assert!((along.velocity.x - side.velocity.z).abs() < 1.0e-5);
    assert!((along.velocity.z + side.velocity.x).abs() < 1.0e-5);

    let gale = WindSea {
        speed: 40.0,
        fetch: 1_000_000.0,
        ..wind
    };
    for depth in [0.25, 3.0, 1000.0] {
        let sea = gale.waves(depth)?;
        assert!(!sea.is_empty() && sea.len() <= 8);
        for w in &sea {
            let k = std::f32::consts::TAU / w.wavelength;
            let expected = 9.81 * (k * depth).tanh() / k;
            assert!((w.speed.powi(2) / expected - 1.0).abs() < 1.0e-4);
        }
        let mut water = Water::new();
        water.add_ocean(0.0, depth, sea)?;
    }
    Ok(())
}

#[test]
fn crests_follow_opposing_banks_and_the_same_patch_survives_a_step() -> Result<(), String> {
    for sign in [-1., 1.] {
        let mut water = Water::new();
        water.add_ocean(0., 60., vec![swell()])?;
        water.follow_coast([0., 2., 0.], false, |_, z| Some(sign * z * 0.04 - 0.6));
        water.follow_coast([1., 2., 2.], false, |_, _| {
            panic!("resampled unchanged terrain")
        });
        let height = |z, t| water.sample(WidePos::new(0., 0., z), t).unwrap().surface_y;
        let mut toward = 0.;
        let mut away = 0.;
        for tick in 1..=50 {
            let t = f32::from(tick as u16) * 0.2;
            let at = height(0., t);
            let next = 2. * f64::from(sign);
            toward += (at - height(next, t + 0.6)).powi(2);
            away += (at - height(next, t - 0.6)).powi(2);
        }
        assert!(toward < away, "waves must move up the slope");
        let mut open = Water::new();
        open.add_ocean(0., 60., vec![swell()])?;
        let far = WidePos::new(700., 0., 0.);
        assert_eq!(water.sample(far, 1.), open.sample(far, 1.));
    }
    Ok(())
}

#[test]
fn a_local_water_override_selects_the_mixed_surface_only_in_reach() -> Result<(), String> {
    let mut water = Water::new();
    water.add_lake(vec![[100., 0.], [150., 0.], [150., 40.]], 4., 10.)?;
    let sea = water.add_ocean(0., 60., vec![swell()])?;
    let (region, ..) = water
        .ocean_in_view(WidePos::ZERO, 90., 0.)
        .ok_or("missing sea")?;
    assert_eq!(region, sea);
    assert!(water.ocean_in_view(WidePos::ZERO, 100., 0.).is_none());
    Ok(())
}

#[test]
fn broken_wave_has_one_moving_waterline() -> Result<(), String> {
    for (level, amplitude) in [(0., 0.4), (-0.75, 0.65), (0.75, 0.65)] {
        let mut water = Water::new();
        water.add_ocean(
            level,
            60.,
            vec![GerstnerWave {
                amplitude,
                ..swell()
            }],
        )?;
        water.follow_coast([0., 2., 0.], false, |_, z| Some(z * 0.04));
        let mut limits = (100, -100);
        for tick in 0..=120 {
            let mut dry = false;
            let mut last = -201;
            for step in -200..=100 {
                let z = level / 0.04 + f64::from(step) * 0.2;
                let sample = water
                    .sample(WidePos::new(0., 0., z), tick as f32 * 0.04)
                    .unwrap();
                if sample.surface_y <= z * 0.04 {
                    dry = true;
                } else {
                    assert!(!dry, "detached wash at {z} on tick {tick}");
                    last = step;
                }
            }
            limits = (limits.0.min(last), limits.1.max(last));
        }
        assert!(
            limits.0 < -5 && limits.1 > 5,
            "wash must advance and recede"
        );
    }
    Ok(())
}

#[test]
fn beach_requires_an_ocean_and_preserves_the_water_column() -> Result<(), String> {
    let mut water = Water::new();
    let bounds = [-10., -10., 10., 10.];
    let color = [0.8, 0.7, 0.6];
    assert!(water.set_beach(bounds, 2., color).is_err());
    water.add_ocean(4., 50., vec![swell()])?;
    let point = WidePos::new(2., 3., 4.);
    let wave = water.sample(point, 1.);
    assert!(water.set_beach([0.; 4], 2., color).is_err());
    assert!(water.set_beach(bounds, 2., [f32::NAN; 3]).is_err());
    assert!(water.beach_at(1.).is_none());
    water.set_beach(bounds, 2., color)?;
    assert_eq!(water.sample(point, 1.), wave);
    Ok(())
}
