use super::{
    geometry::{check, finish, max, min, Mesh, Tri},
    Result,
};
use std::path::Path;
fn span(tris: &[Tri], height: f64, left: f64) -> Option<(f64, f64)> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for tri in tris {
        if min(tri, 0) < left {
            continue;
        }
        for i in 0..3 {
            let (a, b) = (tri[i], tri[(i + 1) % 3]);
            if (a[1] - height) * (b[1] - height) <= 0. && (a[1] - b[1]).abs() > f64::EPSILON {
                let forward = a[2] + (height - a[1]) / (b[1] - a[1]) * (b[2] - a[2]);
                lo = lo.min(forward);
                hi = hi.max(forward);
            }
        }
    }
    (lo <= hi).then_some((lo, hi))
}
pub fn run(name: &str, path: &Path) -> Result<()> {
    let doc = Mesh::load(path)?;
    let body = doc.triangles(&["mag_body"]);
    let x = max(&doc.part("mag_body"), 0) - 0.0002;
    let bottom = min(
        &doc.part(if doc.parts.contains_key("mag_floorplate") {
            "mag_floorplate"
        } else {
            "mag_body"
        }),
        1,
    ) + 0.006;
    let top = (0.044_f64 - (222. - 132.3) / 1256.)
        .mul_add(1e5, 0.)
        .round()
        / 1e5
        - 0.0129;
    let levels = [0.15, 0.5, 0.85];
    let heights = levels.map(|t| top + (bottom - top) * t);
    let features = |prefix: &str| {
        let mut names: Vec<_> = doc
            .parts
            .keys()
            .filter(|n| n.starts_with(prefix) && !n.contains("_-1_") && !n.ends_with("_-1"))
            .collect();
        names.sort();
        names
            .into_iter()
            .map(|n| {
                let tris = doc.triangles(&[n]);
                heights.map(|y| {
                    let (lo, hi) = span(&body, y, x)?;
                    let (a, b) = span(&tris, y, x)?;
                    Some((hi - f64::midpoint(a, b)) / (hi - lo))
                })
            })
            .collect::<Vec<_>>()
    };
    let mut fails = 0;
    match name {
        "mag_stanag_30" => {
            let mut ribs = features("mag_rib_");
            ribs.sort_by(|a, b| {
                a.iter()
                    .flatten()
                    .next()
                    .partial_cmp(&b.iter().flatten().next())
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            check(&mut fails, "rib count", ribs.len() == 2, ribs.len());
            for (i, (a, b)) in [(0.33, 0.37), (0.61, 0.67)].into_iter().enumerate() {
                let expected = levels.map(|t| a + (b - a) * t);
                let row = ribs.get(i).copied().unwrap_or([None; 3]);
                let ok = row
                    .iter()
                    .zip(expected)
                    .all(|(v, e)| v.is_some_and(|v| (v - e).abs() <= 0.05));
                check(
                    &mut fails,
                    "rib",
                    ok,
                    format!("{row:?}, expected {expected:?}"),
                );
            }
        }
        "mag_pmag_40" => {
            let win = features("mag_window");
            check(
                &mut fails,
                "window",
                win.first().is_some_and(|row| {
                    row[..2]
                        .iter()
                        .all(|v| v.is_some_and(|v| (v - 0.83).abs() <= 0.06))
                }),
                format!("{win:?}"),
            );
            for (prefix, count, want) in [("mag_panel_", 3, 0.52), ("mag_bar_", 5, 0.13)] {
                let rows = features(prefix);
                let centres: Vec<_> = rows.iter().flatten().flatten().copied().collect();
                check(
                    &mut fails,
                    prefix,
                    rows.len() >= count
                        && !centres.is_empty()
                        && centres.iter().all(|v| (v - want).abs() <= 0.06),
                    format!("{} features {centres:?}", rows.len()),
                );
            }
        }
        _ => return Err("expected mag_stanag_30 or mag_pmag_40".into()),
    }
    finish(fails)
}
