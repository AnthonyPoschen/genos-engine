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
fn liquid_saturation_and_dew_point_across_the_column() {
    // Independent liquid-water pressures from Murphy & Koop (2005) Eq. 10
    // through 50 C and IAPWS saturation pressure above it. Convert Pa to
    // specific humidity with q = 622 e / (p - 0.378 e). See UCAR's table
    // https://www.eol.ucar.edu/data-software/conventions-and-standards/water-vapor-pressure-formulations
    // The compact model is less accurate at the extremes. Relative error
    // matters here because the coldest air holds less than 1 mg/kg.
    for (temperature, pressure, humidity) in [
        (-90., 30_000., 0.000_410_679),
        (-80., 30_000., 0.002_195_65),
        (-70., 30_000., 0.009_928_40),
        (-60., 30_000., 0.038_638_9),
        (-50., 55_000., 0.071_440_1),
        (-40., 55_000., 0.213_907),
        (-30., 55_000., 0.576_237),
        (-20., 55_000., 1.42056),
        (-10., 55_000., 3.24591),
        (0., 85_000., 4.48483),
        (10., 85_000., 9.03732),
        (20., 85_000., 17.2989),
        (30., 85_000., 31.6749),
        (40., 85_000., 55.8704),
        (50., 85_000., 95.6410),
        (60., 85_000., 160.177),
        (70., 85_000., 265.113),
        (80., 85_000., 439.684),
    ] {
        let error = saturation_g_kg(temperature, pressure) / humidity - 1.;
        assert!(error.abs() < 0.025, "{temperature} C: {error}");
        let mut air = clear().layers[0];
        air.pressure_pa = pressure;
        air.humidity_g_kg = humidity;
        let dew = air.dew_point_c().unwrap();
        assert!((dew - temperature).abs() < 0.5, "{temperature} C: {dew}");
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

fn rain(rate: f64) -> Forcing {
    Forcing {
        rain_mm_h: rate,
        ..Forcing::default()
    }
}

#[test]
fn sealed_surface_conserves_water_and_latent_energy() {
    let mut plot = Column::new(0., 0., 0., [0.; 2]);
    plot.layers[0].temperature_c = 0.;
    plot.advance(3600., rain(10.));
    assert!((plot.surface.pond_mm - 10.).abs() < 1e-10);
    for (energy, ice) in [(-1_670_000., 5.), (-1_670_000., 10.), (3_340_000., 0.)] {
        let flux = plot.advance(
            3600.,
            Forcing {
                absorbed_w_m2: energy / 3600.,
                ..Forcing::default()
            },
        );
        assert!((plot.surface.ice_mm - ice).abs() < 1e-10);
        assert!(plot.surface.temperature_c.abs() < 1e-10);
        assert!((plot.water_mm() - 10.).abs() < 1e-10);
        assert!(((flux.melted_mm - flux.frozen_mm) * 334_000. - energy).abs() < 1e-7);
    }
    assert!((plot.surface.pond_mm - 10.).abs() < 1e-10);
    plot.surface.snow_mm = 2.;
    plot.advance(
        3600.,
        Forcing {
            absorbed_w_m2: 200.,
            ..Forcing::default()
        },
    );
    assert!((plot.surface.pond_mm - 12.).abs() < 1e-10);
    assert!(plot.surface.temperature_c > 0.);
}

#[test]
fn roof_diverts_and_canopy_stores_only_its_capacity() {
    let mut roof = clear();
    roof.material.shelter = 1.;
    let before = roof.water_mm();
    let flux = roof.advance(3600., rain(10.));
    assert!((flux.runoff_mm - 10.).abs() < 1e-10);
    assert!((roof.water_mm() - before).abs() < 1e-10);
    let mut canopy = clear();
    canopy.material = SurfaceMaterial {
        soil_capacity_mm: 3.,
        infiltration_mm_h: 4.,
        shelter: 0.5,
        interception_mm: 2.,
        ..SurfaceMaterial::default()
    };
    let flux = canopy.advance(
        3600.,
        Forcing {
            runoff_mm_h: 1.,
            ..rain(10.)
        },
    );
    assert!((canopy.surface.intercepted_mm - 2.).abs() < 1e-10);
    assert!((canopy.surface.soil_mm - 3.).abs() < 1e-10);
    assert!((canopy.surface.pond_mm - 1.).abs() < 1e-10);
    assert!((flux.runoff_mm - 4.).abs() < 1e-10);
    assert!((canopy.water_mm() - before + flux.runoff_mm - 10.).abs() < 1e-10);
    let after = canopy.water_mm();
    canopy.advance(
        60.,
        Forcing {
            evaporation_mm_h: 1.,
            ..Forcing::default()
        },
    );
    assert!(canopy.surface.intercepted_mm < 2.);
    assert!((canopy.water_mm() - after).abs() < 1e-10);
}

fn desert() -> Column {
    let mut dry = Column::new(0., 30., 4., [15., 0.]);
    dry.material = SurfaceMaterial {
        soil_capacity_mm: 50.,
        erodible: 1.,
        ..SurfaceMaterial::default()
    };
    dry.surface.loose_dust_mg_m2 = 100.;
    dry
}

#[test]
fn wind_lifts_only_loose_dry_dust_and_rain_redeposits_it() {
    let mut dry = desert();
    let mut wet = dry;
    wet.surface.soil_mm = 25.;
    let mut covered = dry;
    covered.material.shelter = 0.8;
    let mut rock = dry;
    rock.material.erodible = 0.;
    for plot in [&mut wet, &mut covered, &mut rock] {
        plot.advance(3600., Forcing::default());
        assert!(plot.layers[0].dust_per_m().abs() < 1e-10);
    }
    let flux = dry.advance(3600., Forcing::default());
    assert!(flux.emitted_mg_m2 > 0. && flux.deposited_mg_m2 > 0.);
    let dusty = dry.layers[0].dust_per_m();
    assert!(dusty > 0.);
    dry.advance(3600., rain(10.));
    assert!(dry.layers[0].dust_per_m() < dusty * 0.01);
    assert!((dry.dust_mg_m2() - 100.).abs() < 1e-9);
}

#[test]
fn downwind_dust_and_surface_survive_reload() -> Result<(), &'static str> {
    let mut upwind = desert();
    upwind.advance(1200., Forcing::default());
    let mut downwind = clear();
    downwind.surface.ice_mm = 1.;
    downwind.surface.intercepted_mm = 0.2;
    let mut grid = WeatherGrid::new([0.; 2], [2, 1], 100., vec![upwind, downwind])?;
    let snapshot = grid.snapshot();
    assert_eq!(&snapshot[..8], b"GWTHR002");
    let mut resumed = WeatherGrid::restore(&snapshot)?;
    assert_eq!(grid, resumed);
    let flux = grid.step(Forcing::default(), None);
    resumed.step(Forcing::default(), None);
    assert_eq!(grid.state_digest(), resumed.state_digest());
    let segment = grid
        .optics_between([110., 1., 0.], [190., 1., 0.], 1, Band::Visible)
        .ok_or("missing ray")?;
    assert!(segment.transmission < 1. && segment.segments[0].dust_depth > 0.);
    let total = grid.columns().iter().map(Column::dust_mg_m2).sum::<f64>();
    assert!((total + flux.outgoing_dust_mg_m2 - flux.incoming_dust_mg_m2 - 100.).abs() < 1e-9);
    assert!(grid.surface_at(10., 0., 0).is_none());
    assert_eq!(
        grid.surface_at(10., 0., 1).ok_or("surface")?.1,
        upwind.material
    );
    let legacy = WeatherGrid::new([0.; 2], [1, 1], 100., vec![clear()])?;
    let old = legacy.snapshot();
    assert_eq!(&old[..8], b"GWTHR001");
    assert_eq!(WeatherGrid::restore(&old)?, legacy);
    Ok(())
}

#[test]
fn cloud_concentrations_meet_at_the_cell_face() -> Result<(), &'static str> {
    let clear = Column::new(0., 20., 4., [0.; 2]);
    let mut cloud = Column::new(0., -5., 1., [0.; 2]);
    cloud.layers[4].liquid_g_kg = 0.05;
    cloud.layers[4].ice_g_kg = 0.025;
    let grid = WeatherGrid::new([-100., 0.], [2, 1], 100., vec![clear, cloud])?;
    // The wet half-plane covers 6/9 of the horizontal kernel. Its
    // vertical extent is 1/4 + 3/4 * 6/9 and 1200 m is on the plateau.
    let peak = cloud.layers[4].visible_extinction_per_m() / 0.75;
    for x in [-50., -0.001, 0., 0.001, 50.] {
        let p = [x, 1200., 1.];
        let ray = grid
            .optics_between(p, [x, 1200., 99.], 0, Band::Visible)
            .ok_or("ray")?;
        assert!((ray.depth - 98. * peak * (x + 50.) / 100.).abs() < 1e-8);
    }
    Ok(())
}

#[test]
fn elevated_profiles_preserve_particle_depth_and_meet_at_layer_faces() -> Result<(), &'static str> {
    let mut c = Column::new(100., 12., 4., [0.; 2]);
    c.layers[3].ice_g_kg = 0.05;
    c.layers[4].liquid_g_kg = 0.04;
    let grid = WeatherGrid::new([0.; 2], [1, 1], 100., vec![c])?;
    let sigma = |h| {
        grid.air_above_ground([50.; 2], h, 0)
            .ok_or("air")
            .map(super::column::Air::visible_extinction_per_m)
    };
    for h in [200., 800.] {
        assert!(
            (sigma(h - 0.001)? - sigma(h + 0.001)?).abs() < 1e-7,
            "jump at {h}"
        );
    }
    assert!(sigma(2999.999)? < 1e-7);
    let lower = c.layers[3].visible_extinction_per_m();
    let upper = c.layers[4].visible_extinction_per_m();
    assert!((sigma(800.)? - f64::midpoint(lower, upper)).abs() < 1e-10);
    let a = [50., 100., 50.];
    let b = [50., 3099.999, 50.];
    for (start, end) in [(a, b), (b, a)] {
        let ray = grid
            .optics_between(start, end, 0, Band::Visible)
            .ok_or("ray")?;
        let ice = ray.segments.iter().map(|s| s.ice_depth).sum::<f64>();
        let liquid = ray.segments.iter().map(|s| s.liquid_depth).sum::<f64>();
        assert!((ice - lower * 600.).abs() < 1e-8);
        assert!((liquid - upper * 2200.).abs() < 1e-8);
    }
    Ok(())
}

#[test]
fn a_level_ray_crosses_a_slope_without_lifting_the_cloud_at_the_cell_face(
) -> Result<(), &'static str> {
    let mut low = Column::new(0., 15., 4., [0.; 2]);
    low.layers[4].liquid_g_kg = 0.04;
    let mut high = low;
    high.ground_m = 200.;
    let grid = WeatherGrid::new([-100., 0.], [2, 1], 100., vec![low, high])?;
    let sigma = low.layers[4].visible_extinction_per_m();
    // At 900 m ASL the lower column is fully cloudy and the higher clear.
    for x in [-50., -0.001, 0., 0.001, 50.] {
        let optical = grid
            .optics_between([x, 900., 0.], [x, 900., 99.], 0, Band::Visible)
            .ok_or("ray")?;
        let expected = sigma * 99. * (0.5 - x / 100.);
        assert!(
            (optical.depth - expected).abs() < 1e-9,
            "x={x} depth={} expected={expected}",
            optical.depth
        );
    }
    Ok(())
}

#[test]
fn oblique_cloud_crossing_integrates_horizontal_and_vertical_gradients() -> Result<(), &'static str>
{
    let mut cloud = clear();
    cloud.layers[4].liquid_g_kg = 0.04;
    let grid = WeatherGrid::new(
        [0.; 2],
        [2, 2],
        100.,
        vec![clear(), clear(), clear(), cloud],
    )?;
    // A wet quadrant covers (6/9)^2 of the kernel. Its profile
    // contracts to 7/12 thickness about 1900 m. Follow the entire ramp.
    let scale = 7. / 12.;
    let a = [50., 1900. - 1180. * scale, 50.];
    let b = [150., 1900. - 1020. * scale, 150.];
    // The product of t^2 and t/scale integrates to 1/(4*scale).
    let expected = 100_f64.hypot(100.).hypot(160. * scale)
        * cloud.layers[4].visible_extinction_per_m()
        / (4. * scale);
    for (start, end) in [(a, b), (b, a)] {
        let ray = grid
            .optics_between(start, end, 0, Band::Visible)
            .ok_or("diagonal")?;
        assert!((ray.depth - expected).abs() < 1e-10);
    }
    Ok(())
}

#[test]
fn a_high_neighbours_cloud_extends_above_the_local_ceiling() -> Result<(), &'static str> {
    let mut hill = Column::new(400., 15., 4., [0.; 2]);
    hill.layers[4].ice_g_kg = 0.02;
    let grid = WeatherGrid::new([-100., 0.], [2, 1], 100., vec![clear(), hill])?;
    let x = -0.1;
    let a = [x, 3100., 1.];
    assert!(grid.weather_at(a, 0).is_none());
    let sigma = grid.visible_extinction_at(a, 0., 0).ok_or("optical")?;
    // The edge now tops out at 2725 m AGL. At 2700 m the last
    // 150 m ramp has 1/6 of its 1.5/0.75 peak left.
    let expected = 0.499 / 3. * hill.layers[4].visible_extinction_per_m();
    assert!((sigma - expected).abs() < 1e-10);
    let ray = grid
        .optics_between(a, [x, 3100., 99.], 0, Band::Visible)
        .ok_or("above")?;
    assert!((ray.depth - 98. * expected).abs() < 1e-10);
    let cross = grid
        .optics_between([x, 1., 1.], [x, 4000., 1.], 0, Band::Visible)
        .ok_or("descent")?;
    assert!((cross.depth - 0.499 * 2200. * hill.layers[4].visible_extinction_per_m()).abs() < 1e-9);
    Ok(())
}

#[test]
fn nested_ray_replaces_a_masked_parent_and_keeps_absolute_distances() -> Result<(), &'static str> {
    let mut bank = clear();
    bank.layers[0].dust_mg_kg = 1.;
    bank.layers[4].liquid_g_kg = 0.1;
    let parent = WeatherGrid::new([-300., 0.], [3, 1], 300., vec![clear(), bank, clear()])?;
    let mut mist = clear();
    mist.layers[0].aerosol_per_m = 0.01;
    let mut site = WeatherGrid::new([0., 0.], [3, 3], 100., vec![mist; 9])?;
    let edge = [-0.1, 1., 1.];
    assert!(parent.visible_extinction_at(edge, 0., 0).ok_or("dust")? > 0.);
    let sample = |site: &WeatherGrid, x| {
        parent.visible_extinction_with_sites([x, 1., 1.], 0., 0, std::iter::once(site))
    };
    assert_eq!(sample(&site, edge[0]), Some(0.));
    assert_eq!(sample(&site, 0.1), Some(0.01));
    for (x0, x1) in [(-200., 500.), (500., -200.)] {
        let ray = parent
            .optics_with_sites([x0, -1., 1.], [x1, -1., 1.], 0, Band::Visible, &[&site])
            .ok_or("cutting")?;
        assert!((ray.depth - 3.).abs() < 1e-10);
        assert_eq!(ray.segments.first().ok_or("start")?.start_m, 0.);
        assert_eq!(ray.segments.last().ok_or("end")?.end_m, 700.);
        for pair in ray.segments.windows(2) {
            assert_eq!(pair[0].end_m, pair[1].start_m);
        }
        for s in ray.segments {
            assert_eq!(s.grid == 1, s.start_m >= 200. && s.end_m <= 500.);
            assert_eq!(s.dust_depth, 0.);
        }
        let sky = parent
            .optics_with_sites([x0, 1200., 1.], [x1, 1200., 1.], 0, Band::Visible, &[&site])
            .ok_or("sky")?;
        assert_eq!(sky.depth, 0.);
    }
    site.step(Forcing::default(), None);
    assert_eq!(sample(&site, edge[0]), None);
    assert!(parent
        .optics_with_sites([0., 1., 1.], [1., 1., 1.], 0, Band::Visible, &[&site])
        .is_none());
    Ok(())
}

#[test]
fn contracting_a_cloud_edge_preserves_water_and_leaves_dust_in_place() -> Result<(), &'static str> {
    let mut wet = clear();
    wet.layers[4].liquid_g_kg = 0.01;
    wet.layers[4].ice_g_kg = 0.01;
    wet.layers[4].dust_mg_kg = 0.1;
    let mut columns = vec![clear(); 25];
    columns[12] = wet;
    let edge = WeatherGrid::new([0.; 2], [5, 5], 100., columns)?;
    let full = WeatherGrid::new([0.; 2], [5, 5], 100., vec![wet; 25])?;
    let at = |grid: &WeatherGrid, y| grid.weather_at([250., y, 250.], 0).ok_or("missing air");
    let edge_air = at(&edge, 1200.)?;
    assert_eq!(edge_air.liquid_g_kg + edge_air.ice_g_kg, 0.);
    assert_eq!(edge_air.dust_mg_kg, at(&full, 1200.)?.dust_mg_kg);
    assert!(at(&edge, 1900.)?.liquid_g_kg > at(&full, 1900.)?.liquid_g_kg);
    let ray = |grid: &WeatherGrid| {
        grid.optics_between([250., 0., 250.], [250., 3100., 250.], 0, Band::Visible)
            .ok_or("column")
    };
    let reference = ray(&full)?;
    let actual = ray(&edge)?;
    assert!((reference.depth - actual.depth).abs() < 1e-8);
    for component in [
        |s: &Segment| s.liquid_depth,
        |s: &Segment| s.ice_depth,
        |s: &Segment| s.dust_depth,
    ] {
        let integral = |ray: &Optics| ray.segments.iter().map(component).sum::<f64>();
        assert!((integral(&reference) - integral(&actual)).abs() < 1e-8);
    }
    Ok(())
}

#[test]
fn low_fog_blends_between_columns_and_keeps_its_vertical_depth() -> Result<(), &'static str> {
    let mut wet = clear();
    wet.layers[0].liquid_g_kg = 0.04;
    wet.layers[1].ice_g_kg = 0.015;
    wet.layers[2].dust_mg_kg = 0.1;
    let grid = WeatherGrid::new([-100., 0.], [2, 1], 100., vec![wet, clear()])?;
    let trace = |x, y| {
        grid.optics_between([x, y, 10.], [x, y, 90.], 0, Band::Visible)
            .ok_or("missing ray")
    };
    for height in [2., 10., 30., 50., 100., 200.] {
        let centre = trace(-50., height)?.depth;
        assert!(centre > 0.);
        let west = trace(-0.001, height)?.depth;
        let east = trace(0.001, height)?.depth;
        assert!((west - east).abs() < 0.00003 * centre);
        assert!((west + east - centre).abs() < 1e-10);
        let below = trace(0., height - 0.001)?.depth;
        let above = trace(0., height + 0.001)?.depth;
        assert!((below - above).abs() < 0.001);
    }
    let ray = grid
        .optics_between([-50., 0., 50.], [-50., 250., 50.], 0, Band::Visible)
        .ok_or("missing vertical ray")?;
    let fog: f64 = ray.segments.iter().map(|s| s.fog_depth).sum();
    let expected = 10. * wet.layers[0].visible_extinction_per_m()
        + 40. * wet.layers[1].visible_extinction_per_m();
    assert!((fog - expected).abs() < 1e-10);
    assert!((ray.depth - fog - 150. * wet.layers[2].dust_per_m()).abs() < 1e-10);
    Ok(())
}

#[test]
fn sunlight_crosses_a_site_and_stops_at_the_map_edge() -> Result<(), &'static str> {
    let mut dry = clear();
    for layer in &mut dry.layers {
        layer.aerosol_per_m = 0.01;
    }
    let grid = WeatherGrid::new([-100.; 2], [2, 2], 100., vec![dry; 4])?;
    let mut cloud = dry;
    cloud.layers[3].liquid_g_kg = 0.02;
    let patch = WeatherGrid::new([0.; 2], [2, 2], 50., vec![cloud; 4])?;
    let eye = [-50., 350., 25.];
    let sun = [1., 1., 0.];
    let ray = grid
        .solar_path(eye, sun, 0, &[&patch])
        .ok_or("solar path")?;
    let sigma = cloud.layers[3].visible_extinction_per_m() - cloud.layers[3].aerosol_per_m;
    assert!((ray.depth - sigma * 100. * std::f64::consts::SQRT_2).abs() < 1e-8);
    assert!(ray.segments.iter().all(|s| s.aerosol_depth == 0.));
    assert_eq!(grid.solar_path(eye, sun, 0, &[]).ok_or("clear")?.depth, 0.);
    assert!(grid.solar_path(eye, [0., -1., 0.], 0, &[]).is_none());
    assert!(grid.solar_path(eye, sun, 1, &[]).is_none());
    assert_eq!(
        grid.solar_path([10., 4000., 10.], [0., 1., 0.], 0, &[&patch])
            .ok_or("above")?
            .depth, 0.
    );
    Ok(())
}

#[test]
fn fog_top_responds_to_local_mixing_without_changing_water_or_optical_mass(
) -> Result<(), &'static str> {
    let mut bank = clear();
    bank.layers[1].liquid_g_kg = 0.1;
    bank.material.shelter = 0.;
    let mut sheltered = bank;
    sheltered.material.shelter = 1.;
    let mut inversion = bank;
    inversion.layers[2].temperature_c += 5.;
    let mut shear = bank;
    shear.layers[2].wind_m_s = [5., 0.];
    let mut humid = bank;
    humid.layers[2].humidity_g_kg = 13.;
    let mut moving = bank;
    for air in &mut moving.layers {
        air.wind_m_s = [15., -3.];
    }
    let probe = |column: Column| -> Result<f64, &'static str> {
        let grid = WeatherGrid::new([0.; 2], [1, 1], 128., vec![column])?;
        let vertical = grid
            .optics_between([1., 0., 1.], [1., 250., 1.], 0, Band::Visible)
            .ok_or("vertical")?;
        let depth = column.layers[1].liquid_extinction() * 40.;
        assert!((vertical.depth - depth).abs() < 1e-10);
        let across = grid
            .optics_between([1., 63., 1.], [101., 63., 1.], 0, Band::Visible)
            .ok_or("horizontal")?;
        assert_eq!(grid.columns()[0].water_mm(), column.water_mm());
        Ok(across.transmission)
    };
    assert_eq!(probe(inversion)?, 1.);
    assert!(probe(sheltered)? > probe(bank)?);
    assert!(probe(bank)? > probe(humid)?);
    assert!(probe(humid)? > probe(shear)?);
    assert_eq!(probe(bank)?, probe(moving)?);
    Ok(())
}

#[test]
fn cloud_exchange_balances_inflow_export_fallout_and_clearing() {
    for temperature in [28., -5.] {
        let mut c = Column::new(0., temperature, 1., [0.; 2]);
        let start = c.water_mm();
        let mut net = 0.;
        for i in 0..120 {
            let flux = c.advance(
                10.,
                Forcing {
                    cloud: CloudExchange {
                        turnover_per_h: 90.,
                        temperature_c: temperature - 12.,
                        saturation_fraction: if i < 60 { 1. } else { 0.65 },
                        condensate_mm: if i < 60 { 15. } else { 0. },
                    },
                    fallout_per_h: 0.8,
                    ..Forcing::default()
                },
            );
            net += flux.cloud_in_mm - flux.cloud_out_mm;
            assert!((c.water_mm() - start - net).abs() < 1e-8);
            if i == 59 {
                assert!(
                    if temperature > 0. {
                        flux.rain_mm
                    } else {
                        flux.snowfall_mm
                    } > 0.03
                );
            }
            if i == 119 {
                assert!((c.layers[4].temperature_c - (temperature - 12.)).abs() < 0.001);
                assert!(flux.rain_mm + flux.snowfall_mm < 1e-7);
            }
        }
    }
}

#[test]
fn dilute_cloud_extinguishes_light_without_wetting_the_ground() {
    let mut c = Column::new(0., 30., 6., [0.; 2]);
    let a = &mut c.layers[4];
    a.humidity_g_kg = saturation_g_kg(a.temperature_c, a.pressure_pa);
    a.liquid_g_kg = 0.05;
    let forcing = Forcing { fallout_per_h: 1., ..Forcing::default() };
    let water = c.water_mm();
    assert_eq!(c.advance(10., forcing).rain_mm, 0.);
    assert!(c.layers[4].visible_extinction_per_m() > 0.001);
    assert!((c.water_mm() - water).abs() < 1e-9);
    c.layers[4].liquid_g_kg += 0.5;
    assert!(c.advance(10., forcing).rain_mm > 0.);
}

#[test]
fn rain_wets_then_pools_and_drains_at_material_specific_rates() -> Result<(), &'static str> {
    let mut c = Column::new(0., 25., 10., [0.; 2]);
    c.material.infiltration_mm_h = 7.;
    c.material.soil_capacity_mm = 50.;
    let mut grid = WeatherGrid::new([0.; 2], [1,1], 256., vec![c])?;
    let forcing = Forcing { rain_mm_h: 9., runoff_mm_h: 6., ..Default::default() };
    grid.step(forcing, None);
    let first = grid.columns()[0].surface;
    assert!(first.pond_mm > 0. && first.standing_mm() == 0.);
    for _ in 1..360 { grid.step(forcing, None); }
    let wet = grid.columns()[0].surface;
    assert!(wet.paving_mm[0] > wet.paving_mm[1] && wet.paving_mm[1] > wet.pond_mm);
    assert!(wet.standing_mm() > 0.);
    let mut restored = WeatherGrid::restore(&grid.snapshot())?;
    assert_eq!(restored, grid);
    for _ in 0..120 {
        restored.step(Forcing { rain_mm_h: 0., ..forcing }, None);
    }
    let after = restored.columns()[0].surface;
    assert!(after.paving_mm[1] < wet.paving_mm[1] && after.paving_mm[0] < wet.paving_mm[0]);
    assert!(after.paving_mm[0]-after.paving_mm[1] > wet.paving_mm[0]-wet.paving_mm[1]);
    Ok(())
}

#[test]
fn a_cloud_along_a_fine_site_keeps_its_gradient_across_parent_faces() -> Result<(), &'static str> {
    let mut wet = clear();
    wet.layers[4].liquid_g_kg = 0.02;
    // The fine site replaces the northern row. Its masked neighbours must
    // not inherit different concentrations on opposite sides of x=0.
    let parent = WeatherGrid::new([-256., 0.], [2, 2], 256., vec![clear(), wet, wet, wet])?;
    let site = WeatherGrid::new([-256., 256.], [4, 2], 128., vec![clear(); 8])?;
    let density = |x, z| {
        parent.visible_extinction_with_sites([x, 1900., z], 0., 0, std::iter::once(&site)).unwrap()
    };
    let peak = density(128., 128.);
    assert!(peak > 0.);
    for z in [128., 200., 255.99] {
        for x in [-64., -0.001, 0., 0.001, 64.] {
            let fraction = density(x, z) / peak;
            assert!((fraction - (x + 128.) / 256.).abs() < 1e-8, "{x} {z} {fraction}");
        }
    }
    // Carry the unmasked gradient into the patch, then recover its
    // clear interior. The covered regional row cannot supply cloud.
    for x in [-64., 0., 64.] {
        let rim = density(x, 255.99);
        assert!((density(x, 256.) - rim).abs() < 1e-12);
        assert!((density(x, 272.) - rim * 0.5).abs() < 1e-12);
        assert_eq!(density(x, 384.), 0.);
    }
    Ok(())
}

#[test]
fn sparse_cloud_shoulders_fade_smoothly_and_preserve_the_water_path() -> Result<(), &'static str> {
    let mut cells = vec![clear(); 25];
    cells[12].layers[4].liquid_g_kg = 0.02;
    let grid = WeatherGrid::new([0.; 2], [5, 5], 256., cells)?;
    let centre = [640., 1900., 640.];
    let depth = |point| grid.optics_between(centre, point, 0, Band::Visible)
        .map(|ray| ray.depth).ok_or("missing cloud");
    let peak = grid.visible_extinction_at(centre, 0., 0).ok_or("missing centre")?;
    // One half of the symmetric cloud integrates to half a cell.
    assert!((depth([896., 1900., 640.])? - peak * 128.).abs() < 1e-9);
    // Along a diagonal the integral of (1 - 3t² + 2t³)² is 13/35.
    let diagonal = 256_f64.hypot(256.) * peak * 13. / 35.;
    assert!((depth([896., 1900., 896.])? - diagonal).abs() < 1e-9);
    Ok(())
}

#[test]
fn a_small_cloud_fades_into_clear_air_before_its_vertical_limit() -> Result<(), &'static str> {
    let mut cells = vec![clear(); 25];
    cells[12].layers[4].liquid_g_kg = 0.02;
    let sigma = cells[12].layers[4].visible_extinction_per_m();
    let grid = WeatherGrid::new([0.; 2], [5, 5], 256., cells)?;
    // One filled centre contributes 9/81 of the kernel. At one third
    // thickness, 1600 m and 2200 m are 67 m inside the cloud margins.
    for h in [1600., 2200.] {
        let a = [640., h, 640.];
        let b = [640., h, 704.];
        let ray = grid
            .optics_between(a, b, 0, Band::Visible)
            .ok_or("margin")?;
        assert!(
            (0.95..1.).contains(&ray.transmission),
            "{h}: {}",
            ray.transmission
        );
    }
    let through = grid
        .optics_between([640., 0., 640.], [640., 3100., 640.], 0, Band::Visible)
        .ok_or("vertical")?;
    assert!((through.depth - 2200. * sigma).abs() < 1e-8);
    Ok(())
}

#[test]
fn a_dense_storm_has_translucent_shoulders_and_conserves_vertical_depth() -> Result<(), &'static str> {
    let mut storm = clear();
    storm.layers[4].liquid_g_kg = 0.45;
    let mut columns = vec![clear(); 25];
    columns[12] = storm;
    let grid = WeatherGrid::new([0.; 2], [5, 5], 2560., columns)?;
    let centre = 6400.;
    let path = |y| {
        grid.optics_between([centre - 250., y, centre], [centre + 250., y, centre], 0, Band::Visible)
            .map(|ray| ray.transmission)
            .ok_or("missing horizontal ray")
    };
    assert!(path(1900.)? < 0.01);
    for y in [1560., 2240.] {
        assert!(path(y)? > 0.25, "storm shoulder at {y}");
    }
    let vertical = grid.optics_between([centre, 0., centre], [centre, 3100., centre], 0, Band::Visible)
        .ok_or("missing vertical ray")?;
    let expected = 2200. * storm.layers[4].visible_extinction_per_m();
    assert!((vertical.depth - expected).abs() < 1e-8);
    // Stopping halfway to the storm and then continuing must give the
    // same optical depth as a single diagonal sight query.
    let diagonal = |t: f64| [centre + 1800. * t, 1580. + 120. * t, centre + 1400. * t];
    let depth = |a, b| {
        grid.optics_between(diagonal(a), diagonal(b), 0, Band::Visible)
            .map(|ray| ray.depth)
            .ok_or("missing diagonal ray")
    };
    let split = depth(0., 0.5)? + depth(0.5, 1.)?;
    assert!((depth(0., 1.)? - split).abs() < 1e-8);
    Ok(())
}

#[test]
fn normalized_sun_reaches_each_map_edge() -> Result<(), &'static str> {
    // At 45 degrees (448 / sin) * sin rounds just beyond the boundary.
    let grid = WeatherGrid::new([-448.; 2], [28; 2], 32., vec![clear(); 28 * 28])?;
    for [x, z] in [[0., -1.], [0., 1.], [-1., 0.], [1., 0.]] {
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let ray = grid
            .solar_path([0., 80., 0.], [x * s, s, z * s], 0, &[])
            .ok_or("missing clipped solar path")?;
        let distance = ray.segments.last().ok_or("empty ray")?.end_m;
        assert!((distance - 448. / s).abs() < 1e-9);
    }
    Ok(())
}

#[test]
fn tropical_storm_redistributes_the_same_optical_depth_above_the_airfield(
) -> Result<(), &'static str> {
    let mut c = Column::new(0., 30., 20., [0.; 2]);
    let upper = &mut c.layers[4];
    upper.liquid_g_kg = 3.;
    assert_eq!(c.cloud_top_m(), 3000.);
    let upper = &mut c.layers[4];
    upper.humidity_g_kg = saturation_g_kg(upper.temperature_c, upper.pressure_pa);
    let sigma_wet = upper.visible_extinction_per_m();
    assert_eq!(c.cloud_top_m(), 13240.);
    let grid = WeatherGrid::new([0.; 2], [1, 1], 1000., vec![c])?;
    let depth = grid
        .solar_path([10., 0., 10.], [0., 1., 0.], 0, &[])
        .ok_or("sun")?
        .depth;
    assert!((depth - sigma_wet * 2200.).abs() < 1e-7, "{depth}");
    for height in [5000., 11000., 14000.] {
        let ray = grid
            .optics_between([10., height, 10.], [510., height, 10.], 0, Band::Visible)
            .ok_or("flight")?;
        if height < c.cloud_top_m() {
            assert!(ray.transmission < 0.01);
        } else {
            assert_eq!(ray.transmission, 1.);
        }
    }
    c.layers[0].temperature_c = c.layers[4].temperature_c;
    assert_eq!(c.cloud_top_m(), 3000.);
    Ok(())
}

#[test]
fn rain_onset_preserves_the_sparse_margin_before_a_tower_forms() -> Result<(), &'static str> {
    let c = Column::new(0., 30., 20., [0.; 2]);
    let mut previous = 0.;
    for step in 0..=40 {
        let mut cells = vec![c; 25];
        let air = &mut cells[12].layers[4];
        air.humidity_g_kg = saturation_g_kg(air.temperature_c, air.pressure_pa);
        air.liquid_g_kg = Air::SUSPENDED_G_KG + 0.39 + f64::from(step) * 0.01;
        let sigma = air.visible_extinction_per_m();
        let grid = WeatherGrid::new([0.; 2], [5, 5], 256., cells)?;
        let scale = grid.upper_cloud_scale(12);
        if step == 0 {
            assert!(scale < 0.4);
        } else {
            assert!((0.0..0.03).contains(&(scale - previous)));
        }
        previous = scale;
        let depth = grid
            .solar_path([640., 0., 640.], [0., 1., 0.], 0, &[])
            .ok_or("sun")?.depth;
        assert!((depth - sigma * 2200.).abs() < 1e-7, "{step} {depth}");
    }
    assert!(previous > 1.);
    Ok(())
}

#[test]
fn vertical_ray_sees_the_parent_anvil_over_a_clear_site_edge() -> Result<(), &'static str> {
    let mut wet = clear();
    wet.anvil_mm = 0.01;
    let grid = WeatherGrid::new([-256.; 2], [3, 3], 256., vec![wet; 9])?;
    let site = WeatherGrid::new([0.; 2], [4, 4], 64., vec![clear(); 16])?;
    for (x, fraction) in [(0., 1.), (24., 0.5), (128., 0.)] {
        let ray = grid
            .optics_with_sites(
                [x, 3200., 128.],
                [x, 14000., 128.],
                0,
                Band::Visible,
                &[&site],
            )
            .ok_or("missing vertical ray")?;
        let expected = grid.cloud_outflow()[3].extinction[3] * 1100. * fraction;
        assert!(
            (ray.depth - expected).abs() < 1e-9,
            "{} {expected}",
            ray.depth
        );
    }
    Ok(())
}

#[test]
fn storm_crown_slopes_into_clear_air_without_losing_vertical_depth() -> Result<(), &'static str> {
    let mut tower = Column::new(0., 30., 20., [0.; 2]);
    let upper = &mut tower.layers[4];
    upper.liquid_g_kg = 3.;
    upper.humidity_g_kg = saturation_g_kg(upper.temperature_c, upper.pressure_pa);
    let grid = WeatherGrid::new([0.; 2], [2, 1], 2560., vec![tower, clear()])?;
    let vertical = |x| {
        grid.optics_between([x, 0., 1280.], [x, 14000., 1280.], 0, Band::Visible)
            .map(|path| path.depth)
            .ok_or("vertical")
    };
    let left = vertical(1280.)?;
    let right = vertical(3840.)?;
    for t in [0.25, 0.5, 0.75] {
        let x = 1280. + t * 2560.;
        let depth = vertical(x)?;
        let expected = left + t * (right - left);
        assert!((depth - expected).abs() < 1e-7, "{t} {depth} {expected}");
    }
    // The detached anvil ends at 11600 m. A short horizontal sightline
    // above it sees the core near the updraft and clear air halfway out.
    let flight = |x| {
        grid.optics_between([x, 11700., 1280.], [x, 11700., 2280.], 0, Band::Visible)
            .map(|path| path.transmission)
            .ok_or("flight")
    };
    assert!(flight(1280.)? < 0.99);
    assert!(flight(2560.)? > 0.9999);
    // A shallow crossing can enter the sloping crown for only a
    // fraction of a column. Check against one-metre point samples.
    for slope in [0., 0.15, -0.15] {
        let point = |d: f64| [1280. + d, 11700. + slope * d, 1280.];
        let path = grid
            .optics_between(point(0.), point(1280.), 0, Band::Visible)
            .ok_or("crossing")?;
        let mut reference = 0.;
        for i in 0..1280 {
            reference += grid
                .visible_extinction_at(point(f64::from(i) + 0.5), 0., 0)
                .ok_or("point")?;
        }
        let expected = (-reference * slope.hypot(1.)).exp();
        assert!(
            (expected - path.transmission).abs() < 0.001,
            "crossing {slope}: {} vs {expected}",
            path.transmission
        );
    }
    Ok(())
}

#[test]
fn regional_bank_rounds_both_shoulders_without_losing_its_water_path() -> Result<(), &'static str> {
    let mut wet = clear();
    wet.layers[4].liquid_g_kg = 0.02;
    let grid = WeatherGrid::new([0.; 2], [2, 1], 2560., vec![wet, clear()])?;
    let sight = |x, y| {
        grid.optics_between([x, y, 100.], [x, y, 500.], 0, Band::Visible)
            .map(|ray| ray.transmission)
            .ok_or("missing horizontal ray")
    };
    for y in [1300., 2500.] {
        assert!(sight(1280., y)? < 0.5);
        assert!(sight(3200., y)? > 0.999);
    }
    assert!(sight(3200., 1900.)? < 0.8);
    // A level flight grazes the curved underside between the two centres.
    let flight = grid.optics_between(
        [1280., 1300., 100.], [3840., 1300., 100.], 0, Band::Visible,
    ).ok_or("missing flight")?;
    let mut reference = 0.;
    for metre in 0..2560 {
        let p = [1280.5 + f64::from(metre), 1300., 100.];
        reference += grid.visible_extinction_at(p, 0., 0).ok_or("missing sample")?;
    }
    assert!((flight.depth - reference).abs() < 1e-4, "{} vs {reference}", flight.depth);
    for fraction in [0.1, 0.25, 0.5, 0.9] {
        let x = 3840. - 2560. * fraction;
        let sun = grid.solar_path([x, 0., 1280.], [0., 1., 0.], 0, &[]).ok_or("sun")?;
        let depth = wet.layers[4].liquid_extinction() * 2200. * fraction;
        assert!((sun.depth - depth).abs() < 1e-7, "{fraction} {sun:?}");
    }
    Ok(())
}

#[test]
fn frozen_pavement_survives_drainage_and_restart_then_receives_snowmelt() -> Result<(), &'static str> {
    let mut c = Column::new(0., -25., 0., [0.; 2]);
    c.surface.paving_mm = [10., 4.];
    c.surface.snow_mm = 2.;
    let water = c.water_mm();
    let drains = Forcing { runoff_mm_h: 80., ..Default::default() };
    c.advance(10., drains);
    assert_eq!(c.surface.paving_mm, [0.; 2]);
    assert_eq!(c.surface.paving_ice_mm, [10., 4.]);
    assert_eq!(c.water_mm(), water);

    let grid = WeatherGrid::new([0.; 2], [1, 1], 256., vec![c])?;
    let mut resumed = WeatherGrid::restore(&grid.snapshot())?;
    assert_eq!(resumed, grid);
    for _ in 0..360 {
        resumed.step(drains, None);
    }
    let mut thaw = resumed.columns()[0];
    assert_eq!(thaw.surface.paving_ice_mm, [10., 4.]);
    thaw.surface.temperature_c = 30.;
    thaw.advance(10., Forcing::default());
    assert_eq!(thaw.surface.paving_ice_mm, [0.; 2]);
    assert_eq!(thaw.surface.paving_mm, [12., 6.]);
    assert_eq!(thaw.surface.pond_mm, 2.);
    assert!((thaw.water_mm() - water).abs() < 1e-9);
    Ok(())
}

#[test]
fn snow_uses_the_thaw_budget_before_road_ice() {
    let mut c = Column::new(0., 1., 0., [0.; 2]);
    c.layers[0].temperature_c = c.surface.temperature_c;
    c.material.heat_capacity_j_m2_k = FUSION_J_PER_MM_M2;
    c.surface.snow_mm = 0.75;
    c.surface.paving_ice_mm = [2., 0.125];
    c.advance(10., Forcing::default());
    assert_eq!(c.surface.snow_mm, 0.);
    assert_eq!(c.surface.paving_ice_mm, [1.75, 0.]);
    assert_eq!(c.surface.paving_mm, [1., 0.875]);
}

#[test]
fn contiguous_cloud_layers_stay_connected_as_the_margin_thins() -> Result<(), &'static str> {
    for spacing in [256., 2560.] {
        let mut columns = vec![clear(); 25];
        let c = &mut columns[12];
        c.layers[3].liquid_g_kg = 0.5;
        c.layers[4].liquid_g_kg = 0.21;
        let expected =
            c.layers[3].liquid_extinction() * 600. + c.layers[4].liquid_extinction() * 2200.;
        let grid = WeatherGrid::new([0.; 2], [5, 5], spacing, columns)?;
        let x = spacing * 2.5;
        let depth = grid
            .solar_path([x, 0., x], [0., 1., 0.], 0, &[])
            .ok_or("sun")?
            .depth;
        assert!((depth - expected).abs() < 1e-7, "{depth} vs {expected}");
        let mut entered = 0;
        let mut cloudy = false;
        for y in (200..3000).step_by(5) {
            let air = grid.weather_at([x, f64::from(y), x], 0).ok_or("probe")?;
            let wet = air.liquid_g_kg > 0.00001;
            if wet && !cloudy {
                entered += 1;
            }
            cloudy = wet;
        }
        assert_eq!(
            entered, 1,
            "clear seam between wet layers at {spacing} m spacing"
        );
    }
    Ok(())
}

#[test]
fn fine_cloud_crown_slopes_between_wet_centres() -> Result<(), &'static str> {
    let mut wet = clear();
    wet.layers[4].liquid_g_kg = 0.04;
    let mut cells = vec![clear(); 9];
    cells[..5].fill(wet);
    let grid = WeatherGrid::new([0.; 2], [9, 5], 256., cells.repeat(5))?;
    // The last two wet centres have thicknesses 11/12 and 3/4. Halfway
    // between them the top should be 2817 m rather than a 2908 m shelf.
    let depth = |x| {
        grid.optics_between([x, 2850., 5.], [x, 2850., 250.], 0, Band::Visible)
            .map(|ray| ray.depth)
            .ok_or("missing horizontal ray")
    };
    let crossing = grid.optics_between(
        [896., 2850., 128.], [1152., 2850., 128.], 0, Band::Visible,
    ).ok_or("missing crossing")?;
    let mut reference = 0.;
    for metre in 0..256 {
        let p = [896.5 + f64::from(metre), 2850., 128.];
        reference += grid.visible_extinction_at(p, 0., 0).ok_or("missing sample")?;
    }
    assert!((crossing.depth - reference).abs() < 1e-4, "{} vs {reference}", crossing.depth);
    assert!(depth(896.)? > 0.1);
    assert!(depth(1024.)? < 1e-8, "clear above the sloping crown");
    // Halfway into clear air the rim has dropped below 2600 m.
    let rim = |x| grid.visible_extinction_at([x, 2600., 128.], 0., 0).ok_or("missing rim");
    assert!(rim(1152.)? > 0.);
    assert!(rim(1280.)? < 1e-8);
    for i in 0..=16 {
        let x = 896. + 32. * f64::from(i);
        let path = grid.optics_between([x, 0., 128.], [x, 3100., 128.], 0, Band::Visible)
            .ok_or("missing vertical ray")?;
        let weight = ((1408. - x) / 256.).min(1.);
        let expected = weight * wet.layers[4].visible_extinction_per_m() * 2200.;
        assert!((path.depth - expected).abs() < 1e-8, "{x} {path:?}");
    }
    Ok(())
}
