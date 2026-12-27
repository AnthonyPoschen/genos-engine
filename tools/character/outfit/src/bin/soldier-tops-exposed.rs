use genos_character_outfit::tops::{newell, ray, strings, wear, worn};
use genos_character_outfit::{args, flag, option, read, Body, HashSet, Result, Set};
fn main() -> Result {
    let Some(mut a) = args("soldier-tops-exposed DOC [--wear slot=option ...] [--list N]") else {
        return Ok(());
    };
    let limit = option(&mut a, "--list", 0usize)?;
    flag(&mut a, "--wear");
    let [path, rest @ ..] = &a[..] else {
        return Err("expected document".into());
    };
    let doc = read(path)?;
    let mut body = Body::parse(&doc)?;
    let opts = worn(
        &doc,
        &mut body,
        &wear(rest.iter().map(String::as_str), false)?,
    )?;
    let mut visible = HashSet::new();
    for (_, o) in &opts {
        for name in strings(&o["parts"]) {
            if body.parts.contains_key(name) {
                visible.extend(body.surface(name)?.0);
            }
        }
    }
    let mut total = 0;
    for (slot, o) in &opts {
        let names = strings(&o["parts"]).collect::<Vec<_>>().join(",");
        let cover = body.mounts(&names, &Set::new())?;
        if cover.is_empty() {
            continue;
        }
        for region in strings(&o["hides"]) {
            if !body.parts.contains_key(region) {
                continue;
            }
            let mut bad = 0;
            let mut samples = vec![];
            for face in body.surface(region)?.0 {
                if !visible.contains(&face) {
                    continue;
                }
                let normal = newell(&body.pos, &face);
                let center = body.mean(&face);
                if normal.length_squared() > 0. && ray(&cover, center, normal, 0.05).is_none() {
                    bad += 1;
                    if samples.len() < limit {
                        samples.push(
                            center
                                .map(|x| (x * 1000.).round_ties_even() / 1000.)
                                .to_array(),
                        );
                    }
                }
            }
            if bad > 0 {
                total += bad;
                let suffix = if samples.is_empty() {
                    String::new()
                } else {
                    format!(" e.g. {samples:?}")
                };
                println!(
                    "{slot}={} {region}: {bad}{suffix}",
                    o["name"].as_str().unwrap_or("none")
                );
            }
        }
    }
    println!("exposed {total}");
    Ok(())
}
