use genos_mcp::json::{self, Value};
use genos_scene::{water::WidePos, Scene, Vec3};

use crate::value::{list, num, obj, vec3, Args};

pub(super) fn sample(viewed: &Scene, eye: Vec3, args: &Args) -> Result<Value, String> {
    args.only("water_sample", &["scene", "x", "y", "z", "seconds"])?;
    let other = genos_mcp::open_scenes::target(args.0)?.other_scene();
    let scene = other.as_ref().unwrap_or(viewed);
    let point = match (args.f64("x")?, args.f64("y")?, args.f64("z")?) {
        (Some(x), Some(y), Some(z)) => WidePos::new(x, y, z),
        (None, None, None) if other.is_none() => {
            WidePos::new(f64::from(eye.x), f64::from(eye.y), f64::from(eye.z))
        }
        _ => return Err("water_sample needs x, y and z together".into()),
    };
    let seconds = args.f32("seconds")?.unwrap_or(scene.water_seconds);
    let position = [point.x, point.y, point.z];
    if !seconds.is_finite() || !position.iter().all(|value| value.is_finite()) {
        return Err("water_sample needs finite coordinates and seconds".into());
    }
    let sample = scene.water.sample(point, seconds);
    let mut fields = vec![
        (
            "point",
            list(position.into_iter().map(json::float).collect()),
        ),
        ("seconds", json::float(f64::from(seconds))),
        ("hit", Value::Bool(sample.is_some())),
    ];
    if let Some(water) = sample {
        let region = i64::try_from(water.region).map_err(|_| "water region index overflow")?;
        let appearance = scene
            .water
            .appearance(water.region)
            .ok_or("missing appearance for sampled water region")?;
        fields.extend([
            ("region", json::int(region)),
            ("color", vec3(appearance.color)),
            ("clarity", num(f64::from(appearance.clarity))),
            ("surface_y", json::float(water.surface_y)),
            ("displacement_m", num(f64::from(water.displacement))),
            ("foam", num(f64::from(water.foam))),
            (
                "wake_packets",
                json::int(i64::try_from(scene.water.wake_count()).unwrap_or_default()),
            ),
            (
                "river_motion",
                Value::Bool(scene.water.river_motion(water.region).is_some()),
            ),
            ("depth", json::float(f64::from(water.depth))),
            ("immersion", json::float(f64::from(water.immersion))),
            (
                "normal",
                vec3([water.normal.x, water.normal.y, water.normal.z]),
            ),
            (
                "velocity",
                vec3([water.velocity.x, water.velocity.y, water.velocity.z]),
            ),
        ]);
    }
    Ok(obj(fields))
}
