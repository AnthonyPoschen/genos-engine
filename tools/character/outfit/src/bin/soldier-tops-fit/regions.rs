use super::{row, TOPS};
use genos_character_outfit::tops::{
    adjacency, array, erode, newell, ray, shaped, strings, Samples, Weights,
};
use genos_character_outfit::{
    centre, json, points, tris, BTreeMap, Body, HashSet, Result, Set, Value, Vec3,
};
const KIT: [(&str, &str); 4] = [
    ("armour", "msv"),
    ("back", "hydration_carrier"),
    ("belt", "rigger_belt"),
    ("pouch_dump", "dump_pouch"),
];
fn slot_option<'a>(doc: &'a mut Value, slot: &str, opt: &str) -> Result<&'a mut Value> {
    let entry = array(&mut doc["mesh"]["slots"])?
        .iter_mut()
        .find(|s| s["name"] == slot)
        .ok_or("missing slot")?;
    array(&mut entry["options"])?
        .iter_mut()
        .find(|o| o["name"] == opt)
        .ok_or_else(|| format!("missing {slot}={opt}").into())
}
pub fn press(doc: &mut Value) -> Result {
    let body = Body::parse(doc)?;
    let (faces, vs) = body.surface("blouse")?;
    let normals = genos_character_outfit::tops::fan_normals(&body.pos, &faces);
    let nb = adjacency(&faces);
    let armour = body.triangles("armour")?;
    let skin = &body.tree("body")? - &body.tree("head")?;
    let mut lower = points(&body.pos, &tris(&body.within(&skin)));
    lower.extend(body.triangles("trousers")?);
    let samples = Samples::new(&lower, 0.004)?;
    let mut front: Set = vs
        .into_iter()
        .filter(|&i| ray(&armour, body.pos[i] + normals[i] * 1e-4, normals[i], 0.06).is_some())
        .collect();
    let mut weights: BTreeMap<_, _> = front.iter().map(|&i| (i, 1.)).collect();
    for w in [0.75, 0.5, 0.25] {
        front = front
            .iter()
            .flat_map(|i| nb.get(i).into_iter().flatten().copied())
            .filter(|i| !weights.contains_key(i))
            .collect();
        for &i in &front {
            weights.insert(i, w);
        }
    }
    let mut deltas = vec![];
    let mut max = 0_f64;
    for (i, w) in weights {
        let p = body.pos[i];
        let (d, q, _) = samples.closest(p);
        let delta = (q + (p - q) / d.max(1e-9) * d.min(0.004) - p) * w;
        if delta.length() > 1e-5 {
            max = max.max(delta.length());
            deltas.push(row(i, delta));
        }
    }
    let corrections = array(&mut doc["mesh"]["correctives"])?;
    corrections.retain(|c| c["name"] != "blouse_under_vest");
    corrections.push(json!({"name":"blouse_under_vest","driver":"slots","deltas":deltas}));
    slot_option(doc, "armour", "msv")?["shapes"]["blouse_under_vest"] = json!(1);
    println!(
        "blouse_under_vest vertices {} max_mm {:.1}",
        deltas.len(),
        1000. * max
    );
    Ok(())
}
fn region(body: &Body, pos: &[Vec3], ids: &Set, kit: &str) -> Result<Set> {
    let cover = points(pos, &tris(&body.surface(kit)?.0));
    let faces = body.within(ids);
    let nb = adjacency(&faces);
    let mut normals = BTreeMap::<usize, Vec3>::new();
    for f in &faces {
        let n = newell(pos, f);
        for &i in f {
            *normals.entry(i).or_default() += n;
        }
    }
    let mut covered = Set::new();
    for (i, normal) in normals {
        let n = normal.normalize_or_zero();
        if ray(&cover, pos[i] + n * 1e-4, n, 0.05).is_some() {
            covered.insert(i);
        }
    }
    covered = erode(&covered, &nb);
    for f in &faces {
        if f.iter().all(|i| covered.contains(i))
            && ray(
                &cover,
                centre(f.iter().map(|&i| pos[i])),
                newell(pos, f),
                0.05,
            )
            .is_none()
        {
            for i in f {
                covered.remove(i);
            }
        }
    }
    Ok(covered)
}
pub fn update(doc: &mut Value) -> Result {
    let body = Body::parse(doc)?;
    let mut hides = BTreeMap::new();
    for (kit, opt) in KIT {
        let slot = slot_option(doc, kit, opt)?;
        let keep: Vec<_> = strings(&slot["hides"])
            .filter(|&h| {
                h != "body_under_armour"
                    && !TOPS
                        .iter()
                        .any(|top| h.starts_with(&format!("{top}_under_")))
            })
            .map(str::to_owned)
            .collect();
        hides.insert(kit, keep);
    }
    let mut parts = vec![];
    let mut names = HashSet::new();
    let mut add = |top: &str, kit: &str, covered: &Set| -> Result {
        let name = format!("{top}_under_{kit}");
        println!("hide {name} {}", covered.len());
        names.insert(name.clone());
        parts.push(json!({"name":name,"parent":top,"vertices":covered,"relation":{"kind":"unique"},"color":null,"material":null}));
        hides.get_mut(kit).ok_or("unknown item")?.push(name);
        Ok(())
    };
    for top in TOPS {
        let mut weights = Weights::new();
        if top != "combat_shirt" {
            for host in super::HOSTS {
                weights.insert(format!("{host}_fit_{top}"), 1.);
            }
        }
        if top == "blouse" {
            weights.insert("blouse_under_vest".to_owned(), 1.);
        }
        let pos = shaped(doc, &body, &weights)?;
        let vs = body.tree(top)?;
        for (kit, _) in KIT {
            add(top, kit, &region(&body, &pos, &vs, kit)?)?;
        }
    }
    let torso =
        &body.tree("body")? - &body.union(&["head", "hand_l", "hand_r", "leg_l", "leg_r"])?;
    let skin = |name: &str| -> Result<Set> {
        let pos = shaped(doc, &body, &Weights::from([(name.to_owned(), 1.)]))?;
        region(&body, &pos, &torso, "armour")
    };
    add(
        "body",
        "armour",
        &(&skin("armour_fit_bare")? & &skin("armour_fit_blouse")?),
    )?;
    let existing = array(&mut doc["mesh"]["parts"])?;
    existing.retain(|p| !names.contains(p["name"].as_str().unwrap_or("")));
    existing.extend(parts);
    for (kit, opt) in KIT {
        slot_option(doc, kit, opt)?["hides"] = json!(hides[kit]);
    }
    Ok(())
}
