use genos_json::{array, encode, float, int, object, string, Value};
use genos_scene::weather::{
    Air, Band, Column, Forcing, WeatherGrid, DROPLET_RADIUS_M, ICE_RADIUS_M, LAYER_EDGES_M,
};
use std::{fs, path::Path, time::Instant};

const HELP: &str = "genos-weather
  run regional|bank|FILE TICKS [SAVE]
  scene SCENE CHECKPOINT SAVE
  profile FILE X Y Z
  airflow FILE X Y Z
  -h, --help

Return JSON on stdout. Run starts from a fresh fixture or saved FILE.
Advance TICKS fixed steps, report CPU timings and optionally write a new SAVE file.
Regional covers 94 by 94 cells at 2560 m with a west wind and dry ocean inflow.
Bank spans x=0..100, z=0..100, y=0..10 m with extinction 0.01/m.
Scene builds synthetic flat air at the saved checkpoint, using the scene's extinction.
Profile queries a saved FILE at map X, altitude Y and map Z in metres.
Airflow returns interpolated wind and density at the same coordinates, including above the cloud grid.";

fn main() -> Result<(), String> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help") {
        println!("{HELP}");
        return Ok(());
    }
    println!("{}", encode(&dispatch(&args)?));
    Ok(())
}

fn dispatch(args: &[String]) -> Result<Value, String> {
    match args {
        [cmd, source, ticks, save @ ..] if cmd == "run" && save.len() <= 1 => {
            let count = ticks
                .parse::<u32>()
                .map_err(|_| "expected an unsigned tick count")?;
            let grid = match source.as_str() {
                "regional" => {
                    let mut columns = vec![ocean(); 94 * 94];
                    for row in columns.as_chunks_mut::<94>().0 {
                        row[12] = Column::new(0., 20., 14., [10., 0.]);
                    }
                    WeatherGrid::new([-120_320.; 2], [94, 94], 2560., columns)?
                }
                "bank" => {
                    let clear = Column::new(0., 20., 5., [0.; 2]);
                    let mut bank = clear;
                    bank.layers[0].aerosol_per_m = 0.01;
                    WeatherGrid::new([-100., 0.], [3, 1], 100., vec![clear, bank, clear])?
                }
                _ => load(source)?,
            };
            run(grid, count, save.first())
        }
        [cmd, path, name, save] if cmd == "scene" => {
            let scene = genos_scene_lib::parse_path(Path::new(path))?;
            let eye = scene
                .checkpoint(name)
                .ok_or("unknown scene checkpoint")?
                .eye
                .map(f64::from);
            let mut column = Column::new(eye[1] - 1.7, 20., 5., [0.; 2]);
            for layer in &mut column.layers {
                layer.aerosol_per_m = f64::from(scene.atmosphere_per_km) / 1000.;
            }
            let grid = WeatherGrid::new(
                [eye[0] - 6000., eye[2] - 6000.],
                [1, 1],
                12_000.,
                vec![column],
            )?;
            Ok(object([
                ("scene", string(scene.name)),
                ("checkpoint", string(name)),
                ("eye_m", array(eye.map(float).to_vec())),
                ("synthetic_flat_air", run(grid, 0, Some(save))?),
            ]))
        }
        [cmd, file, x, y, z] if cmd == "profile" || cmd == "airflow" => {
            let metres = |v: &str| v.parse::<f64>().map_err(|_| "invalid map coordinate");
            let grid = load(file)?;
            let point = [metres(x)?, metres(y)?, metres(z)?];
            if cmd == "profile" {
                return profile(&grid, point);
            }
            let flow = grid.airflow_at(point, grid.tick()).ok_or("invalid altitude or outside weather grid")?;
            Ok(object([
                ("tick", string(grid.tick().to_string())),
                ("position_m", array(point.map(float).to_vec())),
                ("wind_m_s", array(flow.wind_m_s.map(float).to_vec())),
                ("density_kg_m3", float(flow.density_kg_m3)),
            ]))
        }
        _ => Err(HELP.into()),
    }
}

fn ocean() -> Column {
    Column::new(0., 20., 0., [10., 0.])
}

fn load(path: &str) -> Result<WeatherGrid, String> {
    WeatherGrid::restore(&fs::read(path).map_err(|e| format!("{path}: {e}"))?).map_err(String::from)
}

fn run(mut grid: WeatherGrid, count: u32, save: Option<&String>) -> Result<Value, String> {
    let start_tick = grid.tick();
    let initial = genos_load::hex(&grid.state_digest());
    let water = |g: &WeatherGrid| g.columns().iter().map(Column::water_mm).sum::<f64>();
    let before = water(&grid);
    let (mut incoming, mut outgoing) = (0., 0.);
    let inflow = grid
        .columns()
        .iter()
        .any(|c| c.layers.iter().any(|a| a.wind_m_s[0] > 0.))
        .then(ocean);
    let mut timings = Vec::new();
    for _ in 0..count {
        let start = Instant::now();
        let report = grid.step(Forcing::default(), inflow.as_ref());
        timings.push(start.elapsed().as_secs_f64() * 1e6);
        incoming += report.incoming_mm;
        outgoing += report.outgoing_mm;
    }
    timings.sort_unstable_by(f64::total_cmp);
    let percentile = |p: usize| {
        timings
            .get((timings.len() * p).div_ceil(100).saturating_sub(1))
            .map_or(Value::Null, |&v| float(v))
    };
    let bytes = grid.snapshot();
    if let Some(path) = save {
        use std::io::Write;
        fs::File::create_new(path)
            .and_then(|mut f| f.write_all(&bytes))
            .map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(object([
        ("start_tick", string(start_tick.to_string())),
        ("start_digest", string(initial)),
        ("tick", string(grid.tick().to_string())),
        ("tick_s", float(grid.tick_seconds())),
        (
            "digest",
            string(genos_load::hex(&genos_load::sha256(&bytes))),
        ),
        (
            "snapshot_bytes",
            int(i64::try_from(bytes.len()).map_err(|_| "snapshot too large")?),
        ),
        (
            "cpu_tick_us",
            object([
                ("median", percentile(50)),
                ("p95", percentile(95)),
                ("p99", percentile(99)),
            ]),
        ),
        (
            "sum_over_cells_mm",
            object([
                ("initial", float(before)),
                ("incoming", float(incoming)),
                ("outgoing", float(outgoing)),
                ("final", float(water(&grid))),
                (
                    "residual",
                    float(water(&grid) - before - incoming + outgoing),
                ),
            ]),
        ),
    ]))
}

fn sample(air: Air) -> Value {
    object([
        ("temperature_c", float(air.temperature_c)),
        ("dew_point_c", air.dew_point_c().map_or(Value::Null, float)),
        ("humidity_g_kg", float(air.humidity_g_kg)),
        ("relative_humidity", float(air.relative_humidity())),
        ("pressure_pa", float(air.pressure_pa)),
        ("wind_m_s", array(air.wind_m_s.map(float).to_vec())),
        ("density_kg_m3", float(air.density_kg_m3())),
        ("liquid_g_kg", float(air.liquid_g_kg)),
        ("ice_g_kg", float(air.ice_g_kg)),
        ("droplets_m3", float(air.droplet_count_m3())),
        ("aerosol_per_m", float(air.aerosol_per_m)),
        ("visible_per_m", float(air.visible_extinction_per_m())),
    ])
}

fn profile(grid: &WeatherGrid, point: [f64; 3]) -> Result<Value, String> {
    let ray = grid
        .optics_between(point, point, grid.tick(), Band::Visible)
        .ok_or("sample outside grid or altitude range")?;
    let c = &grid.columns()[ray.segments.first().ok_or("missing sample")?.column];
    let s = c.surface;
    Ok(object([
        ("tick", string(grid.tick().to_string())),
        ("ground_m", float(c.ground_m)),
        (
            "surface",
            object([
                ("temperature_c", float(s.temperature_c)),
                ("soil_mm", float(s.soil_mm)),
                ("pond_mm", float(s.pond_mm)),
                ("snow_mm", float(s.snow_mm)),
            ]),
        ),
        ("droplet_radius_m", float(DROPLET_RADIUS_M)),
        ("ice_radius_m", float(ICE_RADIUS_M)),
        (
            "sample",
            sample(
                grid.weather_at(point, grid.tick())
                    .ok_or("missing sample")?,
            ),
        ),
        (
            "layers",
            array(
                c.layers
                    .iter()
                    .zip(LAYER_EDGES_M)
                    .map(|(&air, h)| object([("base_agl_m", float(h)), ("air", sample(air))]))
                    .collect(),
            ),
        ),
    ]))
}

#[test]
fn bank_snapshot_replays_across_process_boundaries() -> Result<(), String> {
    let path = std::env::temp_dir().join(format!("weather-test-{}.bin", std::process::id()));
    let file = path.to_string_lossy().into_owned();
    let args =
        |items: &[&str]| dispatch(&items.iter().map(ToString::to_string).collect::<Vec<_>>());
    let saved = args(&["run", "bank", "3", &file])?;
    let replay = args(&["run", &file, "2"]);
    let profile = args(&["profile", &file, "50", "1", "1"]);
    fs::remove_file(path).map_err(|e| e.to_string())?;
    let restored = replay?;
    assert_eq!(
        saved.get("digest").ok_or("missing digest")?,
        restored.get("start_digest").ok_or("missing saved digest")?
    );
    assert_eq!(
        restored.get("digest").ok_or("missing digest")?,
        args(&["run", "bank", "5"])?
            .get("digest")
            .ok_or("missing digest")?
    );
    let sigma = profile?
        .get("sample")
        .and_then(|v| v.get("visible_per_m"))
        .and_then(Value::as_f64)
        .ok_or("missing sample")?;
    assert!((sigma - 0.01).abs() < 1e-10);
    Ok(())
}
