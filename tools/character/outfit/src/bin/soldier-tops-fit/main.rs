use genos_character_outfit::tops::{array, shaped, Samples, Weights, TOOL, VEST};
use genos_character_outfit::{
    args, centre, fs, id, json, list, mesh, option, read, replies, save, BTreeMap, Body, Path,
    PathBuf, Result, Value, Vec3,
};
mod regions;
mod sockets;
const TOPS: [&str; 3] = ["tshirt", "combat_shirt", "blouse"];
const OTHER: [&str; 3] = ["tshirt", "blouse", "none"];
const HOSTS: [&str; 2] = ["belt", "armour"];
fn suffix(top: &str) -> String {
    format!("_fit_{}", if top == "none" { "bare" } else { top })
}
fn fit(gear: &str, top: &str) -> Value {
    let mut parts = vec![gear];
    let mut under = TOPS.to_vec();
    let mut rigid = vec![];
    if gear == "belt" {
        parts.push("pouch_dump");
        rigid.push("pouch_dump");
    } else {
        parts.extend(VEST);
        under.push("belt");
        rigid.extend(["carrier_front", "carrier_back", "front_mags"]);
        rigid.extend_from_slice(&VEST[3..]);
    }
    under.extend(["trousers", "body"]);
    json!({"command":"fit_to_layer","parts":parts,"under":under,"option":{"slot":"top","option":top},"rigid":rigid,"gap":0.003,"name":format!("{gear}{}",suffix(top))})
}
fn report(rep: &Value) {
    let mut summary = rep.clone();
    if let Some(obj) = summary.as_object_mut() {
        obj.remove("rigid");
        for v in obj.values_mut() {
            if let Some(x) = v.as_f64().filter(|_| v.is_f64()) {
                *v = json!((x * 1e4).round_ties_even() / 10.);
            }
        }
    }
    println!("fit {summary}");
}
struct Work {
    g: String,
    j: String,
}
fn run(path: &str, cmds: &[Value], write: bool) -> Result<Value> {
    replies(&mesh(TOOL, path, &json!(cmds), write)?)
}
fn store(path: &str) -> Value {
    json!({"command":"save","path":path})
}
fn row(i: usize, p: Vec3) -> Value {
    json!([i, p.x, p.y, p.z])
}
fn position(r: &Value) -> Result<Vec3> {
    Ok(serde_json::from_value(json!([r[1], r[2], r[3]]))?)
}
impl Work {
    fn load(&self) -> Result<Value> {
        run(&self.g, &[store(&self.j)], false)?;
        read(&self.j)
    }
    fn save(&self, doc: &Value) -> Result {
        save(&self.j, doc)?;
        run(&self.j, &[store(&self.g)], false)?;
        Ok(())
    }
    fn panels(&self, b: &Body) -> Result {
        let mut cmds = vec![];
        for name in ["carrier_front", "carrier_back", "front_mags"] {
            if b.parts.contains_key(name) {
                cmds.push(json!({"command":"remove_part","name":name}));
            }
        }
        for (name, plate) in [
            ("carrier_front", "plate_front"),
            ("carrier_back", "plate_back"),
        ] {
            let surface = Samples::new(&b.triangles(plate)?, 0.004)?;
            let mut ids = b.tree(plate)?;
            ids.extend(
                b.part("armour")?
                    .iter()
                    .copied()
                    .filter(|&i| surface.closest(b.pos[i]).0 <= 0.02),
            );
            cmds.push(json!({"command":"add_part","name":name,"parent":"armour","vertices":ids}));
            println!("panel {name} {}", ids.len());
        }
        cmds.push(
            json!({"command":"add_part","name":"front_mags","vertices":b.union(&VEST[..3])?}),
        );
        run(&self.g, &cmds, true)?;
        Ok(())
    }
    fn bake(&self, gear: &str, moved: &mut BTreeMap<usize, Vec3>) -> Result {
        let rep = run(&self.g, &[fit(gear, "combat_shirt"), store(&self.j)], true)?;
        report(&rep[0]);
        let mut doc = read(&self.j)?;
        let name = format!("{gear}_fit_combat_shirt");
        let mesh = &mut doc["mesh"];
        let mut deltas = BTreeMap::new();
        for c in list(&mesh["correctives"])?
            .iter()
            .filter(|c| c["name"] == name)
        {
            for r in list(&c["deltas"])? {
                let i = id(&r[0])?;
                let delta = position(r)?;
                deltas.insert(i, delta);
                *moved.entry(i).or_default() += delta;
            }
        }
        for r in array(&mut mesh["vertices"])? {
            let i = id(&r[0])?;
            if let Some(delta) = deltas.get(&i) {
                *r = row(i, position(r)? + *delta);
            }
        }
        array(&mut mesh["correctives"])?.retain(|c| c["name"] != name);
        for slot in array(&mut mesh["slots"])? {
            let remove = |o: &mut Value| {
                if let Some(shapes) = o.get_mut("shapes").and_then(Value::as_object_mut) {
                    shapes.remove(&name);
                }
            };
            for o in array(&mut slot["options"])? {
                remove(o);
            }
            if let Some(o) = slot.get_mut("none") {
                remove(o);
            }
        }
        self.save(&doc)
    }
    fn seat(&self, top: &str) -> Result {
        let rest = top == "combat_shirt";
        for _ in 0..3 {
            let report = run(
                &self.g,
                &[
                    json!({"command":"set_active","slot":"top","option":top}),
                    json!({"command":"layer_check","reach":0.05,"poses":"rest"}),
                ],
                false,
            )?;
            let mut steps = vec![];
            for pair in list(&report[1]["pairs"])? {
                let host = pair["inner"].as_str().ok_or("missing inner")?;
                let pouch = pair["outer"].as_str().ok_or("missing outer")?;
                let depth = pair["rest"]["max_depth"].as_f64().unwrap_or(0.);
                if ((host == "armour" && VEST.contains(&pouch))
                    || (host == "belt" && pouch == "pouch_dump"))
                    && id(&pair["rest"]["vertices"])? > 0
                    && depth <= 0.012
                {
                    steps.push((host, pouch, depth));
                }
            }
            if steps.is_empty() {
                break;
            }
            let mut doc = self.load()?;
            let body = Body::parse(&doc)?;
            let weights = if rest {
                Weights::new()
            } else {
                HOSTS.map(|h| (format!("{h}{}", suffix(top)), 1.)).into()
            };
            let pos = shaped(&doc, &body, &weights)?;
            for (host, pouch, depth) in steps {
                let ids = body.tree(pouch)?;
                let center = centre(ids.iter().map(|&i| pos[i]));
                let near: Vec<_> = body
                    .tree(host)?
                    .iter()
                    .map(|&i| pos[i])
                    .filter(|p| p.distance(center) < 0.08)
                    .collect();
                let step = if near.is_empty() {
                    Vec3::ZERO
                } else {
                    (center - centre(near)).normalize_or_zero() * (depth + 0.0005)
                };
                println!(
                    "seat {top}: {pouch} out of {host} by {:.1} mm",
                    (depth + 0.0005) * 1000.
                );
                if rest {
                    for r in array(&mut doc["mesh"]["vertices"])? {
                        let i = id(&r[0])?;
                        if ids.contains(&i) {
                            *r = row(i, position(r)? + step);
                        }
                    }
                } else {
                    let name = format!("{host}{}", suffix(top));
                    let shape = array(&mut doc["mesh"]["correctives"])?
                        .iter_mut()
                        .find(|c| c["name"] == name)
                        .ok_or("missing host fit")?;
                    let mut deltas = BTreeMap::new();
                    for r in list(&shape["deltas"])? {
                        deltas.insert(id(&r[0])?, position(r)?);
                    }
                    for i in ids {
                        *deltas.entry(i).or_default() += step;
                    }
                    shape["deltas"] = json!(deltas
                        .into_iter()
                        .map(|(i, p)| row(i, p))
                        .collect::<Vec<_>>());
                }
            }
            self.save(&doc)?;
        }
        Ok(())
    }
    fn alternatives(&self) -> Result {
        let mut cmds = vec![];
        for t in OTHER {
            for gear in HOSTS {
                cmds.push(fit(gear, t));
            }
        }
        for t in OTHER {
            let shapes: Weights = HOSTS.map(|g| (format!("{g}{}", suffix(t)), 1.)).into();
            cmds.push(
                json!({"command":"set_option_effects","slot":"top","option":t,"shapes":shapes}),
            );
        }
        cmds.push(store(&self.g));
        for rep in list(&run(&self.g, &cmds, true)?)?.iter().take(6) {
            report(rep);
        }
        for top in OTHER {
            self.seat(top)?;
        }
        Ok(())
    }
}
fn main() -> Result {
    let Some(mut a) = args("soldier-tops-fit DOC OUT [--work genos-debug/soldier/tops/work] | press DOC.json | refit DOC.gmesh DOC.json")
    else {
        return Ok(());
    };
    match &a[..] {
        [mode, path] if mode == "press" => {
            let mut doc = read(path)?;
            regions::press(&mut doc)?;
            return save(path, &doc);
        }
        [mode, g, j] if mode == "refit" => {
            let work = Work {
                g: g.clone(),
                j: j.clone(),
            };
            let body = Body::parse(&work.load()?)?;
            let mags = body.union(&VEST[..3])?;
            let rep = run(
                g,
                &[
                    json!({"command":"add_part","name":"front_mags","vertices":mags}),
                    fit("belt", "blouse"),
                    fit("armour", "blouse"),
                    json!({"command":"remove_part","name":"front_mags"}),
                ],
                true,
            )?;
            report(&rep[1]);
            report(&rep[2]);
            return work.seat("blouse");
        }
        _ => (),
    }
    let dir = option(
        &mut a,
        "--work",
        PathBuf::from("genos-debug/soldier/tops/work"),
    )?;
    let [input, out] = &a[..] else {
        return Err("expected doc out".into());
    };
    fs::create_dir_all(&dir)?;
    let work = Work {
        g: dir.join("fit1.gmesh").to_string_lossy().into_owned(),
        j: dir.join("fit1.json").to_string_lossy().into_owned(),
    };
    fs::copy(input, &work.g)?;
    let original = Body::parse(&work.load()?)?;
    work.panels(&original)?;
    let mut moved = BTreeMap::new();
    for gear in HOSTS {
        work.bake(gear, &mut moved)?;
    }
    work.seat("combat_shirt")?;
    let mut doc = work.load()?;
    regions::press(&mut doc)?;
    work.save(&doc)?;
    work.alternatives()?;
    let mut doc = work.load()?;
    regions::update(&mut doc)?;
    save(&work.j, &doc)?;
    let mut cmds = sockets::commands(&doc, &original, &moved)?;
    cmds.extend([
        json!({"command":"sockets"}),
        json!({"command":"remove_part","name":"front_mags"}),
        store(&work.g),
    ]);
    let rep = run(&work.j, &cmds, false)?;
    println!(
        "sockets {}",
        rep[cmds.len() - 3]
            .to_string()
            .chars()
            .take(1500)
            .collect::<String>()
    );
    fs::copy(&work.g, out)?;
    fs::remove_file(&work.j)?;
    for path in [&work.g, &work.j] {
        let history = format!("{path}.history.json");
        if Path::new(&history).exists() {
            fs::remove_file(history)?;
        }
    }
    Ok(())
}
