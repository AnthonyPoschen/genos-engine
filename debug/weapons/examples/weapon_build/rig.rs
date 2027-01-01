use super::{json, model::num, read, root, Result, Value};
use std::{
    path::Path,
    process::{Command, Stdio},
};

pub fn apply(root: &Path, path: &Path, commands: &Value, key: &Value) -> Result<()> {
    let status = Command::new(root.join("target/release/examples/mesh_do"))
        .arg(path)
        .arg(commands.to_string())
        .stdout(Stdio::null())
        .status()?;
    if !status.success() {
        return Err(format!("mesh_do failed on {}", path.display()).into());
    }
    if &read(path)?["key"] != key {
        return Err(format!("save changed key for {}", path.display()).into());
    }
    Ok(())
}

pub fn run(repo: &Path, weapon: &Path, path: &Path, print: bool) -> Result<()> {
    let mechanism = read(weapon)?;
    let doc = read(path)?;
    let name = weapon
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("invalid weapon path")?;
    let sockets = read(root().join("assets/source/m4/build/sockets.json"))?;
    let specs = sockets[name].as_array().ok_or("unknown weapon")?;
    let mesh = &doc["mesh"];
    let bones = mesh["bones"].as_array().ok_or("missing bones")?;
    let parts = mesh["parts"].as_array().ok_or("missing parts")?;
    let mut cmds = Vec::new();
    if !bones.iter().any(|b| b["name"] == "weapon") {
        cmds.push(
            json!({"command":"add_bone","name":"weapon","position":[0,0,0],"tail":[0,0,0.1]}),
        );
    }
    for role in mechanism["roles"].as_array().ok_or("missing roles")? {
        let bone = role.get("bone").unwrap_or(&role["role"]);
        let pivot = role.get("pivot").cloned().unwrap_or(json!([0, 0, 0]));
        let tail = [0, 1, 2].map(|k| num(&pivot[k]) + 0.03 * num(&role["axis"][k]));
        if bones.iter().any(|b| b["name"] == *bone) {
            cmds.push(json!({"command":"move_bone","name":bone,"position":pivot,"tail":tail}));
        } else {
            cmds.push(json!({"command":"add_bone","name":bone,"parent":"weapon","position":pivot,"tail":tail}));
        }
        for part in role["parts"].as_array().into_iter().flatten() {
            if !parts.iter().any(|p| p["name"] == *part) {
                return Err(format!(
                    "{}: missing part {part} in {}",
                    role["role"],
                    path.display()
                )
                .into());
            }
            cmds.push(
                json!({"command":"lock_part_bone","part":part,"bone":bone,"descendants":true}),
            );
        }
    }
    let old = doc["sockets"].as_array().map_or_default(Vec::as_slice);
    for spec in specs {
        let previous = old.iter().find(|s| s["name"] == spec[0]);
        let pos = if spec[2].is_null() {
            &previous.ok_or("missing magazine seat")?["position"]
        } else {
            &spec[2]
        };
        let mut cmd = json!({"command":"set_socket","name":spec[0],"bone":spec[1],"position":pos});
        if let Some(rot) = spec
            .get(3)
            .or_else(|| previous.and_then(|s| s.get("rotation")))
        {
            cmd["rotation"] = rot.clone();
        }
        cmds.push(cmd);
    }
    for sock in old {
        if sock["bone"].as_str().unwrap_or("").is_empty()
            && !specs.iter().any(|s| s[0] == sock["name"])
        {
            let mut cmd = json!({"command":"set_socket","name":sock["name"],"bone":"weapon","position":sock["position"]});
            if let Some(rot) = sock.get("rotation") {
                cmd["rotation"] = rot.clone();
            }
            cmds.push(cmd);
        }
    }
    if print {
        println!("{}", serde_json::to_string_pretty(&cmds)?);
    } else {
        apply(repo, path, &Value::Array(cmds), &doc["key"])?;
        println!("rigged {}", path.display());
    }
    Ok(())
}
