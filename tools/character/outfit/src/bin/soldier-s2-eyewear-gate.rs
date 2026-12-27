use genos_character_outfit::{
    args, bounds, centre, percentile, ray_hits, BTreeMap, Body, Layer, Result, Vec3,
};
use std::process::ExitCode;
fn bins(data: &[Vec3], axis: usize, size: f64) -> Vec<Vec<Vec3>> {
    let mut map = BTreeMap::new();
    for &p in data {
        map.entry(((p[axis] / size).round_ties_even() + 0.).to_bits())
            .or_insert_with(Vec::new)
            .push(p);
    }
    map.into_values().collect()
}
fn main() -> Result<ExitCode> {
    let Some(a) = args("soldier-s2-eyewear-gate DOCUMENT") else {
        return Ok(ExitCode::SUCCESS);
    };
    let [input] = &a[..] else {
        return Err("expected document".into());
    };
    let body = Body::load(input)?;
    let mut results = vec![];
    let mut check = |name: &str, value: f64, lo: f64, hi: f64, unit: &str| {
        let pass = (lo..=hi).contains(&value);
        results.push(pass);
        println!(
            "{name:28} {} {value:7.1} {unit}  (band {lo} to {hi})",
            if pass { "ok  " } else { "FAIL" }
        );
    };
    lens(&body, &mut check)?;
    for arm in ["temple_l", "temple_r"] {
        if !body.parts.contains_key(arm) {
            check(arm, f64::NAN, 0., 0., "missing");
            continue;
        }
        let data: Vec<_> = body.tree(arm)?.iter().map(|&i| body.pos[i]).collect();
        let sizes: Vec<_> = bins(&data, 2, 0.006)
            .iter()
            .filter(|pts| pts.len() >= 4 && (pts[0].z / 0.006).round_ties_even() * 0.006 > -0.005)
            .map(|pts| {
                let (lo, hi) = bounds(pts);
                hi - lo
            })
            .collect();
        check(
            &format!("{arm} height"),
            percentile(sizes.iter().map(|v| v.y).collect(), 0.5) * 1000.,
            3.,
            5.,
            "mm",
        );
        check(
            &format!("{arm} thickness"),
            percentile(sizes.iter().map(|v| v.x).collect(), 0.5) * 1000.,
            1.5,
            3.,
            "mm",
        );
    }
    let has = body.parts.contains_key("nose_pads");
    results.push(has);
    println!(
        "{:28} {}",
        "nose pads",
        if has { "ok   present" } else { "FAIL missing" }
    );
    let pass = results.iter().filter(|&&v| v).count();
    println!("eyewear gate: {pass} of {} checks pass", results.len());
    Ok(if pass == results.len() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
fn lens(body: &Body, check: &mut impl FnMut(&str, f64, f64, f64, &str)) -> Result {
    let layer = Layer::new(body, "eyewear_lens")?;
    let origin = Vec3::new(
        0.,
        centre(layer.pos.iter().copied()).y,
        bounds(&layer.pos).0.z - 0.05,
    );
    let mut outer = vec![];
    let mut dirs = vec![];
    let mut origins = vec![];
    for (&p, &n) in layer.pos.iter().zip(&layer.normals) {
        if n.dot(p - origin) > 0. {
            outer.push(p);
            dirs.push(-n);
            origins.push(p - n * 1e-5);
        }
    }
    let thickness: Vec<_> = ray_hits(&origins, &dirs, &layer.triangles, 0.02)
        .0
        .into_iter()
        .filter(|h| h.is_finite())
        .map(|h| h * 1000.)
        .collect();
    check(
        "lens thickness median",
        percentile(thickness.clone(), 0.5),
        2.,
        3.,
        "mm",
    );
    check(
        "lens thickness p95",
        percentile(thickness, 0.95),
        0.,
        3.5,
        "mm",
    );
    let (lo, hi) = bounds(&outer);
    let mid = f64::midpoint(lo.y, hi.y);
    let mut band: Vec<_> = outer
        .iter()
        .copied()
        .filter(|p| (p.y - mid).abs() < 0.006)
        .collect();
    band.sort_by(|a, b| a.x.total_cmp(&b.x));
    let end = *band.last().ok_or("empty lens band")?;
    let delta = end - band[band.len().saturating_sub((band.len() / 12).max(3))];
    check(
        "wrap at the lens end",
        delta.z.abs().atan2(delta.x.abs()).to_degrees(),
        55.,
        90.,
        "deg",
    );
    let center = band
        .iter()
        .min_by(|a, b| a.x.abs().total_cmp(&b.x.abs()))
        .ok_or("empty band")?;
    check(
        "lens end behind the centre",
        (center.z - end.z) * 1000.,
        40.,
        200.,
        "mm",
    );
    let height = bins(&outer, 0, 0.004)
        .iter()
        .map(|pts| {
            let (lo, hi) = bounds(pts);
            hi.y - lo.y
        })
        .fold(0., f64::max);
    check("lens height", height * 1000., 35., 52., "mm");
    Ok(())
}
