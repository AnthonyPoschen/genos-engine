use super::{
    json,
    model::{num, round},
    read, rig, root, write, Result, Value,
};
use std::{fs, path::Path, process::Command};

fn existing(path: &Path) -> Result<Option<Value>> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(path)?;
    if bytes.starts_with(b"version https://git-lfs") {
        return Ok(None);
    }
    Ok(Some(serde_json::from_slice(&bytes)?))
}

fn sight(name: &str) -> Option<[f64; 3]> {
    Some(match name {
        "optic_acog" => [0., 0.034, -0.0752],
        "optic_red_dot" => [0., 0.029, -0.0432],
        "optic_holographic" => [0., 0.0425, -0.042],
        "optic_iron" => [0., 0.034, -0.102],
        "optic_mini_reflex" => [0., 0.0228, 0.008],
        _ => return None,
    })
}

fn mount(name: &str, doc: &Value, keys: &Value) -> Result<Value> {
    let (slot, held, choices) = match name {
        "offset_mount_reflex" => (
            "offset_optic",
            "mini_reflex",
            vec!["mini_reflex", "red_dot"],
        ),
        "offset_mount_red_dot" => ("offset_optic", "red_dot", vec!["mini_reflex", "red_dot"]),
        "riser_mini_reflex" => ("riser_optic", "mini_reflex", vec!["mini_reflex"]),
        _ => return Err("unknown mount".into()),
    };
    let socket = doc["sockets"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|s| s["name"] == slot)
        .ok_or("missing mount socket")?;
    let [x, y, z] = [0, 1, 2].map(|i| num(&socket["position"][i]));
    let (sin, cos) = socket["rotation"][2]
        .as_f64()
        .unwrap_or_default()
        .to_radians()
        .sin_cos();
    let [horizontal, height, depth] = sight(&format!("optic_{held}")).ok_or("missing value")?;
    let line = [
        round(x + horizontal * cos - height * sin),
        round(y + horizontal * sin + height * cos),
        round(z + depth),
    ];
    let options: Vec<_> = choices
        .iter()
        .map(|o| {
            let path = format!("assets/meshes/m4/optic_{o}.json");
            json!({"name":o,"mesh":{"path":path,"key":keys[&path]["key"]}})
        })
        .collect();
    let mut cmd = json!({"command":"set_socket","name":"sight_line","position":line});
    if let Some(rotation) = socket.get("rotation") {
        cmd["rotation"] = rotation.clone();
    }
    Ok(
        json!([{"command":"set_slot","name":slot,"order":1,"optional":false,"default":held,"options":options},cmd]),
    )
}

fn slots(source: &Value, old: &Value, m4: bool) -> Result<Value> {
    let mut cmds = Vec::new();
    for s in source.as_array().ok_or("missing slot table")? {
        let prior = old["mesh"]["slots"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|slot| slot["name"] == s["name"]);
        let mut options = Vec::new();
        for o in s["options"].as_array().ok_or("missing slot options")? {
            let mut opt = json!({"name":o["name"],"mesh":o["mesh"]});
            if m4 {
                let mut clips = o["clip_sets"].as_array().cloned().unwrap_or_default();
                if let Some(prev) = prior
                    .and_then(|p| p["options"].as_array())
                    .and_then(|opts| opts.iter().find(|q| q["name"] == o["name"]))
                {
                    for clip in prev["clip_sets"].as_array().into_iter().flatten() {
                        if !clips.iter().any(|k| k["path"] == clip["path"]) {
                            clips.push(clip.clone());
                        }
                    }
                }
                opt["clip_sets"] = Value::Array(clips);
            }
            options.push(opt);
        }
        cmds.push(json!({"command":"set_slot","name":s["name"],"order":s["order"],"optional":s["optional"],"default":s["default"],"options":options}));
    }
    Ok(Value::Array(cmds))
}

fn maps(repo: &Path, source: &Path, dest: &Path, ak: bool) -> Result<()> {
    let src = source.with_extension("");
    let output = dest.with_extension("");
    let src = src.to_str().ok_or("invalid source")?;
    let output = output.to_str().ok_or("invalid destination")?;
    let mut kinds = vec!["albedo", "normal", "orm", "tint_mask"];
    if ak {
        kinds.extend(["albedo_clean", "orm_clean", "finish"]);
    }
    for kind in kinds {
        fs::copy(format!("{src}_{kind}.png"), format!("{output}_{kind}.png"))?;
    }
    let legend = fs::read_to_string(format!("{src}_materials.json"))?
        .replace(&format!("{}/", repo.display()), "");
    fs::write(format!("{output}_materials.json"), legend)?;
    if ak {
        let f = &read(repo.join("assets/weapons/ak_rifle.weapon"))?["finish"];
        if !Command::new(repo.join("target/release/examples/finish_compose"))
            .args([
                output,
                &f["wear"].to_string(),
                &f["dirt"].to_string(),
                "--out",
                output,
            ])
            .status()?
            .success()
        {
            return Err("finish composition failed".into());
        }
    }
    Ok(())
}

pub fn run(family: &str, repo: &Path, work: &Path, only: &[&str]) -> Result<()> {
    let repo = repo.canonicalize()?;
    let m4 = family == "m4";
    let keys = read(root().join(format!("assets/source/{family}/build/keys.json")))?;
    let rifle = format!("assets/meshes/{family}_rifle.json");
    let body = repo.join(&rifle);
    let old = existing(&body)?.unwrap_or_default();
    let mut rigs = Vec::new();
    for (path, entry) in keys.as_object().ok_or("expected object")? {
        if !path.starts_with("assets/meshes/") {
            continue;
        }
        let stem = Path::new(path)
            .file_stem()
            .ok_or("expected stem")?
            .to_str()
            .ok_or("expected str")?;
        let name = match stem {
            "offset_mount_reflex" | "offset_mount_red_dot" => "offset_mount",
            "riser_mini_reflex" => "riser_mount",
            _ => stem,
        };
        let dest = repo.join(path);
        let selected = only.is_empty() || only.contains(&name);
        if selected {
            let dir = match name {
                "m4_rifle" | "ak_rifle" => format!("{family}/built"),
                "pistol" => "pistol/built".into(),
                _ => format!("att/built/{name}"),
            };
            let source = work.join(dir).join(format!("{name}.json"));
            if source.exists() {
                let mut doc = read(&source)?;
                doc["key"] = entry["key"].clone();
                if m4 {
                    if let Some(kept) = existing(&dest)? {
                        for key in ["skeleton", "anim", "clip_sets", "actions"] {
                            if let Some(value) = kept.get(key) {
                                doc[key] = value.clone();
                            }
                        }
                    }
                }
                write(&dest, &doc)?;
                maps(&repo, &source, &dest, !m4)?;
                println!("installed {path}");
            } else {
                println!("missing {}", source.display());
            }
        }
        if m4 {
            if let Some(doc) = existing(&dest)? {
                if let Some(line) = sight(name) {
                    rig::apply(
                        &repo,
                        &dest,
                        &json!([{"command":"set_socket","name":"sight_line","position":line}]),
                        &entry["key"],
                    )?;
                } else if name != stem {
                    rig::apply(&repo, &dest, &mount(stem, &doc, &keys)?, &entry["key"])?;
                }
            }
        }
        let weapon = repo.join(format!("assets/weapons/{name}.weapon"));
        if (selected || !m4) && weapon.exists() && dest.exists() {
            rigs.push((weapon, dest));
        }
    }
    let entry = &keys[&rifle];
    rig::apply(
        &repo,
        &body,
        &slots(&entry["slots"], &old, m4)?,
        &entry["key"],
    )?;
    for (weapon, doc) in rigs {
        rig::run(&repo, &weapon, &doc, false)?;
    }
    Ok(())
}
