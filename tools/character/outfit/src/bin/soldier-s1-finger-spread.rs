use genos_character_outfit::{args, centre, movement, option, round, save, Body, Result, Value};
fn main() -> Result {
    let help = "soldier-s1-finger-spread DOCUMENT OUT [--spread 0.002] [--ramp 0.035]";
    let Some(mut a) = args(help) else {
        return Ok(());
    };
    let spread = option(&mut a, "--spread", 0.002)?;
    let ramp = option(&mut a, "--ramp", 0.035)?;
    let [input, out] = a.as_slice() else {
        return Err(help.into());
    };
    let body = Body::load(input)?;
    let mut commands = vec![];
    for side in ["l", "r"] {
        let hand = |part: &str| body.part(&format!("hand_{side}_{part}"));
        let wrist = body.mean(hand("wrist_ring")?);
        let mut fingers = vec![];
        for (part, share) in [
            ("index", 1.5),
            ("middle", 0.5),
            ("ring", -0.5),
            ("pinky", -1.5),
        ] {
            let ids = hand(part)?;
            let mut nearest = ids.to_vec();
            nearest.sort_by(|&i, &j| {
                body.pos[i]
                    .distance(wrist)
                    .total_cmp(&body.pos[j].distance(wrist))
            });
            let edge = body.pos[nearest[(ids.len() - 1) / 10]].distance(wrist);
            let root = centre(
                ids.iter()
                    .map(|&i| body.pos[i])
                    .filter(|v| v.distance(wrist) <= edge),
            );
            fingers.push((ids, root, share));
        }
        let lateral = (fingers[0].1 - fingers[3].1).normalize();
        for (ids, root, share) in fingers {
            for &i in ids {
                let delta =
                    lateral * share * spread * (body.pos[i].distance(root) / ramp).clamp(0., 1.);
                if delta.length() > 1e-7 {
                    movement(&mut commands, i, round(delta));
                }
            }
        }
    }
    println!("{} vertices moved", commands.len() / 2);
    save(out, &Value::Array(commands))
}
