use genos_lighting_tools::{args, files, frame::Frame, grid, option, Result};
use std::process::ExitCode;
fn main() -> Result<ExitCode> {
    let Some(mut a)=args("grid_metric DIR [--tile 8] [--tol 0.02] [--stride 1] [--max-grid SCORE] [--max-converge FRAMES] | --self-test")else{return Ok(ExitCode::SUCCESS);};
    if a == ["--self-test"] {
        grid::self_test();
        return Ok(ExitCode::SUCCESS);
    }
    let tile = option(&mut a, "--tile", "8")?.parse()?;
    let tol = option(&mut a, "--tol", "0.02")?.parse()?;
    let stride = option(&mut a, "--stride", "1")?.parse()?;
    let grid = option(&mut a, "--max-grid", "inf")?.parse::<f64>()?;
    let max = option(&mut a, "--max-converge", "inf")?.parse::<f64>()?;
    if a.len() != 1 || tile == 0 || stride == 0 {
        return Err("need DIR, positive tile and stride".into());
    }
    let paths = files(a[0].as_ref(), "png", true)?;
    if paths.len() < 2 {
        eprintln!("need at least 2 frames in {}", a[0]);
        return Ok(ExitCode::from(2));
    }
    let frames = paths
        .iter()
        .map(|p| Ok(Frame::display(p)?.tiles(tile)))
        .collect::<Result<Vec<_>>>()?;
    let r = grid::analyse(&frames, tol, stride);
    println!("{}", genos_json::encode(&r));
    if r.get("grid_worst").and_then(genos_json::Value::as_f64) > Some(grid)
        || r.get("converge_frames").and_then(genos_json::Value::as_f64) > Some(max)
    {
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}
