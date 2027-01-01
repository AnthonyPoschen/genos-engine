use genos_character_outfit::{
    args, interp, json, movement, nearest, option, round, save, Body, Result, Vec3,
};
fn main() -> Result {
    let Some(mut a) = args("soldier-s2-ease DOCUMENT trousers|coat|boots OUT [--scale 1]") else {
        return Ok(());
    };
    let scale = option(&mut a, "--scale", 1.)?;
    let [input, part, out] = &a[..] else {
        return Err("expected document part out".into());
    };
    let b = Body::load(input)?;
    let body = &(&b.tree("body")? - &b.tree("eyeball_l")?) - &b.tree("eyeball_r")?;
    let ns = b.normals(Some(&body));
    let ids: Vec<_> = body.into_iter().collect();
    let wrists = [
        b.mean(b.part("hand_l_wrist_ring")?),
        b.mean(b.part("hand_r_wrist_ring")?),
    ];
    let mut commands = vec![];
    for i in b.tree(part)? {
        let p = b.pos[i];
        let extra = scale
            * match part.as_str() {
                "trousers" => interp(
                    p.y,
                    &[
                        (0., 0.),
                        (0.2, 0.),
                        (0.215, 0.004),
                        (0.235, 0.016),
                        (0.265, 0.014),
                        (0.30, 0.009),
                        (0.5, 0.009),
                        (0.7, 0.006),
                        (0.85, 0.002),
                        (0.95, 0.),
                    ],
                ),
                "coat" if p.x.abs() > 0.17 && p.y > 1. => {
                    let d = wrists[0].distance(p).min(wrists[1].distance(p));
                    0.013 + 0.005 * ((0.12 - d) / 0.05).clamp(0., 1.)
                }
                "coat" => 0.003,
                "boots" if p.y > 0.08 && p.y < 0.215 => 0.005,
                "boots" if p.y <= 0.08 && p.z > 0.10 => 0.004,
                "boots" => 0.,
                _ => return Err("unknown garment".into()),
            };
        if extra > 1e-5 {
            let normal = nearest(&b.pos, &ids, p, 6)
                .iter()
                .map(|&j| ns[j])
                .sum::<Vec3>()
                .normalize_or_zero();
            movement(&mut commands, i, round(normal * extra));
        }
    }
    println!("{part}: {} vertices eased", commands.len() / 2);
    save(out, &json!(commands))
}
