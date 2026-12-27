use genos_character_outfit::{args, json, save, Body, Result, Set, Value};
fn main() -> Result {
    let help = "soldier-s1-head-v2-swap BODY OUT";
    let Some(a) = args(help) else { return Ok(()) };
    let [input, out] = a.as_slice() else {
        return Err(help.into());
    };
    let body = Body::load(input)?;
    let head: Set = body.part("head")?.iter().copied().collect();
    let ring: Set = body.part("neck_ring")?.iter().copied().collect();
    let eyes: Set = body
        .part("eyeball_l")?
        .iter()
        .chain(body.part("eyeball_r")?)
        .copied()
        .collect();
    let mut remove = Set::new();
    let (mut heads, mut balls, mut bridges) = (0, 0, 0);
    for (id, face) in &body.faces {
        let inside = face.iter().all(|i| head.contains(i));
        if inside {
            remove.insert(*id);
            heads += 1;
        }
        if face.iter().all(|i| eyes.contains(i)) {
            remove.insert(*id);
            balls += 1;
        }
        if !inside && face.iter().filter(|i| ring.contains(i)).count() >= 2 {
            remove.insert(*id);
            bridges += 1;
        }
    }
    if bridges != 28 {
        return Err(format!("expected 28 bridge faces, found {bridges}").into());
    }
    let mut commands = vec![
        json!({"command":"select","mode":"face","by":"ids","faces":remove}),
        json!({"command":"select_delete"}),
    ];
    let mut names = vec![];
    for name in body
        .names
        .iter()
        .filter(|n| body.parent.get(*n).is_some_and(|p| p == "head"))
        .map(String::as_str)
        .chain(["head", "eyeball_l", "eyeball_r"])
    {
        if !names.contains(&name) {
            names.push(name);
            commands.push(json!({"command":"remove_part","name":name}));
        }
    }
    commands.extend([
        json!({"command":"add_template","kind":"head","part":"head","at":[0,1.535,0.0599]}),
        json!({"command":"set_part_parent","name":"head","parent":"body"}),
        json!({"command":"select","mode":"edge","by":"boundary"}),
        json!({"command":"loop_bridge","segments":1}),
        json!({"command":"describe"}),
    ]);
    println!("{heads} head faces, {balls} eyeball faces, {bridges} bridge faces, parts removed {names:?}");
    save(out, &Value::Array(commands))
}
