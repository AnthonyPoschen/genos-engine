//! The commands that edit a mesh asset. Each `set_*` adds the named thing or
//! replaces it in place; each `remove_*` takes it out and says so if it is
//! not there. A command checks its own fields (names, finite numbers, known
//! words). Whether the references between parts, slots, bones and shapes hold
//! is the checks' to say, so an agent can build an asset in any order.

use std::collections::{BTreeMap, BTreeSet};

use genos_docstore::Editable;
use genos_json::{int, object, string, Value};
use genos_math::f32_from_f64;

use crate::check::{check, Known};
use crate::model::{
    AssemblyPart, Attach, Bone, Clip, DensityTag, Form, GeometryMode, Layer, Lod, Map, MeshAsset,
    Part, Shape, Slot,
};

impl Editable for MeshAsset {
    const KIND: &'static str = "mesh asset document";
    type Delta = ();

    fn run(&mut self, command: &Value) -> Result<(String, Value), String> {
        let name = command.get("command").and_then(Value::as_str).ok_or("a command needs command, its name")?;
        let reply = match name {
            "describe" => {
                only(command, &["command"])?;
                self.describe()
            }
            "read" => {
                only(command, &["command"])?;
                self.to_json()
            }
            "check" => {
                only(command, &["command", "known"])?;
                check(self, &known(command.get("known"))?).to_json()
            }
            "set_part" | "remove_part" | "set_lod" | "remove_lod" | "set_slot" | "remove_slot" => self.edit_content(name, command)?,
            "set_rig" | "clear_rig" | "set_clip" | "remove_clip" | "set_shape" | "remove_shape" => self.edit_motion(name, command)?,
            "set_geometry_mode" | "set_gi_proxy" | "clear_gi_proxy" | "set_assembly_part" | "remove_assembly_part" => self.edit_virtual(name, command)?,
            other => return Err(format!("{other} is not a mesh asset command")),
        };
        Ok((name.to_owned(), reply))
    }
}

impl MeshAsset {
    fn describe(&self) -> Value {
        let count = |n: usize| int(i64::try_from(n).unwrap_or(i64::MAX));
        let report = check(self, &Known::default());
        object([
            ("geometry_mode", string(self.geometry_mode.name())),
            ("parts", count(self.parts.len())),
            ("lods", count(self.lods.len())),
            ("slots", count(self.slots.len())),
            ("bones", count(self.rig.len())),
            ("clips", count(self.clips.len())),
            ("shapes", count(self.collision.len())),
            ("assembly", count(self.assembly.len())),
            ("findings", count(report.findings.len())),
        ])
    }

    /// Parts, levels of detail and material slots.
    fn edit_content(&mut self, name: &str, command: &Value) -> Result<Value, String> {
        match name {
            "set_part" => {
                only(command, &["command", "name", "mesh", "slot"])?;
                let part = Part { name: text(command, "name")?, mesh: text(command, "mesh")?, slot: text(command, "slot")? };
                upsert(&mut self.parts, part, |p| p.name.clone());
            }
            "remove_part" => {
                only(command, &["command", "name"])?;
                remove(&mut self.parts, &text(command, "name")?, |p| p.name.as_str(), "part")?;
            }
            "set_lod" => {
                only(command, &["command", "level", "keeps", "distance", "meshes"])?;
                let level = u32::try_from(command.get("level").and_then(Value::as_u64).ok_or("level is a whole number")?).map_err(|_| "level is too large")?;
                let lod = Lod { level, keeps: number(command, "keeps")?, distance: number(command, "distance")?, meshes: strings(command.get("meshes"))? };
                upsert(&mut self.lods, lod, |l| l.level);
            }
            "remove_lod" => {
                only(command, &["command", "level"])?;
                let level = command.get("level").and_then(Value::as_u64).ok_or("level is a whole number")?;
                let at = self.lods.iter().position(|l| u64::from(l.level) == level).ok_or_else(|| format!("there is no level {level}"))?;
                self.lods.remove(at);
            }
            "set_slot" => {
                only(command, &["command", "name", "material", "maps", "tints"])?;
                let material = match command.get("material") {
                    None | Some(Value::Null) => None,
                    Some(value) => Some(value.as_str().filter(|m| !m.is_empty()).ok_or("material is a name")?.to_owned()),
                };
                let mut maps = BTreeMap::new();
                for (kind, texture) in strings(command.get("maps"))? {
                    maps.insert(Map::parse(&kind)?, texture);
                }
                let tints = tints_of(command.get("tints"))?;
                upsert(&mut self.slots, Slot { name: text(command, "name")?, material, maps, tints }, |s| s.name.clone());
            }
            _ => {
                only(command, &["command", "name"])?;
                remove(&mut self.slots, &text(command, "name")?, |s| s.name.as_str(), "slot")?;
            }
        }
        Ok(self.describe())
    }

    /// The rig, clips and collision shapes.
    fn edit_motion(&mut self, name: &str, command: &Value) -> Result<Value, String> {
        match name {
            "set_rig" => {
                only(command, &["command", "bones"])?;
                let list = command.get("bones").and_then(Value::as_array).ok_or("bones is a list of {name, parent}")?;
                self.rig = list.iter().map(bone).collect::<Result<_, _>>()?;
            }
            "clear_rig" => {
                only(command, &["command"])?;
                self.rig.clear();
            }
            "set_clip" => {
                only(command, &["command", "name", "source", "duration", "bones"])?;
                let clip = Clip { name: text(command, "name")?, source: text(command, "source")?, duration: number(command, "duration")?, bones: words(command.get("bones"))? };
                upsert(&mut self.clips, clip, |c| c.name.clone());
            }
            "remove_clip" => {
                only(command, &["command", "name"])?;
                remove(&mut self.clips, &text(command, "name")?, |c| c.name.as_str(), "clip")?;
            }
            "set_shape" => {
                only(command, &["command", "name", "layer", "form", "bone", "offset", "senses"])?;
                upsert(&mut self.collision, shape(command)?, |s| s.name.clone());
            }
            _ => {
                only(command, &["command", "name"])?;
                remove(&mut self.collision, &text(command, "name")?, |s| s.name.as_str(), "shape")?;
            }
        }
        Ok(self.describe())
    }

    /// Geometry mode, GI proxy and Nanite Assembly parts.
    fn edit_virtual(&mut self, name: &str, command: &Value) -> Result<Value, String> {
        match name {
            "set_geometry_mode" => {
                only(command, &["command", "mode"])?;
                let raw = command.get("mode").and_then(Value::as_str).ok_or("mode is discrete or virtual")?;
                self.geometry_mode = GeometryMode::parse(raw)?;
            }
            "set_gi_proxy" => {
                only(command, &["command", "proxy"])?;
                self.gi_proxy = Some(text(command, "proxy")?);
            }
            "clear_gi_proxy" => {
                only(command, &["command"])?;
                self.gi_proxy = None;
            }
            "set_assembly_part" => {
                only(command, &["command", "name", "part", "position", "rotation", "scale", "bone", "density"])?;
                upsert(&mut self.assembly, assembly_part(command)?, |a| a.name.clone());
            }
            _ => {
                only(command, &["command", "name"])?;
                remove(&mut self.assembly, &text(command, "name")?, |a| a.name.as_str(), "assembly part")?;
            }
        }
        Ok(self.describe())
    }
}

fn assembly_part(command: &Value) -> Result<AssemblyPart, String> {
    let position = if command.get("position").is_some() { vec3(command.get("position"), "position")? } else { [0.0; 3] };
    let rotation = if command.get("rotation").is_some() { vec4(command.get("rotation"), "rotation")? } else { [0.0, 0.0, 0.0, 1.0] };
    let scale = if command.get("scale").is_some() { vec3(command.get("scale"), "scale")? } else { [1.0; 3] };
    let bone = match command.get("bone") {
        None | Some(Value::Null) => None,
        Some(b) => Some(b.as_str().filter(|b| !b.is_empty()).ok_or("bone is a bone name")?.to_owned()),
    };
    let density = match command.get("density") {
        None | Some(Value::Null) => DensityTag::Solid,
        Some(d) => DensityTag::parse(d.as_str().ok_or("density is solid, wood or leaf")?)?,
    };
    Ok(AssemblyPart { name: text(command, "name")?, part: text(command, "part")?, position, rotation, scale, bone, density })
}

fn bone(value: &Value) -> Result<Bone, String> {
    only(value, &["name", "parent"])?;
    let parent = match value.get("parent") {
        None | Some(Value::Null) => None,
        Some(p) => Some(p.as_str().filter(|p| !p.is_empty()).ok_or("parent is a bone name")?.to_owned()),
    };
    Ok(Bone { name: text(value, "name")?, parent })
}

fn shape(command: &Value) -> Result<Shape, String> {
    let form = command.get("form").ok_or("a shape needs form: {kind: box, sphere, capsule, hull or part, ...}")?;
    let attach = match command.get("bone") {
        None | Some(Value::Null) => Attach::Static,
        Some(b) => Attach::Bone(b.as_str().filter(|b| !b.is_empty()).ok_or("bone is a bone name")?.to_owned()),
    };
    Ok(Shape {
        name: text(command, "name")?,
        layer: Layer::parse(command.get("layer").and_then(Value::as_str).ok_or("a shape needs layer: physics, pick or trigger")?)?,
        form: form_of(form)?,
        attach,
        offset: if command.get("offset").is_some() { point(command.get("offset"))? } else { [0.0; 3] },
        senses: words(command.get("senses"))?,
    })
}

fn form_of(form: &Value) -> Result<Form, String> {
    let kind = form.get("kind").and_then(Value::as_str).ok_or("form needs kind")?;
    Ok(match kind {
        "box" => {
            only(form, &["kind", "half"])?;
            Form::Box { half: point(form.get("half"))? }
        }
        "sphere" => {
            only(form, &["kind", "radius"])?;
            Form::Sphere { radius: number(form, "radius")? }
        }
        "capsule" => {
            only(form, &["kind", "radius", "half_height"])?;
            Form::Capsule { radius: number(form, "radius")?, half_height: number(form, "half_height")? }
        }
        "hull" => {
            only(form, &["kind", "points"])?;
            let list = form.get("points").and_then(Value::as_array).ok_or("points is a list of [x, y, z]")?;
            Form::Hull { points: list.iter().map(|p| point(Some(p))).collect::<Result<_, _>>()? }
        }
        "part" => {
            only(form, &["kind", "part"])?;
            Form::Part { part: text(form, "part")? }
        }
        other => return Err(format!("{other} is not a shape form; use box, sphere, capsule, hull or part")),
    })
}

fn known(value: Option<&Value>) -> Result<Known, String> {
    let Some(value) = value else { return Ok(Known::default()) };
    only(value, &["meshes", "materials", "textures", "clips"])?;
    let set = |key: &str| -> Result<Option<BTreeSet<String>>, String> {
        value.get(key).map(|v| words(Some(v)).map(|w| w.into_iter().collect())).transpose()
    };
    Ok(Known { meshes: set("meshes")?, materials: set("materials")?, textures: set("textures")?, clips: set("clips")? })
}

/// Replace the item with the same key in place, or add it at the end.
fn upsert<T, K: PartialEq>(items: &mut Vec<T>, item: T, key: impl Fn(&T) -> K) {
    let wanted = key(&item);
    match items.iter().position(|existing| key(existing) == wanted) {
        Some(at) => items[at] = item,
        None => items.push(item),
    }
}

fn remove<T>(items: &mut Vec<T>, name: &str, key: impl Fn(&T) -> &str, what: &str) -> Result<(), String> {
    let at = items.iter().position(|item| key(item) == name).ok_or_else(|| format!("there is no {what} named {name}"))?;
    items.remove(at);
    Ok(())
}

fn only(value: &Value, known: &[&str]) -> Result<(), String> {
    if let Value::Object(pairs) = value {
        if let Some((key, _)) = pairs.iter().find(|(key, _)| !known.contains(&key.as_str())) {
            return Err(format!("no field {key}; it takes {}", known.join(", ")));
        }
    }
    Ok(())
}

fn text(value: &Value, key: &str) -> Result<String, String> {
    value.get(key).and_then(Value::as_str).filter(|t| !t.is_empty()).map(str::to_owned).ok_or_else(|| format!("{key} is a name"))
}

fn number(value: &Value, key: &str) -> Result<f64, String> {
    value.get(key).and_then(Value::as_f64).filter(|n| n.is_finite()).ok_or_else(|| format!("{key} is a number"))
}

fn point(value: Option<&Value>) -> Result<[f64; 3], String> {
    let list = value.and_then(Value::as_array).ok_or("a point is [x, y, z]")?;
    match list.iter().map(|c| c.as_f64().filter(|n| n.is_finite())).collect::<Vec<_>>()[..] {
        [Some(x), Some(y), Some(z)] => Ok([x, y, z]),
        _ => Err("a point is [x, y, z]".into()),
    }
}

fn vec3(value: Option<&Value>, label: &str) -> Result<[f32; 3], String> {
    let list = value.and_then(Value::as_array).ok_or_else(|| format!("{label} is [x, y, z]"))?;
    let vals: Vec<Option<f32>> = list.iter().map(|c| c.as_f64().map(f32_from_f64).filter(|n| n.is_finite())).collect();
    match vals[..] {
        [Some(x), Some(y), Some(z)] => Ok([x, y, z]),
        _ => Err(format!("{label} is [x, y, z]")),
    }
}

fn vec4(value: Option<&Value>, label: &str) -> Result<[f32; 4], String> {
    let list = value.and_then(Value::as_array).ok_or_else(|| format!("{label} is [x, y, z, w]"))?;
    let vals: Vec<Option<f32>> = list.iter().map(|c| c.as_f64().map(f32_from_f64).filter(|n| n.is_finite())).collect();
    match vals[..] {
        [Some(x), Some(y), Some(z), Some(w)] => Ok([x, y, z, w]),
        _ => Err(format!("{label} is [x, y, z, w]")),
    }
}

fn words(value: Option<&Value>) -> Result<Vec<String>, String> {
    let Some(value) = value else { return Ok(Vec::new()) };
    let list = value.as_array().ok_or("expected a list of names")?;
    list.iter().map(|w| w.as_str().filter(|w| !w.is_empty()).map(str::to_owned).ok_or_else(|| "expected a list of names".to_string())).collect()
}

fn strings(value: Option<&Value>) -> Result<BTreeMap<String, String>, String> {
    match value {
        None | Some(Value::Null) => Ok(BTreeMap::new()),
        Some(Value::Object(pairs)) => pairs.iter().map(|(k, v)| v.as_str().filter(|s| !s.is_empty()).map(|s| (k.clone(), s.to_owned())).ok_or_else(|| format!("{k} is a name"))).collect(),
        Some(Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_)) => Err("expected an object of names".into()),
    }
}

/// A slot's `tints`: up to four colours `[r, g, b]`, each 0 to 1.
fn tints_of(value: Option<&Value>) -> Result<Vec<[f64; 3]>, String> {
    let list = match value {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(v) => v.as_array().ok_or("tints is a list of colours [r, g, b]")?,
    };
    if list.len() > crate::MAX_TINTS {
        return Err(format!("tints holds at most {} colours, one per tint_mask channel; it has {}", crate::MAX_TINTS, list.len()));
    }
    list.iter()
        .enumerate()
        .map(|(i, c)| {
            let rgb = c.as_array().filter(|c| c.len() == 3).ok_or_else(|| format!("tints[{i}] is [r, g, b]"))?;
            let mut out = [0.0; 3];
            for (slot, v) in out.iter_mut().zip(rgb) {
                *slot = v.as_f64().filter(|x| (0.0..=1.0).contains(x)).ok_or_else(|| format!("tints[{i}] channels are 0 to 1"))?;
            }
            Ok(out)
        })
        .collect()
}
