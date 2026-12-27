use genos_character_outfit::tops::{ray, strings, wear, worn};
use genos_character_outfit::{
    args, flag, option, percentile, points, read, tris, BTreeMap, Body, HashSet, Result,
};
fn main() -> Result {
    let Some(mut a) =
        args("soldier-tops-gaps DOC GEAR UNDER,... [--wear slot=option ...] [--except PART,...]")
    else {
        return Ok(());
    };
    let except = option(&mut a, "--except", String::new())?;
    flag(&mut a, "--wear");
    let [path, gear, under, rest @ ..] = &a[..] else {
        return Err("expected document gear under".into());
    };
    let doc = read(path)?;
    let mut body = Body::parse(&doc)?;
    let opts = worn(
        &doc,
        &mut body,
        &wear(rest.iter().map(String::as_str), false)?,
    )?;
    let mut hidden = HashSet::new();
    let mut parts = HashSet::new();
    for (_, o) in &opts {
        parts.extend(strings(&o["parts"]));
        if strings(&o["parts"]).any(|s| s == gear) {
            continue;
        }
        for r in strings(&o["hides"]) {
            if body.parts.contains_key(r) {
                hidden.extend(body.surface(r)?.0);
            }
        }
    }
    let mut faces = vec![];
    for name in under
        .split(',')
        .filter(|s| *s == "body" || parts.contains(s))
    {
        faces.extend(body.surface(name)?.0);
    }
    faces.retain(|f| !hidden.contains(f));
    let tri = points(&body.pos, &tris(&faces));
    let skip = body.union(
        &except
            .split(',')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>(),
    )?;
    let vs = body.tree(gear)?;
    let normals = body.normals(Some(&vs));
    let mut kids = vec![];
    for name in &body.names {
        if body.parent.get(name) == Some(gear) {
            kids.push((name, body.tree(name)?));
        }
    }
    let mut by = BTreeMap::<String, Vec<f64>>::new();
    let mut all = vec![];
    for v in &vs - &skip {
        let p = body.pos[v];
        if let Some(t) = ray(&tri, p, normals[v], 0.05) {
            let owner = kids
                .iter()
                .find(|(_, s)| s.contains(&v))
                .map_or(gear, |(name, _)| name);
            by.entry(owner.clone()).or_default().push(t);
            by.entry(format!("y{:.2}", (p.y / 0.05).round_ties_even() * 0.05))
                .or_default()
                .push(t);
            all.push(t);
        }
    }
    println!(
        "{gear} judged {} p95 {:.1} mm",
        all.len(),
        1000. * percentile(all, 0.95)
    );
    let mut rows: Vec<_> = by
        .into_iter()
        .map(|(name, ts)| (percentile(ts.clone(), 0.95), name, ts))
        .collect();
    rows.sort_by(|x, y| y.0.total_cmp(&x.0));
    for (p95, name, ts) in rows {
        let max = ts.iter().copied().fold(0., f64::max);
        println!(
            "  {name}: n {} p50 {:.1} p95 {:.1} max {:.1}",
            ts.len(),
            percentile(ts, 0.5) * 1000.,
            p95 * 1000.,
            max * 1000.
        );
    }
    Ok(())
}
