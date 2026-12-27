use genos_character_outfit::{args, BTreeMap, Body, Result};
fn main() -> Result {
    let help = "soldier-s2-budget DOCUMENT";
    let Some(a) = args(help) else { return Ok(()) };
    let [path] = a.as_slice() else {
        return Err(help.into());
    };
    let body = Body::load(path)?;
    let budgets = BTreeMap::from([
        ("hair", 1200),
        ("coat", 7500),
        ("trousers", 6000),
        ("boots", 4400),
        ("gloves", 2800),
        ("armour", 6000),
        ("pouches", 4500),
        ("helmet", 4000),
        ("eyewear", 600),
        ("knee_pads", 800),
        ("belt_holster", 1500),
        ("hydration", 1000),
    ]);
    let mut counts = BTreeMap::<&str, usize>::new();
    for name in &body.names {
        if name == "body" || body.parent.contains_key(name) {
            continue;
        }
        let vs = body.tree(name)?;
        let key = match name.as_str() {
            "belt" | "holster" => "belt_holster",
            "back" => "hydration",
            n if n.starts_with("pouch_") => "pouches",
            n => n,
        };
        *counts.entry(key).or_default() += body
            .faces
            .iter()
            .filter(|(_, f)| f.iter().all(|i| vs.contains(i)))
            .count();
    }
    let mut total = 0;
    for (name, n) in counts {
        let (budget, verdict) = budgets.get(name).map_or_else(
            || ("-".into(), ""),
            |&b| {
                (
                    b.to_string(),
                    if n.abs_diff(b) * 10 <= b { "ok" } else { "OUT" },
                )
            },
        );
        total += n;
        println!("{name:14} {n:6} / {budget:>6} {verdict}");
    }
    println!("{:14} {total:6}", "kit total");
    Ok(())
}
