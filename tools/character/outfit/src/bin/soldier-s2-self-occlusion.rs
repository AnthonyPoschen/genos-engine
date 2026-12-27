use genos_character_outfit::{args, option, percentile, read, slots, Body, Layer, Result};
fn main() -> Result {
    let Some(mut a) = args("soldier-s2-self-occlusion DOCUMENT [--reach 0.05]") else {
        return Ok(());
    };
    let reach = option(&mut a, "--reach", 0.05)?;
    let [input] = &a[..] else {
        return Err("expected document".into());
    };
    let doc = read(input)?;
    let body = Body::parse(&doc)?;
    let names = slots(&doc, true)?;
    let mut old = 0;
    println!("| Inner | Outer | Old-rule vertices | Own surface behind (median mm) | Outer behind (median mm) | Own before outer | Sample vertex |\n|---|---|---:|---:|---:|---:|---|");
    for (i, (_, inner)) in names.iter().enumerate() {
        let layer = Layer::new(&body, inner)?;
        for (_, outer) in &names[i + 1..] {
            let (_, hits) = layer.gaps(&body.triangles(outer)?, reach);
            let Some(worst) = hits.iter().max_by(|a, b| a.back.total_cmp(&b.back)) else {
                continue;
            };
            old += 1;
            let first = hits.iter().filter(|h| h.own < h.back - 1e-4).count();
            let own = percentile(
                hits.iter()
                    .filter(|h| h.own.is_finite())
                    .map(|h| h.own)
                    .collect(),
                0.5,
            );
            let distance = percentile(hits.iter().map(|h| h.back).collect(), 0.5);
            let sample = worst
                .pos
                .map(|x| (x * 1000.).round_ties_even() / 1000.)
                .to_array();
            let count = hits.len();
            println!(
                "| {inner} | {outer} | {count} | {:.1} | {:.1} | {first} of {count} | {sample:?} |",
                own * 1000.,
                distance * 1000.
            );
        }
    }
    println!(
        "\npairs failing under the old rule: {old} of {}",
        names.len() * names.len().saturating_sub(1) / 2
    );
    Ok(())
}
