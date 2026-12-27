use genos_character_outfit::{args, percentile, Body, Layer, Result};
fn main() -> Result {
    let Some(a) = args("soldier-s2-clearances DOCUMENT") else {
        return Ok(());
    };
    let [input] = &a[..] else {
        return Err("expected document".into());
    };
    let body = Body::load(input)?;
    let rows: Vec<(String, String, String, f64)> =
        serde_json::from_str(include_str!("../../recipes/clearances.json"))?;
    println!("| Row | Minimum | Measured min | p5 | Vertices under |\n|---|---:|---:|---:|---:|");
    for (name, inner, outer, minimum) in rows {
        let (gaps, _) = Layer::new(&body, &inner)?.gaps(&body.triangles(&outer)?, 0.05);
        let limit = minimum * 1000.;
        if gaps.is_empty() {
            println!("| {name} | {limit:.1} mm | ? mm | ? mm | no covered vertex |");
            continue;
        }
        let under = gaps.iter().filter(|&&g| g < minimum).count();
        let min = gaps.iter().copied().fold(f64::INFINITY, f64::min) * 1000.;
        let p5 = percentile(gaps, 0.05) * 1000.;
        println!("| {name} | {limit:.1} mm | {min:.1} mm | {p5:.1} mm | {under} |");
    }
    Ok(())
}
