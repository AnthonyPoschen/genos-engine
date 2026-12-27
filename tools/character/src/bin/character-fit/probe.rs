use super::{fs, read, save, PathBuf, Result};
use clap::Args;
use genos_character::{author, surface_check};
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Args)]
pub struct Options {
    /// Native dressed character.
    doc: PathBuf,
    /// Slot choices such as armour=none. Removing armour clears its attachments.
    #[arg(long,num_args=0..)]
    wear: Vec<String>,
    /// Comma-separated pose names.
    #[arg(long, value_delimiter = ',')]
    only: Vec<String>,
    /// Clip groups from the posed-check table.
    #[arg(long, value_delimiter = ',', default_value = "normal,production")]
    sets: Vec<String>,
    /// Static clips written by posed-check --clips-only.
    #[arg(long, default_value = "genos-debug/soldier/rig5/clips/pose_clips.json")]
    clips: PathBuf,
    /// Number of visible patches to list per pose in wear-probe.
    #[arg(long, default_value_t = 0)]
    list: usize,
    /// Scratch and reports (default `genos-debug/soldier/rig5/layer_probe` or `wear_probe`).
    #[arg(long)]
    out: Option<PathBuf>,
    /// Native mesh command executable.
    #[arg(long, default_value = "target/release/examples/mesh_do")]
    mesh_do: PathBuf,
}
impl Options {
    pub fn run(&self, wear_probe: bool) -> Result<()> {
        let name = if wear_probe {
            "wear_probe"
        } else {
            "layer_probe"
        };
        let out = self
            .out
            .clone()
            .unwrap_or_else(|| PathBuf::from("genos-debug/soldier/rig5").join(name));
        fs::create_dir_all(&out)?;
        let dir = tempfile::tempdir_in(&out)?;
        let mut wear = BTreeMap::new();
        for choice in &self.wear {
            let (slot, value) = choice.split_once('=').ok_or("expected slot=option")?;
            wear.insert(slot, value);
            if slot == "armour" && value == "none" {
                for part in "pouch_front_l pouch_front_c pouch_front_r pouch_admin pouch_side_l pouch_side_r back".split_whitespace(){wear.insert(part,"none");}
            }
        }
        let mut commands: Vec<_> = wear
            .into_iter()
            .map(|(slot, option)| json!({"command":"set_active","slot":slot,"option":option}))
            .collect();
        let table = read(&self.clips)?;
        let clips: Vec<_> = self
            .sets
            .iter()
            .flat_map(|key| table[key].as_array().into_iter().flatten())
            .filter(|clip| {
                self.only.is_empty() || self.only.iter().any(|name| clip["name"] == *name)
            })
            .cloned()
            .collect();
        if wear_probe {
            let work = dir.path().join("wear_probe.gmesh");
            fs::copy(&self.doc, &work)?;
            if !commands.is_empty() {
                author::run(&self.mesh_do, &work, &commands, true)?;
            }
            surface_check::inspect(
                &self.mesh_do,
                &work,
                &[("worn", clips)],
                &out,
                self.list,
                true,
            )?;
        } else {
            let (mut doc, _) = author::export(&self.mesh_do, &self.doc)?;
            doc["clip_sets"] = json!([]);
            for slot in doc["mesh"]["slots"].as_array_mut().ok_or("slots")? {
                for choice in slot["options"].as_array_mut().ok_or("options")? {
                    choice["clip_sets"] = json!([]);
                }
            }
            doc["mesh"]["clips"] = json!([]);
            let file = dir.path().join("layers.json");
            save(&file, &doc)?;
            let count = clips.len();
            commands.extend(clips);
            commands
                .push(json!({"command":"layer_check","reach":0.05,"poses":"clips","summary":true}));
            let results = author::run(&self.mesh_do, &file, &commands, false)?;
            let result = results.last().ok_or("missing layer reply")?;
            println!(
                "failing {}/{} over {count} poses",
                result["failing"], result["checked"]
            );
            for line in result
                .get("pairs")
                .unwrap_or(&result["lines"])
                .as_array()
                .into_iter()
                .flatten()
            {
                println!("   {line}");
            }
        }
        Ok(())
    }
}
