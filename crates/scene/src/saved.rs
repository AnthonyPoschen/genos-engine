//! The objects an edit session saves into a scene file.
//!
//! A scene is one format, `.scene`. Its launch lines (`name`, `kind`,
//! `checkpoint`, and the others) are written by a person or an agent. The
//! edit session writes the placed objects below them as `model`, `material`,
//! `slot` and `solid` lines, and on each save replaces only those lines. The
//! scene file parser reads them back as [`SavedObjects`].
//!
//! ```text
//! model INDEX:GENERATION TX TY TZ RX RY RZ RW SX SY SZ ASSET NAME...
//! material NAME METALLIC ROUGHNESS
//! slot SLOT [PATH]
//! solid INDEX:GENERATION X Y Z YAW SIZE HEIGHT
//! ```
//!
//! A `material` line belongs to the `model` above it, and a `slot` line to
//! the `material` above it.
//! [`Overrides`] stores the editor's changes to the objects the scene builds.

use crate::types::Scene;

mod overrides;
pub use overrides::{default_instance_name, instance_label, Overrides};

/// The keys of the saved-object lines.
pub const KEYS: [&str; 4] = ["model", "material", "slot", "solid"];
/// The comment line the edit session writes above the saved objects.
pub const MARKER: &str = "# Objects saved by the edit session. A save replaces the model, material, slot and solid lines.";

/// One saved material slot.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSlot {
    pub slot: String,
    pub path: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SavedMaterial {
    pub name: String,
    pub metallic: f32,
    pub roughness: f32,
    pub slots: Vec<SavedSlot>,
}

/// One saved model row.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedModel {
    /// The scene handle as `index:generation`.
    pub handle: (u32, u32),
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    /// The asset path.
    pub asset: String,
    pub name: String,
    pub materials: Vec<SavedMaterial>,
}

/// One saved solid.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedSolid {
    pub handle: (u32, u32),
    pub position: [f32; 3],
    pub yaw: f32,
    pub size: f32,
    pub height: f32,
}

/// The saved objects of one scene file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedObjects {
    pub models: Vec<SavedModel>,
    pub solids: Vec<SavedSolid>,
}

fn parse_handle(text: &str) -> Result<(u32, u32), String> {
    let (index, generation) = text.split_once(':').ok_or_else(|| format!("{text} is not INDEX:GENERATION"))?;
    Ok((index.parse().map_err(|_| format!("{text}: bad index"))?, generation.parse().map_err(|_| format!("{text}: bad generation"))?))
}

fn numbers<const N: usize>(words: &[&str], what: &str) -> Result<[f32; N], String> {
    let mut out = [0.0; N];
    for (slot, word) in out.iter_mut().zip(words) {
        *slot = word.parse::<f32>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("{what}: {word} is not a finite number"))?;
    }
    if words.len() < N {
        return Err(format!("{what} is short"));
    }
    Ok(out)
}

impl SavedObjects {
    /// The objects of `scene` an edit session saves: its saved models (not
    /// the rows of open mesh documents) and its solids.
    #[must_use]
    pub fn from_scene(scene: &Scene) -> SavedObjects {
        let models = scene
            .saved_models()
            .map(|(handle, model)| SavedModel {
                handle: (handle.index(), handle.generation()),
                translation: model.translation,
                rotation: model.rotation,
                scale: model.scale,
                asset: model.asset.clone(),
                name: model.name.clone(),
                materials: model
                    .materials
                    .iter()
                    .map(|m| SavedMaterial { name: m.name.clone(), metallic: m.metallic, roughness: m.roughness, slots: m.slots.iter().map(|s| SavedSlot { slot: s.slot.clone(), path: s.path.clone() }).collect() })
                    .collect(),
            })
            .collect();
        let solids = scene
            .solids()
            .enumerate()
            .map(|(index, solid)| {
                let handle = scene.solid_handle(index).map_or((0, 0), |h| (h.index(), h.generation()));
                SavedSolid { handle, position: [solid.position.x, solid.position.y, solid.position.z], yaw: scene.solid_yaw(index), size: solid.size, height: solid.height }
            })
            .collect();
        SavedObjects { models, solids }
    }

    /// The saved-object lines, in the order the parser reads them.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for m in &self.models {
            let [tx, ty, tz] = m.translation;
            let [rx, ry, rz, rw] = m.rotation;
            let [sx, sy, sz] = m.scale;
            out.push(format!("model {}:{} {tx} {ty} {tz} {rx} {ry} {rz} {rw} {sx} {sy} {sz} {} {}", m.handle.0, m.handle.1, m.asset, m.name));
            for material in &m.materials {
                out.push(format!("material {} {} {}", material.name, material.metallic, material.roughness));
                for slot in &material.slots {
                    out.push(match &slot.path {
                        Some(path) => format!("slot {} {path}", slot.slot),
                        None => format!("slot {}", slot.slot),
                    });
                }
            }
        }
        for s in &self.solids {
            let [x, y, z] = s.position;
            out.push(format!("solid {}:{} {x} {y} {z} {} {} {}", s.handle.0, s.handle.1, s.yaw, s.size, s.height));
        }
        out
    }

    /// Read one saved-object line: `key` is one of [`KEYS`], `rest` its words.
    ///
    /// # Errors
    /// The line is short, a number is not finite, or a `material` or `slot`
    /// has no `model` or `material` above it.
    pub fn push(&mut self, key: &str, rest: &[&str]) -> Result<(), String> {
        match key {
            "model" => {
                let [handle, numbers_and_names @ ..] = rest else { return Err("model is short".into()) };
                let values: [f32; 10] = numbers(numbers_and_names, "model")?;
                let asset = numbers_and_names.get(10).ok_or("model needs an asset path after its scale")?;
                self.models.push(SavedModel {
                    handle: parse_handle(handle)?,
                    translation: [values[0], values[1], values[2]],
                    rotation: [values[3], values[4], values[5], values[6]],
                    scale: [values[7], values[8], values[9]],
                    asset: (*asset).to_owned(),
                    name: numbers_and_names.get(11..).map_or_else(String::new, |w| w.join(" ")),
                    materials: Vec::new(),
                });
            }
            "material" => {
                let model = self.models.last_mut().ok_or("a material line needs a model line above it")?;
                let [name, rest @ ..] = rest else { return Err("material is short".into()) };
                let [metallic, roughness] = numbers(rest, "material")?;
                model.materials.push(SavedMaterial { name: (*name).to_owned(), metallic, roughness, slots: Vec::new() });
            }
            "slot" => {
                let material = self.models.last_mut().and_then(|m| m.materials.last_mut()).ok_or("a slot line needs a material line above it")?;
                let [slot, path @ ..] = rest else { return Err("slot is short".into()) };
                material.slots.push(SavedSlot { slot: (*slot).to_owned(), path: path.first().map(|p| (*p).to_owned()) });
            }
            "solid" => {
                let [handle, rest @ ..] = rest else { return Err("solid is short".into()) };
                let [x, y, z, yaw, size, height] = numbers(rest, "solid")?;
                self.solids.push(SavedSolid { handle: parse_handle(handle)?, position: [x, y, z], yaw, size, height });
            }
            other => return Err(format!("{other} is not a saved-object line")),
        }
        Ok(())
    }
}

/// `text` (a scene file, or nothing) with its saved-object lines and marker
/// replaced by `lines` at the end. Every other line stays as it was.
#[must_use]
pub fn merge_into(text: &str, lines: &[String]) -> String {
    let mut out: Vec<&str> = text
        .lines()
        .filter(|line| {
            let trimmed = line.trim();
            trimmed != MARKER && trimmed != "genos-scene 1" && !KEYS.contains(&trimmed.split_whitespace().next().unwrap_or(""))
        })
        .collect();
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    let mut merged = out.join("\n");
    if !lines.is_empty() {
        if !merged.is_empty() {
            merged.push_str("\n\n");
        }
        merged.push_str(MARKER);
        for line in lines {
            merged.push('\n');
            merged.push_str(line);
        }
    }
    merged.push('\n');
    merged
}
