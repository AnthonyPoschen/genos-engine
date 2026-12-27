use genos_character_outfit::tops::{adjacency, array, erode, ray, Samples};
use genos_character_outfit::{
    args, centre, id, json, nearest, percentile, points, read, save, tris, BTreeMap, Body, Result,
    Set, Value, Vec3,
};
mod neighbors;
mod tight;
fn deflate(body: &mut Body, mesh: &mut Value) -> Result {
    let mut skin = body.tree("body")?;
    for name in ["eyeball_l", "eyeball_r"] {
        for i in body.part(name)? {
            skin.remove(i);
        }
    }
    let mut tris_under = points(&body.pos, &tris(&body.within(&skin)));
    tris_under.extend(body.mounts("gloves,trousers", &Set::new())?);
    let under = Samples::new(&tris_under, 0.004)?;
    let coat = body.tree("coat")?;
    let mut fixed = body.tree("collar")?;
    fixed.extend(body.part("hem_collar").unwrap_or_default());
    let follow = body.union(&["sleeve_pocket_l", "sleeve_pocket_r"])?;
    let arms = body.union(&["arm_l", "arm_r", "hands", "gloves"])?;
    skin.extend(body.tree("gloves")?);
    let skin: Vec<_> = skin.into_iter().collect();
    let mut groups = [vec![], vec![]];
    let mut targets = BTreeMap::new();
    for &i in &coat {
        let p = body.pos[i];
        let (dist, q, _) = under.closest(p);
        let sleeve = arms.contains(&nearest(&body.pos, &skin, p, 1)[0]);
        let target = if sleeve {
            0.0065
        } else {
            0.004 + 0.008 * ((p.y - 1.07) / 0.05).clamp(0., 1.)
        };
        groups[usize::from(sleeve)].push(dist);
        targets.insert(i, (dist, q, target, usize::from(sleeve)));
    }
    let med = groups.map(|group| percentile(group, 0.5));
    let base: Vec<_> = coat
        .iter()
        .copied()
        .filter(|i| !fixed.contains(i) && !follow.contains(i))
        .collect();
    let mut displacement = vec![Vec3::ZERO; body.pos.len()];
    for &i in &base {
        let (dist, q, target, group) = targets[&i];
        let p = body.pos[i];
        let new = (target + 0.3 * (dist - med[group])).clamp(0.7 * target, 1.5 * target);
        let mut factor = ((1.53 - p.y) / 0.05).clamp(0., 1.);
        for x in [0.541, -0.541] {
            factor *= ((p.distance(Vec3::new(x, 1.034, 0.107)) - 0.03) / 0.06).clamp(0., 1.);
        }
        displacement[i] = (q + (p - q) / dist.max(1e-9) * new - p) * factor;
    }
    let nb = neighbors::adjacent(&body.within(&coat));
    for _ in 0..6 {
        let mut next = displacement.clone();
        for &i in &base {
            if let Some(neighbors) = nb.get(&i) {
                next[i] =
                    (displacement[i] + centre(neighbors.iter().map(|&j| displacement[j]))) * 0.5;
            }
        }
        displacement = next;
    }
    let mut updated = body.pos.clone();
    for &i in &coat {
        let p = body.pos[i] + displacement[i];
        let (d, q, _) = under.closest(p);
        let floor = 0.6 * targets[&i].2;
        updated[i] = if d < floor {
            q + (p - q) / d.max(1e-9) * floor
        } else {
            p
        };
    }
    for &i in &follow {
        let j = nearest(&body.pos, &base, body.pos[i], 1)[0];
        updated[i] = body.pos[i] + (updated[j] - body.pos[j]);
    }
    body.pos = updated;
    for row in array(&mut mesh["vertices"])? {
        let i = id(&row[0])?;
        if coat.contains(&i) {
            let p = body.pos[i];
            *row = json!([i, p.x, p.y, p.z]);
        }
    }
    let mut after = [vec![], vec![]];
    for &i in &coat {
        after[targets[&i].3].push(under.closest(body.pos[i]).0);
    }
    let mm = |v: f64| (v * 1e4).round_ties_even() / 10.;
    println!(
        "blouse before_mm {:?} after_mm {:?} after_p95_mm {:?}",
        med.map(mm),
        after.clone().map(|g| mm(percentile(g, 0.5))),
        after.map(|g| mm(percentile(g, 0.95)))
    );
    Ok(())
}
fn rename(value: &mut Value) {
    if let Some(replacement) = match value.as_str() {
        Some("coat") => Some("blouse"),
        Some("torso_cover_coat") => Some("torso_cover_blouse"),
        Some("arm_cover_l") => Some("arm_cover_blouse_l"),
        Some("arm_cover_r") => Some("arm_cover_blouse_r"),
        Some("trousers_under_coat") => Some("trousers_under_blouse"),
        _ => None,
    } {
        *value = json!(replacement);
    }
}
fn parts(mesh: &mut Value) -> Result {
    let keep = |v: &Value| {
        !matches!(
            v.as_str(),
            Some(
                "coat_under_armour"
                    | "coat_under_back"
                    | "coat_under_belt"
                    | "coat_under_pouch_dump"
            )
        )
    };
    let parts = array(&mut mesh["parts"])?;
    parts.retain(|p| keep(&p["name"]));
    for p in parts {
        rename(&mut p["name"]);
        rename(&mut p["parent"]);
    }
    for slot in array(&mut mesh["slots"])? {
        for o in array(&mut slot["options"])? {
            if let Some(hides) = o.get_mut("hides").and_then(Value::as_array_mut) {
                hides.retain(keep);
                for h in hides {
                    rename(h);
                }
            }
        }
    }
    Ok(())
}
fn finish(mesh: &mut Value, body: &Body) -> Result {
    let tr = body.tree("trousers")?;
    let normals = body.normals(Some(&tr));
    let nb = adjacency(&body.within(&tr));
    let mut options = vec![];
    for name in ["tshirt", "combat_shirt"] {
        let hem = body.tree(&format!("hem_{name}"))?;
        let top = body.mounts(name, &hem)?;
        let covered: Set = tr
            .iter()
            .copied()
            .filter(|&i| ray(&top, body.pos[i] + normals[i] * 1e-4, normals[i], 0.05).is_some())
            .collect();
        let cov = erode(&covered, &nb);
        let region = format!("trousers_under_{name}");
        array(&mut mesh["parts"])?.push(json!({"name":region,"parent":"trousers","vertices":cov}));
        println!("{name} trousers_under {}", cov.len());
        options.push(json!({"name":name,"parts":[name],"hides":[format!("{name}_skin"),region]}));
    }
    let slot = array(&mut mesh["slots"])?
        .iter_mut()
        .find(|s| s["name"] == "top")
        .ok_or("missing top slot")?;
    let mut blouse = slot["options"][0].clone();
    for o in &mut options {
        o["clip_sets"] = blouse.get("clip_sets").cloned().unwrap_or(json!([]));
    }
    blouse["name"] = json!("blouse");
    blouse["parts"] = json!(["blouse"]);
    options.push(blouse);
    slot["options"] = json!(options);
    slot["optional"] = json!(true);
    slot["default"] = json!("combat_shirt");
    slot.as_object_mut().ok_or("invalid slot")?.remove("active");
    for p in array(&mut mesh["parts"])? {
        if p.get("relation").is_none() {
            p["relation"] = json!({"kind":"unique"});
        }
        if p.get("color").is_none() {
            p["color"] = match p["name"].as_str() {
                Some("tshirt" | "combat_shirt") => json!([0.62, 0.53, 0.4]),
                Some("combat_shirt_sleeve_l" | "combat_shirt_sleeve_r" | "combat_shirt_collar") => {
                    json!([0.45, 0.43, 0.33])
                }
                _ => Value::Null,
            };
        }
        if p.get("material").is_none() {
            p["material"] = Value::Null;
        }
    }
    Ok(())
}
fn main() -> Result {
    let Some(a) = args("soldier-tops-tops DOC OUT") else {
        return Ok(());
    };
    let [path, out] = &a[..] else {
        return Err("expected doc out".into());
    };
    let mut doc = read(path)?;
    let mut body = Body::parse(&doc)?;
    deflate(&mut body, &mut doc["mesh"])?;
    let lower = body.mounts("trousers,gloves", &Set::new())?;
    let mut next = [
        body.pos.len(),
        body.faces.iter().map(|(i, _)| *i).max().unwrap_or(0) + 1,
    ];
    for name in ["tshirt", "combat_shirt"] {
        tight::build(&body, &mut doc["mesh"], name, &lower, &mut next)?;
    }
    parts(&mut doc["mesh"])?;
    let updated = Body::parse(&doc)?;
    finish(&mut doc["mesh"], &updated)?;
    save(out, &doc)
}
