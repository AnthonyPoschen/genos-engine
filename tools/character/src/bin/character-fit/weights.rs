use super::{load, neighbors, number, read, save, smooth, Mesh, Path, Result, Vec3};
use genos_character::document;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
type Row = Vec<(String, f64)>;
type Blend = BTreeMap<String, f64>;
type Weights = BTreeMap<usize, Row>;
fn edit(path: &Path, apply: impl FnOnce(&Mesh, &mut Weights) -> Result<()>) -> Result<()> {
    let mesh = load(path)?;
    let mut doc = read(path)?;
    let mut weights = Weights::new();
    for (id, row) in serde_json::from_value::<Vec<(u64, Row)>>(doc["mesh"]["weights"].take())? {
        weights.insert(mesh.index[&id], row);
    }
    apply(&mesh, &mut weights)?;
    let values: BTreeMap<_, _> = weights
        .into_iter()
        .map(|(i, row)| (mesh.ids[i], row))
        .collect();
    doc["mesh"]["weights"] = serde_json::to_value(values.into_iter().collect::<Vec<_>>())?;
    save(path, &doc)
}
pub fn seat(
    doc: &Path,
    out: &Path,
    lift: f64,
    back: f64,
    radius: f64,
    [x0, x1, y0, y1, z0, z1]: [f64; 6],
) -> Result<()> {
    let mesh = load(doc)?;
    let mut ids: Vec<_> = mesh
        .direct("trousers")?
        .iter()
        .filter(|&&i| {
            let v = mesh.pos[i];
            (x0..=x1).contains(&v.x) && (y0..=y1).contains(&v.y) && (z0..=z1).contains(&v.z)
        })
        .map(|&i| mesh.ids[i])
        .collect();
    ids.sort_unstable();
    let spec = json!([{"name":"seat_flexion_l","pose":"pose_hip_flexion_90","mirror":true,
 "driver":{"bone":"thigh_l","axis":[-1,0,0],"trigger_deg":90.0,"falloff_deg":60.0},
 "strokes":[{"select":[{"command":"select","by":"ids","vertices":ids}],"delta":[0.,lift,-back],"radius":radius,"falloff":"smooth"}]}]);
    save(out, &spec)?;
    println!(
        "seat spec: {} trouser vertices, lift {:.0} mm, radius {:.0} cm -> {}",
        ids.len(),
        lift * 1000.,
        radius * 100.,
        out.display()
    );
    Ok(())
}
pub fn panels(path: &Path, parts: &[String]) -> Result<()> {
    edit(path, |mesh, weights| {
        for name in parts {
            let plate = name.replace("carrier_", "plate_");
            let id = mesh
                .tree(&plate)?
                .into_iter()
                .min_by_key(|&i| mesh.ids[i])
                .ok_or("empty plate")?;
            let row = weights.get(&id).ok_or("missing weights")?.clone();
            let mut count = 0;
            for i in mesh.tree(name)? {
                if weights.get(&i) != Some(&row) {
                    weights.insert(i, row.clone());
                    count += 1;
                }
            }
            println!("{name}: {count} vertices take {plate}'s weights {row:?}");
        }
        Ok(())
    })
}
pub fn pockets(path: &Path) -> Result<()> {
    let slots = document::execute(path, &json!({"command":"slots"}), None)?;
    let top = slots
        .as_array()
        .ok_or("slots")?
        .iter()
        .find(|s| s["name"] == "top")
        .ok_or("missing top")?;
    let socket = |part: &str| json!({"name":"shoulder_pocket_r","bone":"clavicle_r","surface":{"near":[-0.110,1.432,0.150],"offset":[0,0,0.003],"part":part}});
    let mut base = socket("body");
    base["command"] = "set_socket".into();
    let mut commands = vec![base];
    for choice in top["options"].as_array().ok_or("options")? {
        let name = choice["name"].as_str().ok_or("option")?;
        if !matches!(name, "tshirt" | "combat_shirt") {
            continue;
        }
        let mut sockets: Vec<Value> = choice["sockets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| s["name"] != "shoulder_pocket_r")
            .cloned()
            .collect();
        sockets.push(socket(name));
        commands.push(
            json!({"command":"set_option_effects","slot":"top","option":name,"sockets":sockets}),
        );
    }
    commands.push(json!({"command":"save","path":path.canonicalize()?}));
    document::batch(path, &commands, None)?;
    println!("shoulder pocket at [-0.11, 1.432, 0.15], 3.0 mm off the body, tshirt, combat_shirt");
    Ok(())
}
fn arm(name: &str) -> bool {
    [
        "upper_arm",
        "forearm",
        "hand",
        "thumb",
        "index",
        "middle",
        "ring",
        "pinky",
    ]
    .iter()
    .any(|s| name.starts_with(s))
}
fn normalize(values: Blend) -> Row {
    let mut row: Row = values.into_iter().filter(|(_, v)| *v > 1e-6).collect();
    row.sort_by(|a, b| b.1.total_cmp(&a.1));
    row.truncate(4);
    let sum = row.iter().map(|(_, v)| v).sum::<f64>();
    for (_, v) in &mut row {
        *v /= sum;
    }
    row
}
pub fn smooth_parts(
    path: &Path,
    parts: &[String],
    hold: &[String],
    passes: usize,
    drop_arms: bool,
) -> Result<()> {
    edit(path, |mesh, weights| {
        let mut moving = BTreeSet::new();
        let mut fixed = BTreeSet::new();
        for name in parts {
            moving.extend(mesh.tree(name)?);
        }
        for name in hold {
            if mesh.parts.contains_key(name) {
                fixed.extend(mesh.tree(name)?);
            }
        }
        moving.retain(|i| !fixed.contains(i));
        let links = neighbors(mesh);
        let mut values = BTreeMap::new();
        for &i in moving.union(&fixed) {
            if let Some(row) = weights.get(&i) {
                let mut field: Blend = row.iter().cloned().collect();
                if drop_arms && moving.contains(&i) && field.keys().any(|b| !arm(b)) {
                    field.retain(|b, _| !arm(b));
                }
                values.insert(i, field);
            }
        }
        for _ in 0..passes {
            let mut next = BTreeMap::new();
            for &i in &moving {
                let Some(current) = values.get(&i) else {
                    continue;
                };
                let near: Vec<_> = links[i].iter().filter_map(|id| values.get(id)).collect();
                if near.is_empty() {
                    continue;
                }
                let mut row = current.clone();
                let count = number(near.len());
                for neighbor in near {
                    for (bone, w) in neighbor {
                        *row.entry(bone.clone()).or_default() += w / count;
                    }
                }
                for w in row.values_mut() {
                    *w *= 0.5;
                }
                next.insert(i, row);
            }
            values.extend(next);
        }
        for (i, row) in values {
            if moving.contains(&i) {
                weights.insert(i, normalize(row));
            }
        }
        println!(
            "smoothed {} vertices of {} over {passes} passes, {} held",
            moving.len(),
            parts.join(","),
            fixed.len()
        );
        Ok(())
    })
}
fn zone(name: &str, p: Vec3) -> f64 {
    let ellipsoid =
        |center: Vec3, radii: Vec3, fade| smooth((1. - ((p - center) / radii).length()) / fade);
    match name {
        "waist" => smooth(((p.y - 0.76) / 0.04).min((1.26 - p.y) / 0.04)),
        "crotch" => ellipsoid(Vec3::new(0., 0.85, 0.02), Vec3::new(0.07, 0.15, 0.22), 0.3),
        _ => ellipsoid(
            Vec3::new(p.x.signum() * 0.10, 0.88, -0.10),
            Vec3::new(0.11, 0.09, 0.08),
            0.35,
        ),
    }
}
fn keep(mesh: &Mesh, waist: bool) -> Result<BTreeSet<usize>> {
    let mut keep = BTreeSet::new();
    let kit="plate_front plate_back carrier_front carrier_back back holster helmet eyewear boots knee_pads pouch_dump pouch_front_l pouch_front_c pouch_front_r pouch_admin pouch_side_l pouch_side_r gloves";
    let extra = if waist {
        "mag_pouch_l"
    } else {
        "shoulder_pad_l shoulder_pad_r eyeball_l eyeball_r head hands hand_l hand_r"
    };
    for name in kit.split_whitespace().chain(extra.split_whitespace()) {
        if mesh.parts.contains_key(name) {
            keep.extend(mesh.tree(name)?);
        }
    }
    Ok(keep)
}
fn opposite(bone: &str, x: f64) -> bool {
    let sided = arm(bone)
        || ["thigh", "shin", "foot", "toes", "clavicle"]
            .iter()
            .any(|s| bone.starts_with(s));
    sided && bone.ends_with(if x > 0. { "_r" } else { "_l" })
}
fn apply(mesh: &Mesh, weights: &mut Weights, name: &str, sigma: f64) -> Result<()> {
    let waist = name == "waist";
    let held = keep(mesh, waist)?;
    let arm_total = |i: &usize| {
        weights
            .get(i)
            .into_iter()
            .flatten()
            .filter(|(b, _)| arm(b))
            .map(|(_, w)| w)
            .sum::<f64>()
    };
    let mut body = mesh.tree("body")?;
    if waist {
        for eye in ["eyeball_l", "eyeball_r"] {
            if mesh.parts.contains_key(eye) {
                for i in mesh.direct(eye)? {
                    body.remove(&i);
                }
            }
        }
        body.retain(|i| arm_total(i) < 0.3);
    } else {
        body.retain(|i| !held.contains(i));
    }
    let skin: Vec<_> = body
        .iter()
        .filter_map(|&i| weights.get(&i).map(|row| (mesh.pos[i], row)))
        .collect();
    let mut next = Weights::new();
    for (&i, row) in weights.iter() {
        if held.contains(&i) {
            continue;
        }
        let p = mesh.pos[i];
        let alpha = zone(name, p);
        if alpha <= 0.
            || (if waist {
                arm_total(&i) >= 0.3
            } else {
                arm_total(&i) > 0.05
            })
        {
            continue;
        }
        let mut field = Blend::new();
        let mut total = 0.;
        for &(point, values) in &skin {
            let dist = p.distance_squared(point);
            if dist > 9. * sigma * sigma {
                continue;
            }
            let gaussian = (-dist / (2. * sigma * sigma)).exp();
            total += gaussian;
            for (bone, w) in values {
                *field.entry(bone.clone()).or_default() += gaussian * w;
            }
        }
        if total == 0. {
            continue;
        }
        for (bone, w) in &mut field {
            *w *= alpha / total;
            if opposite(bone, p.x) && (!waist || p.x.abs() > 0.01) {
                *w *= if name == "crotch" {
                    1. - smooth(p.x.abs() / 0.05)
                } else {
                    0.
                };
            }
        }
        for (bone, w) in row {
            *field.entry(bone.clone()).or_default() += (1. - alpha) * w;
        }
        next.insert(i, normalize(field));
    }
    println!(
        "{name}: {} vertices take the field (sigma {:.1} cm)",
        next.len(),
        sigma * 100.
    );
    weights.extend(next);
    Ok(())
}
pub fn field(path: &Path, regions: &[String], sigma: Option<f64>) -> Result<()> {
    edit(path, |mesh, weights| {
        for name in regions {
            let scale = match (name.as_str(), sigma) {
                ("waist", Some(s)) if s > 0. => s,
                ("seat", None) => 0.06,
                ("crotch", None) => 0.025,
                _ => return Err("invalid field or scale".into()),
            };
            apply(mesh, weights, name, scale)?;
        }
        Ok(())
    })
}
fn blend(row: &Row, source: &Row, share: f64) -> Row {
    let mut next = Blend::new();
    let total = source.iter().map(|(_, w)| w).sum::<f64>();
    for (bone, w) in row {
        *next.entry(bone.clone()).or_default() += w * (1. - share);
    }
    for (bone, w) in source {
        *next.entry(bone.clone()).or_default() += share * w / total;
    }
    normalize(next)
}
pub fn under(path: &Path) -> Result<()> {
    use super::Tree;
    use genos_character::{geometry::Surface, layer_gaps::vertex_normals};
    edit(path, |mesh, weights| {
        let mut armour = mesh.tree("armour")?;
        for name in ["plate_front", "plate_back"] {
            for i in mesh.tree(name)? {
                armour.remove(&i);
            }
        }
        let faces = |ids: &BTreeSet<_>| {
            mesh.faces
                .iter()
                .filter(|face| face.iter().all(|v| ids.contains(v)))
                .cloned()
                .collect::<Vec<_>>()
        };
        let carrier = Surface::new(mesh, faces(&armour));
        let tree = Tree::new(mesh, armour);
        let mut body = mesh.tree("body")?;
        for name in ["eyeball_l", "eyeball_r"] {
            for i in mesh.direct(name)? {
                body.remove(&i);
            }
        }
        let (ids, normals) = vertex_normals(&mesh.pos, &faces(&body), &body);
        let mut inside = BTreeMap::new();
        let mut outside = vec![];
        for (i, n) in ids.into_iter().zip(normals) {
            let Some(row) = weights.get(&i) else { continue };
            if row
                .iter()
                .filter(|(b, _)| arm(b))
                .map(|(_, w)| w)
                .sum::<f64>()
                > 0.3
            {
                continue;
            }
            if carrier.ray(mesh.pos[i] + n * 1e-4, n) <= 0.05 {
                inside.insert(i, 1.);
            } else {
                outside.push(i);
            }
        }
        let count = inside.len();
        let hit = Tree::new(mesh, inside.keys().copied());
        for i in outside {
            if let Some(&(d, _)) = hit.nearest(mesh.pos[i], 1).first() {
                if d.sqrt() < 0.03 {
                    inside.insert(i, smooth(1. - d.sqrt() / 0.03));
                }
            }
        }
        for (&i, &share) in &inside {
            let mut source = Blend::new();
            for (d, j) in tree.nearest(mesh.pos[i], 6) {
                for (bone, w) in &weights[&j] {
                    *source.entry(bone.clone()).or_default() += w / (d.sqrt() + 0.003);
                }
            }
            weights.insert(i, blend(&weights[&i], &source.into_iter().collect(), share));
        }
        let skin = Tree::new(mesh, body);
        let mut tops = 0;
        for name in ["tshirt", "combat_shirt", "blouse"] {
            if !mesh.parts.contains_key(name) {
                continue;
            }
            for i in mesh.tree(name)? {
                let Some(row) = weights.get(&i) else { continue };
                let j = skin.nearest(mesh.pos[i], 1)[0].1;
                if let Some(&share) = inside.get(&j) {
                    weights.insert(i, blend(row, &weights[&j], share));
                    tops += 1;
                }
            }
        }
        println!("tops: {tops} vertices take their skin's carrier weights");
        println!(
            "under the carrier: {count} vertices take its weights, {} in the fade",
            inside.len() - count
        );
        Ok(())
    })
}
