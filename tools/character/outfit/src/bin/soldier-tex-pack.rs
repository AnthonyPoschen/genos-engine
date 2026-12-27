use genos_character_outfit::tex::{config, uvs, Edge, Ownership, Vec2, UV};
use genos_character_outfit::tops::array;
use genos_character_outfit::{
    args, edges, id, ids, json, option, read, save, BTreeMap, Body, Result, Set, Triangle, Value,
};
struct Item {
    points: Vec<(Edge, Vec2)>,
    size: Vec2,
}
fn shelf(items: &[Item], scale: f64, gap: f64) -> Option<Vec<Vec2>> {
    let mut cursor = Vec2::splat(gap);
    let mut row = 0_f64;
    let mut placements = vec![];
    for item in items {
        let size = item.size * scale;
        if cursor.x + size.x + gap > 1. {
            cursor.x = gap;
            cursor.y += row + gap;
            row = 0.;
        }
        if size.x + 2. * gap > 1. {
            return None;
        }
        placements.push(cursor);
        cursor.x += size.x + gap;
        row = row.max(size.y);
    }
    (cursor.y + row + gap <= 1.).then_some(placements)
}
fn stretch([a, b, c]: Triangle, uv: [Vec2; 3]) -> Option<(f64, f64)> {
    let edge = b - a;
    let other = c - a;
    let normal = edge.cross(other);
    if edge.length() < 1e-12 || normal.length() < 1e-14 {
        return None;
    }
    let unit = edge.normalize();
    let height = other.dot(normal.normalize().cross(unit));
    let first = (uv[1] - uv[0]) / edge.length();
    let second = (uv[2] - uv[0] - first * other.dot(unit)) / height;
    let sum = first.length_squared() + second.length_squared();
    let det = first.perp_dot(second).abs();
    let max2 = f64::midpoint(sum, (sum * sum - 4. * det * det).max(0.).sqrt());
    (det >= 1e-14 * max2.sqrt() && det > 0.).then_some((max2 / det, 0.5 * normal.length()))
}
fn report_stretch(body: &Body, uv: &UV, report: &mut Value) {
    let mut ratios = vec![];
    for (id, f) in &body.faces {
        for i in 1..f.len() - 1 {
            let tri = [f[0], f[i], f[i + 1]];
            if let Some(pair) = stretch(tri.map(|v| body.pos[v]), tri.map(|v| uv[&(*id, v)])) {
                ratios.push(pair);
            }
        }
    }
    ratios.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total = ratios.iter().map(|p| p.1).sum::<f64>();
    for (fraction, name) in [(0.5, "stretch_p50"), (0.95, "stretch_p95")] {
        let mut sum = 0.;
        for &(r, w) in &ratios {
            sum += w;
            if sum >= fraction * total {
                report[name] = json!((r * 1e3).round_ties_even() / 1e3);
                break;
            }
        }
    }
}
fn item<'a>(
    body: &Body,
    uv: &UV,
    faces: &[usize],
    atlases: &[(&'a str, f64)],
) -> Result<(&'a str, Item)> {
    let mut votes = Vec::<(&str, f64)>::new();
    let mut area = 0.;
    let mut weight = 0.;
    let mut area_uv = 0.;
    let mut points = vec![];
    for &k in faces {
        let (id, f) = &body.faces[k];
        let (atlas, w) = atlases[k];
        let p = body.pos[f[0]];
        let ar = (1..f.len() - 1)
            .map(|i| 0.5 * (body.pos[f[i]] - p).cross(body.pos[f[i + 1]] - p).length())
            .sum::<f64>();
        if let Some(v) = votes.iter_mut().find(|v| v.0 == atlas) {
            v.1 += ar;
        } else {
            votes.push((atlas, ar));
        }
        area += ar;
        weight += ar * w;
        area_uv += 0.5
            * edges(f)
                .map(|(i, j)| uv[&(*id, i)].perp_dot(uv[&(*id, j)]))
                .sum::<f64>()
                .abs();
        for &v in f {
            points.push(((*id, v), uv[&(*id, v)]));
        }
    }
    let atlas = votes
        .iter()
        .rev()
        .max_by(|x, y| x.1.total_cmp(&y.1))
        .ok_or("empty island")?
        .0;
    let w = weight / area.max(1e-12);
    let scale = (area * w * w / area_uv.max(1e-18)).sqrt();
    let mut lo = Vec2::INFINITY;
    let mut hi = Vec2::NEG_INFINITY;
    for (_, p) in &mut points {
        *p *= scale;
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    let mut size = hi - lo;
    let rotate = size.x < size.y;
    let swap = |p: Vec2| if rotate { Vec2::new(p.y, p.x) } else { p };
    size = swap(size);
    for (_, p) in &mut points {
        *p = swap(*p - lo);
    }
    Ok((atlas, Item { points, size }))
}
fn main() -> Result {
    let Some(mut a) = args("soldier-tex-pack DOC [--config PATH] [--report OUT]") else {
        return Ok(());
    };
    let cfg = config(&mut a)?;
    let output = option(&mut a, "--report", String::new())?;
    let [path] = &a[..] else {
        return Err("expected doc".into());
    };
    let mut doc = read(path)?;
    let body = Body::parse(&doc)?;
    let owners = Ownership::new(&body)?;
    let uv = uvs(&doc)?;
    let per_face: Vec<_> = (0..body.faces.len())
        .map(|i| owners.atlas(&cfg, i))
        .collect();
    let groups = genos_character_outfit::tex::uv_islands(&body, &uv)?;
    let size = cfg["atlas_size"].as_f64().ok_or("missing atlas size")?;
    let gap = cfg["pack_gap_px"].as_f64().ok_or("missing pack gap")? / size;
    let mut bins = BTreeMap::<&str, Vec<Item>>::new();
    for faces in groups {
        let (atlas, group) = item(&body, &uv, &faces, &per_face)?;
        bins.entry(atlas).or_default().push(group);
    }
    let mut packed = UV::new();
    let mut report = json!({});
    for (atlas, mut items) in bins {
        items.sort_by(|a, b| b.size.y.total_cmp(&a.size.y));
        let (mut lo, mut hi) = (1e-3_f64, 1e4);
        for _ in 0..60 {
            let mid = (lo * hi).sqrt();
            if shelf(&items, mid, gap).is_some() {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let place = shelf(&items, lo, gap).ok_or("atlas does not fit")?;
        let mut used = 0.;
        for (island, p) in items.iter().zip(place) {
            for &(key, offset) in &island.points {
                packed.insert(key, p + offset * lo);
            }
            used += island.size.x * island.size.y * lo * lo;
        }
        report[atlas] = json!({"islands":items.len(),"px_per_cm_at_w1":(lo*size).round_ties_even()/100.,"bbox_share":(used*1e3).round_ties_even()/1e3});
    }
    for r in array(&mut doc["mesh"]["uvs"])? {
        let p = packed[&(id(&r[0])?, id(&r[1])?)];
        r[2] = json!(p.x);
        r[3] = json!(p.y);
    }
    let orphan: Vec<_> = owners
        .owners
        .iter()
        .enumerate()
        .filter(|(_, p)| p.is_none())
        .map(|(i, _)| i)
        .collect();
    if !orphan.is_empty() {
        let part = array(&mut doc["mesh"]["parts"])?
            .iter_mut()
            .find(|p| p["name"] == cfg["orphan_part"])
            .ok_or("missing orphan part")?;
        let mut vs: Set = ids(&part["vertices"])?.into_iter().collect();
        for &i in &orphan {
            vs.extend(&body.faces[i].1);
        }
        part["vertices"] = json!(vs);
    }
    report["orphan_faces_joined"] = json!(orphan.len());
    report_stretch(&body, &packed, &mut report);
    save(path, &doc)?;
    println!("{report}");
    if !output.is_empty() {
        save(output, &report)?;
    }
    Ok(())
}
