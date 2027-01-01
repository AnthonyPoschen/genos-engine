use crate::{
    driver::{list, num, Driver},
    mean, number, Result,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
pub type Voxels = BTreeMap<String, Value>;
/// # Errors
/// A vector is missing or has invalid coordinates.
pub fn point(value: &Value) -> Result<[f64; 3]> {
    let [x, y, z] = list(value)? else {
        return Err("expected three coordinates".into());
    };
    let coordinate = |q: &Value| q.as_f64().ok_or("invalid coordinate");
    Ok([coordinate(x)?, coordinate(y)?, coordinate(z)?])
}
/// # Errors
/// The probe command fails or returns no voxel array.
pub fn sample(d: &Driver, around: [f64; 3], radius: f64) -> Result<Voxels> {
    let reply = d.call(
        "lighting.level0_voxels",
        json!({"around":around,"radius":radius}),
    )?;
    Ok(list(&reply["voxels"])?
        .iter()
        .map(|v| {
            (
                format!("{}:{}:{}", v["cell"], v["level"], v["axis"]),
                v.clone(),
            )
        })
        .collect())
}
/// # Errors
/// A camera or voxel reply is invalid.
pub fn sky(driver: &Driver, camera: &Value) -> Result<(usize, usize, f64)> {
    let [x, y, z] = point(&camera["position"])?;
    let yaw = num(camera, "yaw")?;
    let pitch = num(camera, "pitch")?;
    let mut seen = Voxels::new();
    for distance in 2..=6 {
        let forward = f64::from(distance) * pitch.cos();
        for dy in [-1.5, -0.5, 0.5] {
            for sx in [-1.5, 0., 1.5] {
                let query = [
                    x + forward * yaw.sin() + sx * yaw.cos(),
                    y + f64::from(distance) * pitch.sin() + dy,
                    z - forward * yaw.cos() + sx * yaw.sin(),
                ];
                seen.extend(sample(driver, query, 1.3)?);
            }
        }
    }
    let mut sky = 0;
    for v in seen.values() {
        let [red, _, blue] = point(&v["radiance"])?;
        sky += usize::from(blue / red.max(1e-6) > 0.6);
    }
    Ok((sky, seen.len(), number(sky) / number(seen.len().max(1))))
}
#[derive(Default)]
pub struct Changes {
    pub kept: usize,
    pub seated: usize,
    pub big: usize,
    pub new: usize,
}
fn compare(now: &Voxels, prev: &Voxels) -> Result<(Changes, f64)> {
    let mut c = Changes::default();
    let mut changes = vec![];
    for (key, v) in now {
        let Some(old) = prev.get(key) else {
            c.new += 1;
            continue;
        };
        c.kept += 1;
        let a = point(&v["position"])?;
        let b = point(&old["position"])?;
        c.seated += usize::from(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4));
        let l = mean(&point(&v["radiance"])?);
        let before = mean(&point(&old["radiance"])?);
        let change = (l - before).abs() / l.max(before).max(1e-6);
        c.big += usize::from(change > 0.1);
        changes.push(change);
    }
    Ok((c, mean(&changes)))
}
pub struct Walk<'a> {
    pub label: Option<&'a str>,
    pub mode: &'a str,
    pub step: f64,
    pub probe: Option<[f64; 3]>,
}
/// # Errors
/// The camera, capture or voxel sampling command fails.
pub fn walk(d: &Driver, camera: &Value, opts: &Walk) -> Result<Changes> {
    let [x, y, z] = point(&camera["position"])?;
    let yaw = num(camera, "yaw")?;
    let probe = opts
        .probe
        .unwrap_or([x + 3.2 * yaw.sin(), y + 2.4, z - 3.2 * yaw.cos()]);
    let mut total = Changes::default();
    let mut prev = Voxels::new();
    let end = if opts.label.is_some() { -12 } else { 0 };
    if opts.label.is_some() {
        println!("probe {probe:.2?}\nstep dyaw voxels kept_key kept_seat changed>10% mean_rel_change min_slots levels");
    }
    for (i, k) in (0..=12)
        .chain((end..12).rev())
        .chain(end + 1..=0)
        .enumerate()
    {
        let delta = opts.step * f64::from(k);
        let mut pose = camera.clone();
        match opts.mode {
            "strafe" => pose["position"] = json!([x + delta * yaw.cos(), y, z + delta * yaw.sin()]),
            "walk" => pose["position"] = json!([x + delta * yaw.sin(), y, z - delta * yaw.cos()]),
            _ => pose["yaw"] = json!(yaw + delta),
        }
        d.call("scene.camera", pose)?;
        d.call("scene.step", json!({"frames":1}))?;
        if let Some(label) = opts.label {
            d.call("capture.capture",json!({"path":format!("{label}/step-{i:03}.png"),"mode":"bounce","width":847,"height":688}))?;
        }
        let now = sample(d, probe, 1.)?;
        if i > 0 {
            let (changes, avg) = compare(&now, &prev)?;
            if opts.label.is_some() {
                let levels: BTreeSet<_> =
                    now.values().filter_map(|v| v["level"].as_i64()).collect();
                let slots = now
                    .values()
                    .filter_map(|v| v["slots"].as_i64())
                    .min()
                    .unwrap_or(0);
                println!(
                    "{i} {delta:.3} {} {} {} {} {avg:.3} {slots} {:?}",
                    now.len(),
                    changes.kept,
                    changes.seated,
                    changes.big,
                    levels.into_iter().collect::<Vec<_>>()
                );
            }
            total.kept += changes.kept;
            total.seated += changes.seated;
            total.big += changes.big;
            total.new += changes.new;
        }
        prev = now;
    }
    Ok(total)
}
