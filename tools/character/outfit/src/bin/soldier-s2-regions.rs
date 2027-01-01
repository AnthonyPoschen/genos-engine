use genos_character_outfit::{
    args, centre, json, movement, option, ray_hits, rim_height, round, save, Body, Commands,
    Result, Set, Vec3,
};
fn tuck(body: &Body, c: &mut Commands, factor: f64) -> Result {
    c.push(json!({"command":"checkpoint","name":"before_ear_tuck"}));
    let before = c.len();
    let hair = body.triangles("hair")?;
    for (side, sgn) in [("ear_l", 1.), ("ear_r", -1.)] {
        let ear = body.tree(side)?;
        let origins: Vec<_> = ear.iter().map(|&i| body.pos[i].with_x(sgn * 0.3)).collect();
        let hits = ray_hits(&origins, &vec![-sgn * Vec3::X; ear.len()], &hair, 0.3).0;
        let stay: Vec<_> = ear
            .iter()
            .zip(hits)
            .filter(|(_, h)| h.is_finite())
            .map(|(&i, _)| body.pos[i])
            .collect();
        for i in ear {
            let p = body.pos[i];
            let h = sgn * p.x - 0.075;
            let near = stay.iter().map(|q| p.distance(*q)).fold(0.01, f64::min);
            let w = ((p.y - 1.66) / 0.02).clamp(0., 1.) * near / 0.01;
            let delta = h * w * (factor - 1.);
            if h > 0. && delta < 0. {
                movement(c, i, round(Vec3::X * sgn * delta));
            }
        }
    }
    c.push(json!({"command":"record_slot_shape","name":"ear_tuck","base":"before_ear_tuck"}));
    println!("ear_tuck: {} ear vertices", (c.len() - before) / 2);
    Ok(())
}
fn main() -> Result {
    let Some(mut a) = args("soldier-s2-regions DOCUMENT OUT [--tuck 0.6]") else {
        return Ok(());
    };
    let factor = option(&mut a, "--tuck", 0.6)?;
    let [input, out] = &a[..] else {
        return Err("expected document out".into());
    };
    let b = Body::load(input)?;
    let mut c = vec![];
    let mut add = |name: &str, parent: &str, vs: &Set| {
        if b.parts.contains_key(name) {
            c.push(json!({"command":"remove_part","name":name}));
        }
        c.push(json!({"command":"add_part","name":name,"parent":parent,"vertices":vs}));
        println!("{name}: {} vertices under {parent}", vs.len());
    };
    let rim = b
        .tree("boots")?
        .iter()
        .map(|&i| b.pos[i].y)
        .fold(f64::NEG_INFINITY, f64::max)
        - 0.02;
    let mut legs = &b.tree("leg_l")? | &b.tree("leg_r")?;
    legs.retain(|&i| b.pos[i].y < rim - 0.035);
    add("feet", "body", &legs);
    let mut hands = Set::new();
    for side in ["l", "r"] {
        hands.extend(
            &b.tree(&format!("hand_{side}"))? - &b.tree(&format!("hand_{side}_wrist_ring"))?,
        );
    }
    add("hands", "body", &hands);
    for side in ["l", "r"] {
        let ring = centre(
            b.tree(&format!("hand_{side}_wrist_ring"))?
                .iter()
                .map(|&i| b.pos[i]),
        );
        let mut arm = b.tree(&format!("arm_{side}"))?;
        arm.retain(|&i| (0.035..=0.24).contains(&ring.distance(b.pos[i])));
        add(&format!("forearm_{side}"), "body", &arm);
    }
    let mut hair = b.tree("hair")?;
    hair.retain(|&i| b.pos[i].y > rim_height(b.pos[i] - Vec3::new(0., 1.665, 0.060)) + 0.012);
    add("hair_top", "hair", &hair);
    tuck(&b, &mut c, factor)?;
    for (slot, option, hides) in [
        ("boots", "combat_boots", vec!["feet"]),
        ("gloves", "combat_gloves", vec!["hands"]),
        ("top", "ocp_coat", vec!["forearm_l", "forearm_r"]),
        ("helmet", "ihps_cover", vec!["hair_top"]),
    ] {
        let mut cmd =
            json!({"command":"set_option_effects","slot":slot,"option":option,"hides":hides});
        if slot == "helmet" {
            cmd["shapes"] = json!({"ear_tuck":1});
        }
        c.push(cmd);
    }
    save(out, &json!(c))
}
