use crate::{read, write, Result};
use genos_character::document::execute;
use serde_json::{json, Value};
use std::path::Path;
#[derive(clap::Args)]
pub struct Options {
    /// Path to `mesh_do`.
    mesh_do: String,
    /// Dressed cage document.
    doc: String,
    /// Output command list for `mesh_do`.
    out: String,
}
fn reference(file: &str) -> Result<Value> {
    let path = format!("assets/anims/{file}");
    let doc: Value = read(&path)?;
    Ok(json!({"path":path,"key":doc["key"]}))
}
pub fn run(args: &Options) -> Result {
    let query = |path: &str, cmd: &str| {
        execute(
            Path::new(path),
            &json!({"command":cmd}),
            Some(Path::new(&args.mesh_do)),
        )
    };
    let mesh = |path: &str| -> Result<Value> {
        Ok(json!({"path":path,"key":query(path,"links")?["key"]}))
    };
    let mut slots = query(&args.doc, "slots")?;
    let mut commands = vec![
        json!({"command":"set_socket","name":"shoulder_pocket_r","bone":"clavicle_r","position":[-0.15,1.415,0.14]}),
    ];
    for slot in slots.as_array_mut().ok_or("expected slots")? {
        let mut changed = false;
        let name = slot["name"].clone();
        for option in slot["options"]
            .as_array_mut()
            .ok_or("expected slot options")?
        {
            let (clips, point) = match (name.as_str(), option["name"].as_str()) {
                (Some("top"), Some("ocp_coat")) => ("humanoid_coat.clips", [-0.12, 1.435, 0.175]),
                (Some("armour"), Some("msv")) => ("humanoid_carrier.clips", [-0.11, 1.445, 0.19]),
                _ => continue,
            };
            option["clip_sets"] = json!([reference(clips)?]);
            option["sockets"] =
                json!([{"name":"shoulder_pocket_r","bone":"clavicle_r","position":point}]);
            changed = true;
        }
        if changed {
            slot["command"] = json!("set_slot");
            commands.push(slot.take());
        }
    }
    commands.push(json!({"command":"set_slot","name":"weapon","order":14,"optional":false,"default":"m4_rifle","options":[
{"name":"m4_rifle","mesh":mesh("assets/meshes/m4_rifle.json")?,"clip_sets":[reference("humanoid_m4.clips")?]},
{"name":"pistol","mesh":mesh("assets/meshes/pistol.json")?,"clip_sets":[reference("humanoid_pistol.clips")?]}]}));
    commands.push(json!({"command":"set_anim","anim":reference("humanoid.anim")?}));
    let sets = ["hands", "locomotion", "combat", "aim", "directional"]
        .map(|s| reference(&format!("humanoid_{s}.clips")))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    commands.push(json!({"command":"set_clip_sets","clip_sets":sets}));
    write(&args.out, &commands)
}
