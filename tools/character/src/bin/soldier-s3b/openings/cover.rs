use super::sight::Outfit;
use super::{
    active, bind, distances, frame, json, list, part_faces, rows, sight, text, triangles,
    vertex_normals, BTreeMap, BTreeSet, HashMap, Mesh, Opening, Result, Value, Vertices,
};
use bind::Config;
type Regions = BTreeMap<String, Vertices>;
fn seams(mesh: &Mesh, cfg: &Config, adj: &[Vertices], regions: &mut Regions) -> Result<usize> {
    let body = mesh.tree("body")?;
    let (_, normals) = vertex_normals(&mesh.pos, &mesh.faces, &(0..mesh.ids.len()).collect());
    let mut total = 0;
    for (name, [host, outer, _]) in &cfg.cover {
        let Some(current) = regions.get(name) else {
            continue;
        };
        let mut ring = Vertices::new();
        for (key, ids) in regions.iter() {
            if key == name {
                continue;
            }
            let same = cfg
                .cover
                .iter()
                .any(|(k, [parts, _, _])| k == key && parts == host);
            if !(same || current.is_subset(&body) && ids.is_subset(&body)) {
                continue;
            }
            ring.extend(
                ids.difference(current)
                    .filter(|&&i| !adj[i].is_disjoint(current)),
            );
        }
        if ring.is_empty() {
            continue;
        }
        let tri = triangles(mesh, &part_faces(mesh, &outer[0])?);
        let region = regions.get_mut(name).ok_or("region")?;
        for i in ring {
            if distances(&tri, mesh.pos[i], normals[i]).any(|x| x < 0.15) {
                region.insert(i);
                total += 1;
            }
        }
    }
    Ok(total)
}
fn update(doc: &mut Value, mesh: &mut Mesh, cfg: &Config, regions: &Regions) -> Result<()> {
    let known = |key: &str| {
        cfg.cover.iter().any(|(n, _)| n == key) || cfg.old_cover.iter().any(|n| n == key)
    };
    let parts = rows(&mut doc["mesh"]["parts"])?;
    parts.retain(|p| {
        p["name"]
            .as_str()
            .is_none_or(|n| !known(n) || regions.contains_key(n))
    });
    mesh.parts
        .retain(|key, _| !known(key) || regions.contains_key(key));
    let mut hides = BTreeMap::<String, BTreeSet<String>>::new();
    for (key, [host, _, slots]) in &cfg.cover {
        if !regions.contains_key(key) {
            continue;
        }
        for slot in slots {
            hides.entry(slot.clone()).or_default().insert(key.clone());
        }
        if !mesh.parts.contains_key(key) {
            let parent = match host[0].as_str() {
                k @ ("trousers" | "coat" | "belt" | "armour") => k,
                _ => "body",
            };
            parts.push(json!({"name":key,"parent":parent,"relation":{"kind":"unique"},"color":null,"material":null}));
        }
    }
    for part in parts {
        let key = text(&part["name"])?.to_string();
        if let Some(ids) = regions.get(&key) {
            part["vertices"] = json!(bind::sorted(mesh, ids));
            mesh.parts.insert(key, part.clone());
        }
    }
    for slot in rows(&mut doc["mesh"]["slots"])? {
        let i = active(slot)?;
        let extra = hides.get(text(&slot["name"])?);
        let opt = &mut slot["options"][i];
        let mut keep = list(&opt["hides"])
            .filter(|k| !known(k))
            .map(str::to_string)
            .collect::<Vec<_>>();
        if let Some(keys) = extra {
            keep.extend(keys.iter().cloned());
        }
        if !keep.is_empty() || list(&opt["hides"]).next().is_some() {
            opt["hides"] = json!(keep);
        }
    }
    Ok(())
}
pub fn apply(
    doc: &mut Value,
    mesh: &mut Mesh,
    specs: &[Opening],
    adj: &[Vertices],
    skel: &Value,
    scope: &str,
) -> Result<()> {
    let cfg = bind::config()?;
    let mut regions = bind::regions(&cfg, mesh, skel)?;
    regions.retain(|_, ids| !ids.is_empty());
    let mut slots = cfg.s2_slot.clone();
    for k in slots.keys() {
        if mesh.parts.contains_key(k) {
            regions.insert(k.clone(), mesh.direct(k)?.into_iter().collect());
        }
    }
    for (key, [_, _, keys]) in &cfg.cover {
        slots.insert(key.clone(), keys[0].clone());
    }
    let joined = seams(mesh, &cfg, adj, &mut regions)?;
    let outfit = Outfit::new(doc)?;
    for spec in specs {
        let rim = frame(mesh, adj, spec)?;
        if rim.dia >= 0.16 {
            continue;
        }
        let mut kept = 0;
        for (key, ids) in &mut regions {
            if slots.get(key) != outfit.parts.get(&spec.1 .0) {
                continue;
            }
            let before = ids.len();
            ids.retain(|&i| {
                let p = mesh.pos[i] - rim.center;
                !(-0.01..=1.5 * rim.dia).contains(&p.dot(rim.axis))
                    || p.reject_from_normalized(rim.axis).length() >= rim.dia
            });
            kept += before - ids.len();
        }
        println!("{}: {:.0} mm, {kept} kept", spec.0, rim.dia * 1000.);
    }
    update(doc, mesh, &cfg, &regions)?;
    let mut shown = 0;
    if scope != "none" {
        let hits = sight::sample(mesh, specs, adj)?;
        let outfit = Outfit::new(doc)?;
        let body = mesh.tree("body")?;
        let skin = regions
            .iter()
            .filter_map(|(k, v)| {
                (v.is_subset(&body) || cfg.s2_slot.contains_key(k)).then_some(k.clone())
            })
            .collect::<BTreeSet<_>>();
        let mut cache = HashMap::new();
        for _ in 0..4 {
            let before = shown;
            for off in &outfit.configs {
                let worn = outfit
                    .hides
                    .iter()
                    .filter(|(slot, _)| !off.contains(slot))
                    .flat_map(|(_, v)| v)
                    .collect::<BTreeSet<_>>();
                let mut dirty = false;
                for (_, bad, _) in outfit.visible(mesh, &hits, off, &mut cache)? {
                    for f in bad {
                        let corners = &mesh.faces[f];
                        for (name, ids) in &mut regions {
                            if !worn.contains(name) || (scope == "skin" && !skin.contains(name)) {
                                continue;
                            }
                            if corners.iter().all(|i| ids.contains(i)) {
                                for i in corners {
                                    ids.remove(i);
                                }
                                shown += 1;
                                dirty = true;
                            }
                        }
                    }
                }
                if dirty {
                    update(doc, mesh, &cfg, &regions)?;
                    cache.clear();
                }
            }
            if before == shown {
                break;
            }
        }
    }
    println!("seams: {joined} vertices joined a neighbour region; sight lines un-hid {shown} region faces");
    for (name, ids) in regions {
        println!("{name}: {}", ids.len());
    }
    Ok(())
}
