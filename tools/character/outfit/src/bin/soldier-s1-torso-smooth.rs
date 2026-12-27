use genos_character_outfit::{args, movement, option, save, Body, Result, Set, Value, Vec3};
fn main() -> Result {
    let help = "soldier-s1-torso-smooth BODY OUT [--sigma-x 0.02] [--sigma-y 0.025]";
    let Some(mut a) = args(help) else {
        return Ok(());
    };
    let sx = option(&mut a, "--sigma-x", 0.02)?;
    let sy = option(&mut a, "--sigma-y", 0.025)?;
    let [input, out] = a.as_slice() else {
        return Err(help.into());
    };
    let body = Body::load(input)?;
    let mut commands = vec![];
    let ns = body.normals(None);
    let skip: Set = body
        .parts
        .iter()
        .filter(|(k, _)| {
            ["arm_", "hand_", "leg_", "head", "eye", "ear"]
                .iter()
                .any(|s| k.starts_with(s))
        })
        .flat_map(|(_, v)| v.iter().copied())
        .collect();
    for side in [1., -1.] {
        let region: Vec<_> = body
            .vertices
            .iter()
            .copied()
            .filter(|&i| {
                let p = body.pos[i];
                !skip.contains(&i)
                    && p.x.abs() <= 0.16
                    && (0.92..=1.43).contains(&p.y)
                    && side * ns[i].z > 0.4
            })
            .collect();
        for &i in &region {
            let p = body.pos[i];
            let (mut weights, mut sum) = (0., 0.);
            for &j in &region {
                let q = body.pos[j];
                let dx = (q.x - p.x) / sx;
                let dy = (q.y - p.y) / sy;
                if dx.abs() <= 3. && dy.abs() <= 3. {
                    let w = (-0.5 * (dx * dx + dy * dy)).exp();
                    weights += w;
                    sum += w * q.z;
                }
            }
            let fade = ((0.16 - p.x.abs()) / 0.03).clamp(0., 1.)
                * ((p.y - 0.92).min(1.43 - p.y) / 0.04).clamp(0., 1.);
            let turn = ((side * ns[i].z - 0.4) / 0.35).clamp(0., 1.);
            let dz = (sum / weights - p.z) * fade * turn;
            if dz.abs() > 1e-5 {
                movement(&mut commands, i, Vec3::Z * dz);
            }
        }
    }
    println!("{} vertices moved", commands.len() / 2);
    save(out, &Value::Array(commands))
}
