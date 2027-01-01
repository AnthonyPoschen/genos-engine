use genos_lighting_tools::{
    args,
    driver::{pose, Driver},
    voxels::sky,
    Result,
};
use serde_json::json;
fn main() -> Result {
    let help = "skycount PORT [X Y Z YAW PITCH]";
    let Some(a) = args(help) else {
        return Ok(());
    };
    if !matches!(a.len(), 1 | 6) {
        return Err(help.into());
    }
    let d = Driver::attach(a[0].parse()?);
    if a.len() == 6 {
        d.call("scene.camera", pose(&a[1..].join(","))?)?;
        d.call("scene.wait_settled", json!({"timeout_frames":900}))?;
    }
    let camera = &d.get("scene.status")?["camera"];
    let (n, total, share) = sky(&d, camera)?;
    println!(
        "pose {} {} voxels {total} sky-coloured {n} ({share:.3})",
        camera["position"], camera["yaw"]
    );
    Ok(())
}
