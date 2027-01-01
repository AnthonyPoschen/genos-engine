use genos_character_outfit::{
    args, closest, json, movement, option, percentile, round, save, Body, Result, Vec3,
};
fn main() -> Result {
    let Some(mut a)=args("soldier-s2-coat-tuck DOCUMENT OUT [--gap 0.007] [--full 1.035] [--top 1.075] [--hem 0.986] [--torso 0.24]") else{return Ok(())};
    let gap = option(&mut a, "--gap", 0.007)?;
    let full = option(&mut a, "--full", 1.035)?;
    let top = option(&mut a, "--top", 1.075)?;
    let hem = option(&mut a, "--hem", 0.986)?;
    let torso = option(&mut a, "--torso", 0.24)?;
    let [input, out] = &a[..] else {
        return Err("expected document out".into());
    };
    let b = Body::load(input)?;
    let tt = b.triangles("trousers")?;
    let vs = b.tree("coat")?;
    let mut commands = vec![];
    let mut gaps = vec![];
    for &i in &vs {
        let p = b.pos[i];
        if p.y >= top || p.x.abs() >= torso {
            continue;
        }
        let (distance, q) = closest(p, &tt, 0.06);
        let mut delta = Vec3::Y * (hem - p.y).max(0.);
        if distance.is_finite() {
            gaps.push(distance);
            if distance > gap && p.distance(q) > 1e-9 {
                delta += (q - p).normalize()
                    * (distance - gap)
                    * ((top - p.y) / (top - full)).clamp(0., 1.);
            }
        }
        if delta.length() > 1e-5 {
            movement(&mut commands, i, round(delta));
        }
    }
    println!(
        "coat_tuck: {} of {} coat vertices moved (median gap over the trousers before {:.1} mm)",
        commands.len() / 2,
        vs.len(),
        percentile(gaps, 0.5) * 1000.
    );
    save(out, &json!(commands))
}
