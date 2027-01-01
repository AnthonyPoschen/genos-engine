use genos_character_outfit::{
    args, centre, movement, option, round, save, Body, Quat, Result, Value, Vec3,
};
fn axis(points: &[Vec3]) -> (Vec3, Vec3) {
    let mean = centre(points.iter().copied());
    let mut direction = Vec3::NEG_Y;
    for _ in 0..32 {
        direction = points
            .iter()
            .map(|p| {
                let v = *p - mean;
                v * v.dot(direction)
            })
            .sum::<Vec3>()
            .normalize();
    }
    if direction.y > 0. {
        direction = -direction;
    }
    (mean, direction)
}
fn main() -> Result {
    let help = "soldier-s1-arm-fix DOCUMENT OUT [--elbow 0.05] [--forward 0.045] [--radius 0.12]";
    let Some(mut a) = args(help) else {
        return Ok(());
    };
    let shift = option(&mut a, "--elbow", 0.05)?;
    let forward = option(&mut a, "--forward", 0.045)?;
    let radius = option(&mut a, "--radius", 0.12)?;
    let [input, out] = a.as_slice() else {
        return Err(help.into());
    };
    let body = Body::load(input)?;
    let mut commands = vec![];
    let mut roots = vec![];
    let mut add = |i: usize, delta: Vec3| {
        if delta.length() > 1e-7 {
            movement(&mut commands, i, round(delta));
        }
    };
    for (side, sign) in [("l", 1.), ("r", -1.)] {
        let mut ids = body.part(&format!("arm_{side}"))?.to_vec();
        ids.sort_unstable();
        let centres: Vec<_> = ids.chunks(24).map(|ring| body.mean(ring)).collect();
        if centres.len() < 18 {
            return Err("arm needs at least 18 rings".into());
        }
        let (upper, axis_up) = axis(&centres[2..8]);
        let (lower, axis_low) = axis(&centres[9..18]);
        let top = ids[..48]
            .iter()
            .map(|&i| body.pos[i].y)
            .fold(f64::NEG_INFINITY, f64::max);
        let guide = Vec3::new(sign * 0.1975, top - 0.030, upper.z);
        let shoulder = upper + axis_up * (guide - upper).dot(axis_up);
        let rel = upper - lower;
        let dot = axis_up.dot(axis_low);
        let den = 1. - dot * dot;
        if den.abs() < 1e-12 {
            return Err("arm axes are parallel".into());
        }
        let elbow = (upper
            + axis_up * ((dot * axis_low.dot(rel) - axis_up.dot(rel)) / den)
            + lower
            + axis_low * ((axis_low.dot(rel) - dot * axis_up.dot(rel)) / den))
            * 0.5;
        let wrist = body.mean(body.part(&format!("hand_{side}_wrist_ring"))?);
        let lu = elbow.distance(shoulder);
        let lf = elbow.distance(wrist);
        let next = elbow + axis_up * shift;
        let direction = (wrist - next).normalize();
        let rotation = Quat::from_rotation_arc(axis_low, direction);
        for (ring, mid) in ids.chunks(24).zip(centres) {
            let ratio = (mid - shoulder).dot(axis_up) / lu;
            for &i in ring {
                let point = body.pos[i];
                let (delta, travel) = if ratio <= 1. {
                    (axis_up * ratio.max(0.) * shift, ratio.max(0.) * lu)
                } else {
                    let offset = point - elbow;
                    let along = offset.dot(axis_low);
                    (
                        next + direction * along * wrist.distance(next) / lf
                            + rotation * (offset - axis_low * along)
                            - point,
                        lu + (mid - elbow).dot(axis_low),
                    )
                };
                add(
                    i,
                    delta + Vec3::Z * forward * (1. - (travel / (lu + lf)).clamp(0., 1.)),
                );
            }
        }
        roots.extend(ids[..24].iter().map(|&i| body.pos[i]));
    }
    let torso = torso_vertices(&body)?;
    for i in torso {
        let min = roots
            .iter()
            .map(|root| body.pos[i].distance(*root))
            .fold(f64::INFINITY, f64::min);
        if min < radius {
            add(
                i,
                Vec3::Z * forward * 0.5 * (1. + (std::f64::consts::PI * min / radius).cos()),
            );
        }
    }
    println!("{} vertices moved", commands.len() / 2);
    save(out, &Value::Array(commands))
}
fn torso_vertices(body: &Body) -> Result<genos_character_outfit::Set> {
    let mut torso = body.tree("body")?;
    for part in [
        "arm_l",
        "arm_r",
        "hand_l",
        "hand_r",
        "head",
        "eyeball_l",
        "eyeball_r",
        "leg_l",
        "leg_r",
    ] {
        torso = &torso - &body.tree(part)?;
    }
    Ok(torso)
}
