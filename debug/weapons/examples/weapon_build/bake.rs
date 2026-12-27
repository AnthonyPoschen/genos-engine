use super::{json, model, read, root, write, Result, Value};
use std::fmt::Write;
use std::{collections::BTreeSet, fs, path::Path, process::Command};
pub fn recipes(repo: &Path) -> Result<()> {
    let recipes = read(root().join("assets/source/ak/build/recipes.json"))?;
    for (name, body) in recipes.as_object().ok_or("expected object")? {
        let path = repo.join(format!("assets/materials/{name}.recipe"));
        let mut doc = body.clone();
        doc["format"] = json!("genos-material-recipe");
        doc["version"] = json!(1);
        if path.exists() {
            if let Some(key) = read(&path)?.get("key") {
                doc["key"] = key.clone();
            }
        }
        fs::write(path, format!("{}\n", serde_json::to_string_pretty(&doc)?))?;
    }
    Ok(())
}
pub fn assemble(doc: &str, lod: &str, options: &[&str]) -> Result<()> {
    let mut cmds = Vec::new();
    for opt in options {
        let slot = match opt.split('_').next().ok_or("missing value")? {
            "optic" => "optic",
            "muzzle" => "muzzle",
            "foregrip" => "foregrip",
            "rail" => "rail_side",
            "sight" => "rail_top",
            "mag" => "magazine",
            _ => return Err(format!("unknown attachment {opt}").into()),
        };
        cmds.push(json!({"command":"import_document","part":opt,"socket":slot,"path":std::env::current_dir()?.join(format!("att/{opt}.{lod}/doc.json"))}));
    }
    write(format!("{doc}.import.json"), &Value::Array(cmds))
}
pub fn ak(repo: &Path, work: &Path, only: &[&str]) -> Result<()> {
    let repo = repo.canonicalize()?;
    fs::create_dir_all(work)?;
    let work = work.canonicalize()?;
    let finish = &read(repo.join("assets/weapons/ak_rifle.weapon"))?["finish"];
    let keys = read(repo.join("assets/source/ak/build/keys.json"))?;
    let mut names = vec!["ak_rifle"];
    for slot in keys["assets/meshes/ak_rifle.json"]["slots"]
        .as_array()
        .ok_or("expected array")?
    {
        for opt in slot["options"].as_array().ok_or("expected array")? {
            names.push(
                Path::new(opt["mesh"]["path"].as_str().ok_or("expected str")?)
                    .file_stem()
                    .ok_or("expected stem")?
                    .to_str()
                    .ok_or("expected str")?,
            );
        }
    }
    if let Some(name) = only.iter().find(|name| !names.contains(name)) {
        return Err(format!("unknown model {name}").into());
    }
    for name in names {
        if !only.is_empty() && !only.contains(&name) {
            continue;
        }
        let hi = model::generate("ak", name, "hi", false)?;
        let lo = model::generate("ak", name, "lo", false)?;
        let body = name == "ak_rifle";
        let mut args = if body {
            "--ao-radius 0.015 --finish-layers".to_string()
        } else {
            "--finish-layers".into()
        };
        let materials: BTreeSet<_> = hi
            .iter()
            .filter(|c| c["command"] == "set_part_material")
            .filter_map(|c| c["material"].as_str())
            .collect();
        for mat in materials {
            let recipe = read(repo.join(format!("assets/materials/{mat}.recipe")))?;
            for param in ["wear", "dirt"] {
                let default = recipe["params"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|p| p["name"] == param)
                    .map_or(0.25, |p| p["default"].as_f64().unwrap_or_default());
                if default > 0. {
                    write!(args, " --param {mat}.{param}={}", finish[param])?;
                }
            }
        }
        let size = match name {
            "ak_rifle" => "4096",
            "rear_sight" | "muzzle_brake" | "muzzle_thread_protector" => "1024",
            _ => "2048",
        };
        let out = if body {
            "ak/built".to_owned()
        } else {
            format!("att/built/{name}")
        };
        let high = work.join(format!("{name}_hi.json"));
        let low = work.join(format!("{name}_lo.json"));
        write(&high, &Value::Array(hi))?;
        write(&low, &Value::Array(lo))?;
        let status = Command::new("bash")
            .arg(repo.join("assets/source/m4/build/bake.sh"))
            .arg(name)
            .arg(high)
            .arg(low)
            .args([size, "3", &out, if body { "10" } else { "8" }, &args])
            .current_dir(&work)
            .status()?;
        if !status.success() {
            return Err(format!("bake failed for {name}").into());
        }
    }
    Ok(())
}
