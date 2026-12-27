use super::{fs, load, read, save, BTreeSet, Mesh, Path, Result, Tree, Value, Vec3};
use genos_character::{document, geometry::Surface, template::moves};
use serde_json::json;
use std::collections::BTreeMap;

type Rows = BTreeMap<u64, Vec<(String, f64)>>;
fn weights(doc: &Value) -> Result<Rows> {
    Ok(
        serde_json::from_value::<Vec<_>>(doc["mesh"]["weights"].clone())?
            .into_iter()
            .collect(),
    )
}
fn transplant(old: &Mesh, doc: &Value, file: &Path) -> Result<Vec<u64>> {
    let head = old.tree("head")?;
    let ring: BTreeSet<_> = old.direct("neck_ring")?.into_iter().collect();
    let eyes: BTreeSet<_> = old
        .direct("eyeball_l")?
        .into_iter()
        .chain(old.direct("eyeball_r")?)
        .collect();
    let mut remove = BTreeSet::new();
    let mut neck = BTreeSet::new();
    for (face, raw) in old
        .faces
        .iter()
        .zip(doc["mesh"]["faces"].as_array().ok_or("missing faces")?)
    {
        let in_head = face.iter().all(|i| head.contains(i));
        let bridge = !in_head && face.iter().filter(|i| ring.contains(i)).count() >= 2;
        if bridge {
            neck.extend(
                face.iter()
                    .filter(|i| !head.contains(i))
                    .map(|&i| old.ids[i]),
            );
        }
        if in_head || bridge || face.iter().all(|i| eyes.contains(i)) {
            remove.insert(raw[0].as_u64().ok_or("face id")?);
        }
    }
    if neck.len() != 28 {
        return Err(format!("expected 28 neck vertices, found {}", neck.len()).into());
    }
    let mut commands = vec![
        json!({"command":"select","mode":"face","by":"ids","faces":remove}),
        json!({"command":"select_delete"}),
    ];
    let mut removed = BTreeSet::new();
    let children = doc["mesh"]["parts"]
        .as_array()
        .ok_or("parts")?
        .iter()
        .filter(|p| p["parent"] == "head")
        .filter_map(|p| p["name"].as_str());
    for name in children.chain(["head", "eyeball_l", "eyeball_r"]) {
        if removed.insert(name) {
            commands.push(json!({"command":"remove_part","name":name}));
        }
    }
    commands.extend([
        json!({"command":"add_template","kind":"head","part":"head","at":[0,1.535,0.0599]}),
        json!({"command":"set_part_parent","name":"head","parent":"body"}),
        json!({"command":"save","path":file}),
    ]);
    document::batch(file, &commands, None)?;
    Ok(neck.into_iter().collect())
}
fn transfer(old: &Mesh, src: &Value, mesh: &Mesh, dest: &mut Value) -> Result<BTreeSet<u64>> {
    let mut skin = old.tree("head")?;
    for name in ["eyeball_l", "eyeball_r"] {
        for i in old.direct(name)? {
            skin.remove(&i);
        }
    }
    let tree = Tree::new(old, skin);
    let src_weights = weights(src)?;
    let mut rows = weights(dest)?;
    let (faces, head) = mesh.part_faces("head")?;
    let mut edges = BTreeMap::new();
    for face in faces {
        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
            *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    let boundary: BTreeSet<_> = edges
        .into_iter()
        .filter(|(_, n)| *n == 1)
        .flat_map(|((a, b), _)| [mesh.ids[a], mesh.ids[b]])
        .collect();
    if boundary.len() != 28 {
        return Err(format!("expected 28 head vertices, found {}", boundary.len()).into());
    }
    let mut fixed = BTreeSet::new();
    for name in ["ear_l", "ear_r", "eyeball_l", "eyeball_r"] {
        fixed.extend(mesh.tree(name)?);
    }
    for i in head {
        if fixed.contains(&i) {
            rows.insert(mesh.ids[i], vec![("head".into(), 1.)]);
            continue;
        }
        let p = mesh.pos[i];
        let j = tree.nearest(p, 1).first().ok_or("empty head")?.1;
        let mut values = src_weights
            .get(&old.ids[j])
            .ok_or("head vertex has no weights")?
            .clone();
        let mut moved = 0.;
        for (name, w) in &mut values {
            if name == "neck" {
                moved = *w * ((p.y - 1.622) / 0.03).clamp(0., 1.);
                *w -= moved;
            }
        }
        if let Some(pair) = values.iter_mut().find(|p| p.0 == "head") {
            pair.1 += moved;
        } else {
            values.push(("head".into(), moved));
        }
        values.retain(|(_, w)| *w > 1e-6);
        values.sort_by(|a, b| b.1.total_cmp(&a.1));
        let sum = values.iter().map(|(_, w)| w).sum::<f64>();
        values.truncate(4);
        for (_, w) in &mut values {
            *w /= sum;
        }
        rows.insert(mesh.ids[i], values);
    }
    dest["mesh"]["weights"] = serde_json::to_value(rows.into_iter().collect::<Vec<_>>())?;
    Ok(boundary)
}
fn tuck(mesh: &Mesh, commands: &mut Vec<Value>) -> Result<usize> {
    let hair = if mesh.parts.contains_key("hair") {
        Some(Surface::new(mesh, mesh.part_faces("hair")?.0))
    } else {
        None
    };
    let mut count = 0;
    for (name, side) in [("ear_l", 1.), ("ear_r", -1.)] {
        let ear = mesh.tree(name)?;
        let stays: Vec<_> = ear
            .iter()
            .map(|&i| mesh.pos[i])
            .filter(|p| {
                hair.as_ref()
                    .is_some_and(|h| h.ray(Vec3::new(side * 0.3, p.y, p.z), Vec3::X * -side) <= 0.3)
            })
            .collect();
        for i in ear {
            let p = mesh.pos[i];
            let lift = p.x * side - 0.075;
            let distance = stays
                .iter()
                .map(|q| q.distance(p))
                .fold(f64::INFINITY, f64::min);
            let factor = ((p.y - 1.66) / 0.02).clamp(0., 1.) * (distance / 0.010).min(1.);
            if lift > 0. && factor > 0. {
                let delta = (-side * lift * factor * 0.4 * 1e7).round() / 1e7;
                commands.extend(moves(mesh.ids[i], Vec3::X * delta));
                count += 1;
            }
        }
    }
    Ok(count)
}
pub fn head(doc: &Path, out: &Path, work: &Path) -> Result<()> {
    fs::create_dir_all(work)?;
    let dir = tempfile::tempdir_in(work.canonicalize()?)?;
    let native = dir.path().join(out.file_name().ok_or("invalid output")?);
    let file = native.with_extension("json");
    fs::copy(doc, &native)?;
    document::execute(&native, &json!({"command":"save","path":file}), None)?;
    let old = load(&file)?;
    let original = read(&file)?;
    let neck = transplant(&old, &original, &file)?;
    let mesh = load(&file)?;
    let mut dest = read(&file)?;
    let mut boundary = transfer(&old, &original, &mesh, &mut dest)?;
    save(&file, &dest)?;
    boundary.extend(neck);
    let mut commands = vec![
        json!({"command":"select","mode":"vertex","by":"ids","vertices":boundary}),
        json!({"command":"loop_bridge","segments":1}),
        json!({"command":"checkpoint","name":"before_ear_tuck"}),
    ];
    let count = tuck(&mesh, &mut commands)?;
    commands
        .push(json!({"command":"record_slot_shape","name":"ear_tuck","base":"before_ear_tuck"}));
    commands.push(json!({"command":"save","path":native}));
    for chunk in commands.chunks(1000) {
        let mut batch = chunk.to_vec();
        batch.push(json!({"command":"save","path":file}));
        document::batch(&file, &batch, None)?;
    }
    fs::copy(native, out)?;
    println!(
        "head: {} vertices (was {}), rings 28+28 bridged, ear_tuck {count} vertices",
        mesh.tree("head")?.len(),
        old.tree("head")?.len()
    );
    Ok(())
}
