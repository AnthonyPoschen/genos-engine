use genos_lighting_tools::{
    args,
    driver::Driver,
    option,
    voxels::{point, walk, Walk},
    Result,
};
use serde_json::json;
fn main() -> Result {
    let help = "wiggle_steps PORT LABEL [PROBE_JSON] [--step 0.006] [--mode yaw|strafe|walk]";
    let Some(mut a) = args(help) else {
        return Ok(());
    };
    let env = std::env::vars_os().collect::<std::collections::BTreeMap<_, _>>();
    let default = |k: &str| env.get(std::ffi::OsStr::new(k)).and_then(|v| v.to_str());
    let step = option(&mut a, "--step", default("STEP").unwrap_or("0.006"))?.parse()?;
    let mode = option(&mut a, "--mode", default("MODE").unwrap_or("yaw"))?;
    if !matches!(a.len(), 2 | 3) {
        return Err(help.into());
    }
    let d = Driver::attach(a[0].parse()?);
    let status = d.get("scene.status")?;
    let cam = &status["camera"];
    let camera = json!({"position":cam["position"],"yaw":cam["yaw"],"pitch":cam["pitch"]});
    let probe = a
        .get(2)
        .map(|p| point(&serde_json::from_str(p)?))
        .transpose()?;
    d.call("scene.camera", camera.clone())?;
    d.call("scene.wait_settled", json!({"timeout_frames":600}))?;
    let result = d.paused(|| {
        walk(
            &d,
            &camera,
            &Walk {
                label: Some(&a[1]),
                mode: &mode,
                step,
                probe,
            },
        )
    });
    d.call("scene.camera", camera)?;
    let c = result?;
    println!(
        "SUM kept_key {} kept_seat {} changed>10% {} new voxels {}",
        c.kept, c.seated, c.big, c.new
    );
    Ok(())
}
