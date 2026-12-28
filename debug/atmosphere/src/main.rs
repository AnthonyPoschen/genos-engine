use genos_json::{array, encode, float, int, object, string, Value};
use genos_scene::{
    weather::{Band, Column, WeatherGrid},
    LightingSettings,
};
use genos_scene_lib::Kind;
use std::{fs, path::Path, time::Instant};

const HELP: &str = "genos-atmosphere
  sun SCENE ELEVATION_DEG [PER_KM]
  line FILE X Y Z X Y Z
  targets PER_KM
  -h, --help

Return JSON on stdout. Sun probes the authored directional light at -90 to 90 degrees.
Optionally override the scene's extinction in 1/km (0 to 100). Zero preserves legacy light.
Line probes a genos-weather snapshot FILE between two map positions in metres.
Targets measures clear-path attenuation in uniform air at 5, 25, 100, 500, 1000 and 5000 m.
Timings cover CPU queries only.";

fn main() -> Result<(), String> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help") {
        println!("{HELP}");
        return Ok(());
    }
    println!("{}", encode(&dispatch(&args)?));
    Ok(())
}

fn extinction(value: &str) -> Result<f32, String> {
    value
        .parse::<f32>()
        .ok()
        .filter(|v| (0.0..=100.).contains(v))
        .ok_or_else(|| "extinction must be 0 to 100 per km".into())
}

fn rgb(color: [f32; 3]) -> Value {
    array(color.map(|v| float(f64::from(v))).to_vec())
}

fn dispatch(args: &[String]) -> Result<Value, String> {
    match args {
        [cmd, path, angle, rest @ ..] if cmd == "sun" && rest.len() <= 1 => {
            let scene = genos_scene_lib::parse_path(Path::new(path))?;
            let source = match &scene.kind {
                Kind::Gltf { sun, .. } | Kind::Terrain { sun, .. } | Kind::Mesh { sun, .. } => {
                    sun.as_ref().map(|s| s.color)
                }
                Kind::Stress(_) | Kind::Rhai { .. } => None,
            }
            .ok_or("scene needs a declared sun")?;
            let degrees = angle
                .parse::<f32>()
                .ok()
                .filter(|v| (-90.0..=90.).contains(v))
                .ok_or("elevation must be -90 to 90 degrees")?;
            let settings = LightingSettings {
                atmosphere_per_km: rest
                    .first()
                    .map_or(Ok(scene.atmosphere_per_km), |s| extinction(s))?,
                ..LightingSettings::default()
            };
            let start = Instant::now();
            let result = settings.solar_irradiance(source, degrees.to_radians().sin());
            let us = start.elapsed().as_secs_f64() * 1e6;
            Ok(object([
                ("scene", string(scene.name)),
                ("scene_per_km", float(f64::from(scene.atmosphere_per_km))),
                ("per_km", float(f64::from(settings.atmosphere_per_km))),
                ("elevation_deg", float(f64::from(degrees))),
                ("source", rgb(source)),
                ("irradiance", rgb(result)),
                ("cpu_us", float(us)),
            ]))
        }
        [cmd, path, from_x, from_y, from_z, to_x, to_y, to_z] if cmd == "line" => {
            let metres = |s: &str| s.parse::<f64>().map_err(|_| "invalid coordinate");
            let grid = WeatherGrid::restore(&fs::read(path).map_err(|e| format!("{path}: {e}"))?)?;
            line(
                &grid,
                [metres(from_x)?, metres(from_y)?, metres(from_z)?],
                [metres(to_x)?, metres(to_y)?, metres(to_z)?],
            )
        }
        [cmd, sigma] if cmd == "targets" => {
            let mut c = Column::new(0., 20., 5., [0.; 2]);
            let per_km = extinction(sigma)?;
            for air in &mut c.layers {
                air.aerosol_per_m = f64::from(per_km) / 1000.;
            }
            let grid = WeatherGrid::new([0.; 2], [1, 1], 6000., vec![c])?;
            let mut targets = Vec::new();
            for m in [5., 25., 100., 500., 1000., 5000.] {
                targets.push(object([
                    ("distance_m", float(m)),
                    ("ray", line(&grid, [0., 1., 0.], [m, 1., 0.])?),
                ]));
            }
            Ok(object([
                ("per_km", float(f64::from(per_km))),
                ("targets", array(targets)),
            ]))
        }
        _ => Err(HELP.into()),
    }
}

fn line(grid: &WeatherGrid, start: [f64; 3], end: [f64; 3]) -> Result<Value, String> {
    let clock = Instant::now();
    let ray = grid
        .optics_between(start, end, grid.tick(), Band::Visible)
        .ok_or("line outside weather domain")?;
    let us = clock.elapsed().as_secs_f64() * 1e6;
    let segments = ray
        .segments
        .into_iter()
        .map(|s| {
            object([
                ("column", int(i64::try_from(s.column).unwrap_or(i64::MAX))),
                ("start_m", float(s.start_m)),
                ("end_m", float(s.end_m)),
                ("aerosol_depth", float(s.aerosol_depth)),
                ("dust_depth", float(s.dust_depth)),
                ("liquid_depth", float(s.liquid_depth)),
                ("ice_depth", float(s.ice_depth)),
            ])
        })
        .collect();
    Ok(object([
        ("tick", string(grid.tick().to_string())),
        ("transmission", float(ray.transmission)),
        ("depth", float(ray.depth)),
        ("segments", array(segments)),
        ("cpu_us", float(us)),
    ]))
}

#[test]
fn target_ladder_measures_the_requested_distance() -> Result<(), String> {
    let report = dispatch(&["targets".into(), "1".into()])?;
    let targets = report
        .get("targets")
        .and_then(Value::as_array)
        .ok_or("missing targets")?;
    assert_eq!(targets.len(), 6);
    for (index, expected) in [(2, 0.905), (4, 0.368)] {
        let value = targets[index]
            .get("ray")
            .and_then(|v| v.get("transmission"))
            .and_then(Value::as_f64)
            .ok_or("missing target")?;
        assert!((value - expected).abs() < 0.001);
    }
    assert!(dispatch(&["targets".into(), "NaN".into()]).is_err());
    Ok(())
}

#[test]
fn all_reported_particles_account_for_the_total_depth() -> Result<(), String> {
    let mut c = Column::new(0., 20., 5., [0.; 2]);
    c.layers[0].aerosol_per_m = 0.001;
    c.layers[0].dust_mg_kg = 0.1;
    c.layers[0].liquid_g_kg = 0.005;
    c.layers[0].ice_g_kg = 0.01;
    let grid = WeatherGrid::new([-100., 0.], [2, 1], 100., vec![c, c])?;
    let report = line(&grid, [-99., 1., 1.], [99., 1., 1.])?;
    let mut depth = 0.;
    for segment in report
        .get("segments")
        .and_then(Value::as_array)
        .ok_or("segments")?
    {
        for name in ["aerosol_depth", "dust_depth", "liquid_depth", "ice_depth"] {
            let value = segment.get(name).and_then(Value::as_f64).ok_or(name)?;
            assert!(value > 0.);
            depth += value;
        }
    }
    assert!((report.get("depth").and_then(Value::as_f64).ok_or("depth")? - depth).abs() < 1e-10);
    Ok(())
}
