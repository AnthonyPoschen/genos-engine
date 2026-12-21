use crate::value::{list, num, obj, vec3, Args};
use crate::Host;
use genos_mcp::json::Value;
use genos_render::Projector;

fn cone(item: &Value) -> Result<Projector, String> {
    let args = Args(item);
    args.only(
        "projector",
        &["origin", "direction", "color", "range", "radius", "spread"],
    )?;
    let light = Projector {
        origin: args.vec3("origin")?.ok_or("missing origin")?,
        direction: args.vec3("direction")?.ok_or("missing direction")?,
        color: args.rgb("color")?.ok_or("missing color")?,
        range: args.f32("range")?.ok_or("missing range")?,
        radius: args.f32("radius")?.ok_or("missing radius")?,
        spread: args.f32("spread")?.ok_or("missing spread")?,
    };
    if light.range <= 0.0 || light.direction.length_squared() <= f32::MIN_POSITIVE {
        return Err("a projector needs a positive range and a nonzero direction".into());
    }
    if light.radius < 0.0 || light.spread < 0.0 || light.radius + light.spread == 0.0 {
        return Err(
            "a projector needs a positive radius or spread and neither may be negative".into(),
        );
    }
    Ok(light)
}

pub(super) fn command(host: &mut dyn Host, args: &Args) -> Result<Value, String> {
    args.only("projectors", &["items"])?;
    let lights = host.projectors().ok_or("this host has no moving lights")?;
    if let Some(items) = args.0.get("items") {
        let rows = items.as_array().ok_or("items must be a list")?;
        if rows.len() > 2 {
            return Err("at most two projectors can be active".into());
        }
        *lights = rows.iter().map(cone).collect::<Result<_, _>>()?;
    }
    Ok(list(
        lights
            .iter()
            .map(|light| {
                let p = light.origin;
                let d = light.direction;
                obj(vec![
                    ("origin", vec3([p.x, p.y, p.z])),
                    ("direction", vec3([d.x, d.y, d.z])),
                    ("color", vec3(light.color)),
                    ("range", num(f64::from(light.range))),
                    ("radius", num(f64::from(light.radius))),
                    ("spread", num(f64::from(light.spread))),
                ])
            })
            .collect(),
    ))
}
