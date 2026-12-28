use super::*;

fn clear() -> Column {
    Column::new(0., 20., 5., [0.; 2])
}

#[test]
fn bank_integrates_only_the_intervening_path() -> Result<(), &'static str> {
    let mut bank = clear();
    bank.layers[0].aerosol_per_m = 0.01;
    let grid = WeatherGrid::new([-100., 0.], [3, 1], 100., vec![clear(), bank, clear()])?;
    let trace = |x, y| grid.optics_between([-50., y, 1.], [x, y, 1.], 0, Band::Visible);
    assert!((trace(150., 1.).ok_or("trace")?.transmission - 0.368).abs() < 0.001);
    assert!((trace(50., 1.).ok_or("trace")?.transmission - 0.6065).abs() < 0.001);
    assert!(trace(-1., 1.).ok_or("trace")?.depth.abs() < 1e-12);
    assert!(trace(150., 10.).ok_or("trace")?.depth.abs() < 1e-12);
    let vertical = grid
        .optics_between([1., 1., 1.], [1., 101., 1.], 0, Band::Visible)
        .ok_or("ray")?;
    assert!((vertical.depth - 0.09).abs() < 1e-12);
    Ok(())
}

#[test]
fn homogeneous_and_clear_targets() -> Result<(), &'static str> {
    for (sigma, meters, expected) in [(0.001, 100., 0.905), (0.001, 1000., 0.368), (0., 1000., 1.)]
    {
        let mut c = clear();
        c.layers[0].aerosol_per_m = sigma;
        let grid = WeatherGrid::new([0.; 2], [1, 1], 2560., vec![c])?;
        let ray = grid
            .optics_between([0.; 3], [meters, 0., 0.], 0, Band::Visible)
            .ok_or("ray")?;
        assert!((ray.transmission - expected).abs() < 0.001);
    }
    Ok(())
}

#[test]
fn map_edges_ground_height_and_tick() -> Result<(), &'static str> {
    let high = Column::new(100., 10., 2., [0.; 2]);
    let mut grid = WeatherGrid::new([-256., 0.], [2, 1], 256., vec![clear(), high])?;
    assert!(
        (grid
            .climate_at(0., 1.)
            .ok_or("climate")?
            .normal
            .temperature_c
            - 15.)
            .abs()
            < 1e-10
    );
    assert!(grid.weather_at([-256., 0., 0.], 0).is_some());
    assert!(grid.weather_at([-0.1, 1., 0.], 0).is_some());
    assert!(grid.weather_at([0., 1., 0.], 0).is_none());
    assert_eq!(
        grid.weather_at([0., 110., 0.], 0).ok_or("air")?,
        high.layers[1]
    );
    assert!(grid.weather_at([256., 110., 0.], 0).is_none());
    grid.step(Forcing::default(), None);
    assert!(grid.weather_at([0., 110., 0.], 0).is_none());
    Ok(())
}

#[test]
fn saturation_table_at_sea_level() {
    for (temperature, humidity) in [
        (-10., 1.76),
        (0., 3.76),
        (10., 7.57),
        (20., 14.47),
        (30., 26.48),
    ] {
        assert!((saturation_g_kg(temperature, 101_325.) - humidity).abs() < 0.06);
        let mut air = clear().layers[0];
        air.pressure_pa = 101_325.;
        air.humidity_g_kg = humidity;
        assert!((air.dew_point_c().unwrap_or(f64::NAN) - temperature).abs() < 0.1);
    }
}

#[test]
fn fog_forms_then_clears_without_water_loss() {
    for humidity in [5., 13.] {
        let mut c = Column::new(0., 20., humidity, [0.; 2]);
        let initial = c.water_mm();
        for cooling in [10., -15.] {
            for _ in 0..360 {
                c.advance(
                    10.,
                    Forcing {
                        cooling_c_h: cooling,
                        ..Forcing::default()
                    },
                );
            }
            assert_eq!(c.layers[1].liquid_g_kg > 0., humidity > 10. && cooling > 0.);
            assert!((c.water_mm() - initial).abs() < 1e-8);
        }
    }
}

#[test]
fn closed_day_recycles_water() {
    let mut c = Column::new(0., 20., 13., [0.; 2]);
    c.surface.soil_mm = 1.;
    let initial = c.water_mm();
    for _ in 0..8640 {
        c.advance(
            10.,
            Forcing {
                cooling_c_h: 1.,
                mixing_per_h: 2.,
                evaporation_mm_h: 1.,
                fallout_per_h: 2.,
                ..Forcing::default()
            },
        );
        assert!(c.surface.soil_mm >= 0. && c.surface.pond_mm >= 0. && c.surface.snow_mm >= 0.);
        assert!(c
            .layers
            .iter()
            .all(|a| a.humidity_g_kg >= 0. && a.liquid_g_kg >= 0. && a.ice_g_kg >= 0.));
    }
    assert!((c.water_mm() - initial).abs() < 0.001 * initial);
    assert!(c.surface.pond_mm + c.surface.snow_mm > 0.);
}

#[test]
fn tracer_carries_water_ten_km_and_replays() -> Result<(), &'static str> {
    let dry = Column::new(0., 20., 0., [10., 0.]);
    let mut cells = vec![dry; 24];
    cells[0].layers[0].humidity_g_kg = 2.;
    let mut remaining = cells[0].water_mm();
    let mut grid = WeatherGrid::new([0.; 2], [24, 1], 2560., cells)?;
    let mut restored = WeatherGrid::restore(&grid.snapshot())?;
    for _ in 0..100 {
        let report = grid.step(Forcing::default(), Some(&dry));
        remaining += report.incoming_mm - report.outgoing_mm;
        restored.step(Forcing::default(), Some(&dry));
        assert_eq!(grid.state_digest(), restored.state_digest());
    }
    let total: f64 = grid.columns().iter().map(Column::water_mm).sum();
    let moment: f64 = grid
        .columns()
        .iter()
        .zip(0..)
        .map(|(c, i)| f64::from(i) * 2560. * c.water_mm())
        .sum();
    assert!((total - remaining).abs() < 1e-9);
    assert!((moment / total - 10_000.).abs() < 1280.);
    Ok(())
}

#[test]
fn rain_follows_windward_slope() -> Result<(), &'static str> {
    for wind in [-20., 20.] {
        let ocean = Column::new(0., 20., 14., [wind, 0.]);
        let cells = [0., 500., 1000., 1500., 1000., 500., 0.]
            .map(|height| Column::new(height, 20. - 0.0065 * height, 5., [wind, 0.]));
        let mut grid = WeatherGrid::new([0.; 2], [7, 1], 2560., cells.to_vec())?;
        let mut budget = grid.columns().iter().map(Column::water_mm).sum::<f64>();
        for _ in 0..400 {
            let report = grid.step(
                Forcing {
                    fallout_per_h: 20.,
                    ..Forcing::default()
                },
                Some(&ocean),
            );
            budget += report.incoming_mm - report.outgoing_mm;
        }
        let cells = grid.columns();
        let (up, down) = if wind > 0. { (2, 4) } else { (4, 2) };
        assert!(cells[up].surface.pond_mm > cells[down].surface.pond_mm);
        assert!((cells.iter().map(Column::water_mm).sum::<f64>() - budget).abs() < 1e-7);
    }
    Ok(())
}

#[test]
fn restore_preserves_past_forcing_and_rejects_invalid_shapes() -> Result<(), &'static str> {
    let mut grid = WeatherGrid::new([-10., 0.], [2, 1], 10., vec![clear(); 2])?;
    grid.step(
        Forcing {
            rain_mm_h: 3.,
            ..Forcing::default()
        },
        None,
    );
    let mut saved = grid.snapshot();
    grid.step(Forcing::default(), None);
    let restored = WeatherGrid::restore(&saved)?;
    assert_eq!(restored.tick(), 1);
    assert!((restored.columns()[0].surface.pond_mm - 3. / 3600.).abs() < 1e-12);
    assert!(WeatherGrid::restore(&saved[..saved.len() - 1]).is_err());
    saved[0] = 0;
    assert!(WeatherGrid::restore(&saved).is_err());
    Ok(())
}

#[test]
fn translated_grid_agrees_with_local_coordinates() -> Result<(), &'static str> {
    let columns = vec![clear(), Column::new(50., 5., 4., [0.; 2])];
    let local = WeatherGrid::new([0.; 2], [2, 1], 256., columns.clone())?;
    let world = WeatherGrid::new([-120_320., 98_304.], [2, 1], 256., columns)?;
    for x in [255.99, 256., 257.] {
        let a = local.weather_at([x, 51., 10.], 0).ok_or("local")?;
        let b = world
            .weather_at([x - 120_320., 51., 98_314.], 0)
            .ok_or("world")?;
        assert_eq!(a, b);
    }
    Ok(())
}
