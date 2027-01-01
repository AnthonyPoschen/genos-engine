use super::{
    array, bounds, fs, group, json, load, mean, neighbours, ray_hits, read, rows, sorted, text,
    tris, vertex_normals, write, BTreeMap, Config, HashMap, Mesh, Path, Result, Value, Vec3,
    Vertices,
};
pub fn regions(cfg: &Config, mesh: &Mesh, skel: &Value) -> Result<BTreeMap<String, Vertices>> {
    let adj = neighbours(mesh);
    let body = mesh.tree("body")?;
    let (_, normals) = vertex_normals(&mesh.pos, &mesh.faces, &(0..mesh.ids.len()).collect());
    let mut out = BTreeMap::new();
    let mut hosts = BTreeMap::new();
    for (name, [parts, garments, _]) in &cfg.cover {
        let outer = group(mesh, garments, false)?;
        let inner = &group(mesh, parts, true)? - &outer;
        hosts.insert(name, group(mesh, parts, false)?);
        let faces: Vec<_> = mesh
            .faces
            .iter()
            .filter(|f| f.iter().all(|i| outer.contains(i)))
            .cloned()
            .collect();
        let triangles = tris(&faces)
            .iter()
            .map(|t| t.map(|i| mesh.pos[i]))
            .collect::<Vec<_>>();
        let origins = inner.iter().map(|&i| mesh.pos[i]).collect::<Vec<_>>();
        let dirs = inner.iter().map(|&i| normals[i]).collect::<Vec<_>>();
        let (hits, _) = ray_hits(&origins, &dirs, &triangles, cfg.cover_reach);
        let covered = inner
            .into_iter()
            .zip(hits)
            .filter_map(|(i, d)| (d > 0. && d < cfg.cover_reach).then_some(i))
            .collect::<Vertices>();
        out.insert(name.clone(), covered);
    }
    for (name, [parts, _, slots]) in &cfg.cover {
        let on_body = hosts[name].is_subset(&body);
        let host = if on_body { &body } else { &hosts[name] };
        let mut every = Vertices::new();
        if on_body {
            for (p, slot) in &cfg.s2_slot {
                if slots.contains(slot) && mesh.parts.contains_key(p) {
                    every.extend(mesh.tree(p)?);
                }
            }
        }
        for (other, [source, _, keys]) in &cfg.cover {
            if keys.len() == slots.len()
                && keys.iter().all(|k| slots.contains(k))
                && if on_body {
                    hosts[other].is_subset(&body)
                } else {
                    source == parts
                }
            {
                every.extend(&out[other]);
            }
        }
        let covered = out.get_mut(name).ok_or("region")?;
        covered.retain(|&i| {
            !adj[i]
                .iter()
                .any(|j| host.contains(j) && !every.contains(j))
        });
    }
    for side in ["l", "r"] {
        let joint = |p: &str| -> Result<Vec3> {
            let name = format!("{p}_{side}");
            let bone = array(&skel["bones"])?
                .iter()
                .find(|b| b["name"] == name)
                .ok_or("missing arm joint")?;
            Ok(serde_json::from_value(bone["position"].clone())?)
        };
        let elbow = joint("forearm")?;
        let along = (elbow - joint("upper_arm")?).normalize();
        let front = Vec3::Z.reject_from_normalized(along).normalize();
        let arm = out
            .get_mut(&format!("arm_cover_{side}"))
            .ok_or("arm region")?;
        let before = arm.len();
        arm.retain(|&i| {
            let v = mesh.pos[i] - elbow;
            v.dot(along).abs() >= cfg.crease[0] || v.dot(front) <= cfg.crease[1]
        });
        println!(
            "elbow crease {side}: {} skin vertices stay drawn",
            before - arm.len()
        );
    }
    Ok(out)
}
fn sockets(cfg: &Config, m: &Mesh, doc: &Value) -> Result<Vec<Value>> {
    let mut out = vec![];
    let mut socket = |name: &str, bone: &str, mut p: Vec3, r: Vec3| {
        if p.x.abs() < 1e-4 {
            p.x = 0.;
        }
        out.push(json!({"command":"set_socket","name":name,"bone":bone,"position":p,"rotation":r}));
    };
    for s in array(&doc["sockets"])? {
        let key = text(&s["name"])?;
        if let Some(bone) = cfg.socket_bones.get(key) {
            let rotation = if s["rotation"].is_null() {
                Vec3::ZERO
            } else {
                serde_json::from_value(s["rotation"].clone())?
            };
            socket(
                key,
                bone,
                serde_json::from_value(s["position"].clone())?,
                rotation,
            );
        }
    }
    socket("weapon", "weapon", cfg.weapon[0], cfg.weapon[1]);
    let round = |p: Vec3| p.map(|x| (x * 1e6).round_ties_even() / 1e6);
    for (key, p) in [("helmet", "helmet_shell"), ("eyewear", "nose_pads")] {
        let (lo, hi) = bounds(&m.points(p)?);
        socket(key, "head", round((lo + hi) * 0.5), Vec3::ZERO);
    }
    let pouch = m
        .direct("pouch_front_l")?
        .into_iter()
        .map(|i| m.pos[i])
        .collect::<Vec<_>>();
    let high = bounds(&pouch).1.y;
    let mut mouth = mean(
        &pouch
            .into_iter()
            .filter(|p| p.y > high - 0.005)
            .collect::<Vec<_>>(),
    );
    mouth.y = high;
    socket("mag_pouch_l", "chest", round(mouth), Vec3::ZERO);
    Ok(out)
}
pub fn prepare(cfg: &Config, path: &Path, bound: &Path, skeleton: &Path, out: &Path) -> Result<()> {
    let mut doc = read(path)?;
    let mesh = load(path)?;
    let source = read(bound)?;
    let body = sorted(&mesh, &mesh.tree("body")?);
    let map: HashMap<_, _> = array(&source["mesh"]["weights"])?
        .iter()
        .map(|w| (w[0].as_u64().unwrap_or_default(), w))
        .collect();
    let missing = body.iter().filter(|i| !map.contains_key(i)).count();
    if missing != 0 {
        return Err(format!(
            "{missing} body vertices have no weight in {}",
            bound.display()
        )
        .into());
    }
    let old = |v: &Value| {
        cfg.cover.iter().any(|(k, _)| *v == *k) || cfg.old_cover.iter().any(|k| *v == *k)
    };
    let m = &mut doc["mesh"];
    rows(&mut m["parts"])?
        .retain(|p| !old(&p["name"]) && p["name"] != "knee_pad_l" && p["name"] != "knee_pad_r");
    if m["correctives"].is_null() {
        m["correctives"] = json!([]);
    }
    rows(&mut m["correctives"])?.retain(|c| c.get("bone").is_none());
    m["bones"] = source["mesh"]["bones"].clone();
    m["weights"] = json!(body.iter().map(|i| map[i]).collect::<Vec<_>>());
    let mut key = Value::Null;
    for line in fs::read_to_string("asset-registry.jsonl")?.lines() {
        let row: Value = serde_json::from_str(line)?;
        if row["path"] == cfg.skeleton_path {
            key = row["key"].clone();
        }
    }
    doc["skeleton"] = json!({"path":cfg.skeleton_path,"key":key});
    let mut cmds = vec![];
    for (side, sign) in [("l", 1.), ("r", -1.)] {
        let ids = mesh
            .direct("knee_pads")?
            .into_iter()
            .filter(|&i| mesh.pos[i].x * sign > 0.)
            .collect();
        cmds.push(json!({"command":"add_part","name":format!("knee_pad_{side}"),"parent":"knee_pads","vertices":sorted(&mesh,&ids)}));
    }
    let cover = regions(cfg, &mesh, &read(skeleton)?)?;
    let mut hides = HashMap::<_, Vec<_>>::new();
    for (name, [parts, _, slots]) in &cfg.cover {
        if cover[name].is_empty() {
            continue;
        }
        let parent = match parts[0].as_str() {
            s @ ("trousers" | "coat" | "belt" | "armour") => s,
            _ => "body",
        };
        cmds.push(json!({"command":"add_part","name":name,"parent":parent,"vertices":sorted(&mesh,&cover[name])}));
        for slot in slots {
            hides.entry(slot.as_str()).or_default().push(name);
        }
    }
    for slot in array(&doc["mesh"]["slots"])? {
        let Some(extra) = hides.get(text(&slot["name"])?) else {
            continue;
        };
        let opt = array(&slot["options"])?
            .iter()
            .find(|o| o["name"] == slot["default"])
            .ok_or("missing default")?;
        let mut keep = opt["hides"].as_array().cloned().unwrap_or_default();
        keep.retain(|h| !old(h));
        keep.extend(extra.iter().map(|n| json!(n)));
        let mut cmd = json!({"command":"set_option_effects","slot":slot["name"],"option":opt["name"],"hides":keep});
        if opt["shapes"].as_array().is_some_and(|a| !a.is_empty()) {
            cmd["shapes"] = opt["shapes"].clone();
        }
        cmds.push(cmd);
    }
    for p in &cfg.cloth {
        cmds.push(json!({"command":"transfer_weights","from":"body","to":p}));
    }
    for p in &cfg.cloth {
        cmds.push(json!({"command":"smooth_weights","vertices":sorted(&mesh,&mesh.tree(p)?),"steps":cfg.smooth_steps,"strength":cfg.smooth_strength}));
    }
    for (p, b, desc) in &cfg.locks {
        cmds.push(json!({"command":"lock_part_bone","part":p,"bone":b,"descendants":desc}));
    }
    cmds.extend(sockets(cfg, &mesh, &doc)?);
    write(out, &json!(cmds))?;
    write(path, &doc)?;
    println!(
        "prep: {} body vertices weighted, {} steps -> {}",
        body.len(),
        cmds.len(),
        out.display()
    );
    Ok(())
}
