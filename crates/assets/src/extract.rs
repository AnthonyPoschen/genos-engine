//! What each asset kind refers to: one function per kind (ADR 0047).
//!
//! The index, the checks, the MCP commands, the CLI and the editor all read
//! these functions. A kind with no references (a texture, a sound, a folder
//! asset) returns none.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use genos_json::Value;

use crate::anim::{self, Action, ClipSet, Skeleton};
use crate::key::{self, Key};
use crate::reference::{AssetRef, Edge};
use crate::{holds_own_key, slash, Asset, Kind};

/// A mesh document's facts the action resolver and the checks need.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshFacts {
    pub skeleton: Option<AssetRef>,
    pub clip_sets: Vec<AssetRef>,
    pub actions: Vec<Action>,
    pub bones: Vec<String>,
    pub clips: Vec<String>,
    pub slots: Vec<SlotFacts>,
    /// The part names: the regions a slot option can hide.
    pub parts: Vec<String>,
    /// The corrective shapes driven by slot options.
    pub slot_shapes: Vec<String>,
    /// Each surface socket's anchor that names no vertex or face of the
    /// mesh, or gives a face the wrong count of weights: where, and why.
    pub bad_anchors: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlotFacts {
    pub name: String,
    pub order: u64,
    pub optional: bool,
    pub default: Option<String>,
    pub options: Vec<OptionFacts>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OptionFacts {
    pub name: String,
    pub clip_sets: Vec<AssetRef>,
    /// The regions (parts) the option hides.
    pub hides: Vec<String>,
    /// The slot shapes the option drives, with their weights.
    pub shapes: Vec<(String, f64)>,
}

/// The parsed document, for the kinds the checks look inside.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Facts {
    #[default]
    None,
    Mesh(MeshFacts),
    Skeleton(Skeleton),
    ClipSet(ClipSet),
    Weapon(WeaponFacts),
    Manifest(crate::manifest::Manifest),
}

/// A weapon document's mesh and the bones its rig adds to that mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponFacts {
    pub mesh: AssetRef,
    pub bones: Vec<String>,
}

/// What one asset holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extracted {
    /// The key the document holds itself; the registry holds the rest.
    pub key: Option<Key>,
    pub edges: Vec<Edge>,
    pub facts: Facts,
    /// Why the asset or its key could not be read.
    pub errors: Vec<String>,
    /// The file is a Git LFS pointer: the bytes were not pulled, so its
    /// references are not read.
    pub pointer: bool,
}


/// Read `asset`'s key and references. `known` is every listed asset path.
pub fn extract(root: &Path, asset: &Asset, known: &BTreeSet<String>) -> Extracted {
    let file = root.join(&asset.path);
    let mut out = Extracted::default();
    if holds_own_key(asset.kind, &file) {
        match key::head_text(&file).and_then(|head| key::json_head_key(&head)) {
            Ok(found) => out.key = found,
            Err(err) => out.errors.push(format!("key: {err}")),
        }
    }
    if file.is_file() && key::head_text(&file).is_ok_and(|head| head.starts_with(crate::registry::LFS_POINTER)) {
        out.pointer = true;
        return out;
    }
    let result = match asset.kind {
        Kind::Mesh if file.is_file() && !crate::is_binary_mesh(&file) => json(&file).and_then(|v| mesh(&v, &mut out)),
        Kind::Skeleton => json(&file).and_then(|v| Skeleton::from_json(&v)).map(|s| out.facts = Facts::Skeleton(s)),
        Kind::ClipSet => json(&file).and_then(|v| ClipSet::from_json(&v)).map(|c| {
            out.edges = c.edges();
            out.facts = Facts::ClipSet(c);
        }),
        Kind::Animator => json(&file).map(|v| {
            if let Some(Ok(skeleton)) = v.get("skeleton").filter(|s| !s.is_null()).map(AssetRef::from_json) {
                out.edges.push(Edge::new("skeleton", skeleton).expecting(&[Kind::Skeleton]));
            }
        }),
        Kind::Scene => text(&file).map(|t| out.edges = scene(&t, &asset.path, root, known)),
        Kind::Script => text(&file).map(|t| out.edges = script(&t, &asset.path, known)),
        Kind::Material => text(&file).map(|t| out.edges = material(&t, &asset.path)),
        Kind::MaterialRecipe => text(&file).and_then(|t| crate::recipe::Recipe::parse(&t)).map(|_| ()),
        Kind::Weapon => json(&file).and_then(|v| weapon(&v, &mut out)),
        Kind::Manifest => json(&file).and_then(|v| crate::manifest::Manifest::from_json(&v)).map(|m| {
            for (i, item) in m.items.iter().enumerate() {
                for (j, f) in item.files.iter().enumerate() {
                    let field = if m.library.is_some() { format!("items[{i}].files[{j}]") } else { format!("files[{j}]") };
                    out.edges.push(Edge::new(field, f.clone()));
                }
            }
            out.facts = Facts::Manifest(m);
        }),
        Kind::Model if is_ext(&asset.path, "gltf") => json(&file).map(|v| out.edges = gltf(&v, &asset.path)),
        Kind::Model | Kind::Mesh | Kind::Texture | Kind::Source | Kind::Sound | Kind::Terrain => Ok(()),
    };
    if let Err(err) = result {
        out.errors.push(err);
    }
    out
}

fn is_ext(path: &str, ext: &str) -> bool {
    Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

fn text(file: &Path) -> Result<String, String> {
    std::fs::read_to_string(file).map_err(|err| format!("{}: {err}", file.display()))
}

fn json(file: &Path) -> Result<Value, String> {
    genos_json::parse(&text(file)?)
}

/// A weapon document's reference: the mesh document its rig drives.
fn weapon(doc: &Value, out: &mut Extracted) -> Result<(), String> {
    if doc.get("format").and_then(Value::as_str) != Some("genos-weapon") {
        return Err("a weapon document has format genos-weapon".into());
    }
    let mesh = doc.get("mesh").ok_or("a weapon document names its mesh")?;
    let target = AssetRef::from_json(mesh).map_err(|e| format!("mesh: {e}"))?;
    out.edges.push(Edge::new("mesh", target.clone()).expecting(&[Kind::Mesh]));
    let bones = doc
        .get("roles")
        .and_then(Value::as_array)
        .map_or(&[][..], |l| l)
        .iter()
        .filter_map(|r| r.get("bone").or_else(|| r.get("role")).and_then(Value::as_str).map(str::to_owned))
        .collect();
    out.facts = Facts::Weapon(WeaponFacts { mesh: target, bones });
    Ok(())
}

/// A mesh document's references: the skeleton, the clip sets, the own
/// actions' skin clips, the texture, and the slot options' meshes, materials
/// and clip sets.
fn mesh(doc: &Value, out: &mut Extracted) -> Result<(), String> {
    let mut facts = MeshFacts {
        skeleton: doc.get("skeleton").filter(|v| !v.is_null()).map(AssetRef::from_json).transpose().map_err(|e| format!("skeleton: {e}"))?,
        clip_sets: anim::refs_from(doc.get("clip_sets"), "clip_sets")?,
        actions: anim::actions_from(doc.get("actions"))?,
        ..MeshFacts::default()
    };
    if let Some(skeleton) = &facts.skeleton {
        out.edges.push(Edge::new("skeleton", skeleton.clone()).expecting(&[Kind::Skeleton]));
    }
    if let Some(anim) = doc.get("anim").filter(|v| !v.is_null()) {
        match AssetRef::from_json(anim) {
            Ok(target) => out.edges.push(Edge::new("anim", target).expecting(&[Kind::Animator])),
            Err(err) => out.errors.push(format!("anim: {err}")),
        }
    }
    for (i, set) in facts.clip_sets.iter().enumerate() {
        out.edges.push(Edge::new(format!("clip_sets[{i}]"), set.clone()).expecting(&[Kind::ClipSet]));
    }
    for action in &facts.actions {
        out.edges.extend(action.edges());
    }
    let body = doc.get("mesh").ok_or("a mesh document has a mesh")?;
    if let Some(texture) = body.get("texture").filter(|v| !v.is_null()) {
        // One bad reference is its own finding; the document's other references still count.
        match AssetRef::from_json(texture) {
            Ok(target) => out.edges.push(Edge::new("texture", target).expecting(&[Kind::Texture])),
            Err(err) => out.errors.push(format!("texture: {err}")),
        }
    }
    let names = |key: &str| -> Vec<String> { body.get(key).and_then(Value::as_array).map_or(&[][..], |l| l).iter().filter_map(|b| b.get("name").and_then(Value::as_str).map(str::to_owned)).collect() };
    for part in body.get("parts").and_then(Value::as_array).map_or(&[][..], |l| l) {
        let Some(value) = part.get("material").filter(|v| !v.is_null()) else {
            continue;
        };
        let name = part.get("name").and_then(Value::as_str).unwrap_or_default();
        match crate::recipe::MaterialRef::from_json(value) {
            Ok(crate::recipe::MaterialRef::Recipe(target)) => out.edges.push(Edge::new(format!("parts[{name}].material"), target).expecting(&[Kind::MaterialRecipe])),
            Ok(crate::recipe::MaterialRef::Name(_)) => {}
            Err(err) => out.errors.push(format!("parts[{name}].material: {err}")),
        }
    }
    facts.bones = names("bones");
    facts.clips = names("clips");
    facts.parts = names("parts");
    facts.slot_shapes = body
        .get("correctives")
        .and_then(Value::as_array)
        .map_or(&[][..], |l| l)
        .iter()
        .filter(|c| c.get("driver").and_then(Value::as_str) == Some("slots"))
        .filter_map(|c| c.get("name").and_then(Value::as_str).map(str::to_owned))
        .collect();
    for slot in body.get("slots").and_then(Value::as_array).map_or(&[][..], |l| l) {
        let parsed = slot_facts(slot, &mut out.edges)?;
        facts.slots.push(parsed);
    }
    facts.bad_anchors = bad_anchors(doc, body);
    out.facts = Facts::Mesh(facts);
    Ok(())
}

/// The surface sockets of the document and of its slot options (and their
/// `none`) whose anchor does not fit the mesh. Reads the ids only when a
/// socket has a surface anchor.
fn bad_anchors(doc: &Value, body: &Value) -> Vec<(String, String)> {
    let list = |v: Option<&Value>| v.and_then(Value::as_array).map_or(&[][..], |l| l).to_vec();
    let mut sockets: Vec<(String, Value)> = list(doc.get("sockets")).into_iter().map(|s| ("sockets".to_owned(), s)).collect();
    for slot in list(body.get("slots")) {
        let slot_name = slot.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
        for option in list(slot.get("options")) {
            let option_name = option.get("name").and_then(Value::as_str).unwrap_or_default();
            sockets.extend(list(option.get("sockets")).into_iter().map(|s| (format!("slots[{slot_name}].options[{option_name}].sockets"), s)));
        }
        if let Some(none) = slot.get("none") {
            sockets.extend(list(none.get("sockets")).into_iter().map(|s| (format!("slots[{slot_name}].none.sockets"), s)));
        }
    }
    sockets.retain(|(_, s)| s.get("surface").is_some_and(|v| !v.is_null()));
    if sockets.is_empty() {
        return Vec::new();
    }
    let ids = |key: &str| -> BTreeMap<u64, usize> {
        list(body.get(key)).iter().filter_map(|e| {
            let e = e.as_array()?;
            let id = e.first()?.as_u64()?;
            let corners = e.get(1).and_then(Value::as_array).map_or(0, <[Value]>::len);
            Some((id, corners))
        }).collect()
    };
    let (vertices, faces) = (ids("vertices"), ids("faces"));
    let mut out = Vec::new();
    for (at, socket) in sockets {
        let name = socket.get("name").and_then(Value::as_str).unwrap_or_default();
        let Some(surface) = socket.get("surface") else { continue };
        let problem = match (surface.get("vertex").and_then(Value::as_u64), surface.get("face").and_then(Value::as_u64)) {
            (Some(v), None) => (!vertices.contains_key(&v)).then(|| format!("socket {name} is anchored to vertex {v}, which the mesh has not got")),
            (None, Some(f)) => {
                let weights = surface.get("bary").and_then(Value::as_array).map_or(0, <[Value]>::len);
                match faces.get(&f) {
                    None => Some(format!("socket {name} is anchored to face {f}, which the mesh has not got")),
                    Some(n) if *n != weights => Some(format!("socket {name}: face {f} has {n} corners and bary has {weights} weights")),
                    Some(_) => None,
                }
            }
            _ => Some(format!("socket {name}: a surface anchor names a vertex or a face")),
        };
        out.extend(problem.map(|p| (format!("{at}[{name}].surface"), p)));
    }
    out
}

/// One slot: the new `options` form, or the old `alternatives` and `active`.
fn slot_facts(slot: &Value, edges: &mut Vec<Edge>) -> Result<SlotFacts, String> {
    let name = slot.get("name").and_then(Value::as_str).ok_or("a slot needs a name")?.to_owned();
    let mut facts = SlotFacts {
        order: slot.get("order").and_then(Value::as_u64).unwrap_or(0),
        optional: slot.get("optional").and_then(Value::as_bool).unwrap_or(false),
        default: slot.get("default").or_else(|| slot.get("active")).and_then(Value::as_str).map(str::to_owned),
        name,
        options: Vec::new(),
    };
    if let Some(options) = slot.get("options").and_then(Value::as_array) {
        for option in options {
            let option_name = option.get("name").and_then(Value::as_str).ok_or_else(|| format!("slot {}: an option needs a name", facts.name))?.to_owned();
            let at = format!("slots[{}].options[{option_name}]", facts.name);
            for (field, kinds) in [("mesh", &[Kind::Mesh, Kind::Model][..]), ("material", &[Kind::Material][..])] {
                if let Some(target) = option.get(field).filter(|v| !v.is_null()) {
                    edges.push(Edge::new(format!("{at}.{field}"), AssetRef::from_json(target).map_err(|e| format!("{at}.{field}: {e}"))?).expecting(kinds));
                }
            }
            let clip_sets = anim::refs_from(option.get("clip_sets"), &format!("{at}.clip_sets"))?;
            for (i, set) in clip_sets.iter().enumerate() {
                edges.push(Edge::new(format!("{at}.clip_sets[{i}]"), set.clone()).expecting(&[Kind::ClipSet]));
            }
            let hides = option.get("hides").and_then(Value::as_array).map_or(&[][..], |l| l).iter().filter_map(Value::as_str).map(str::to_owned).collect();
            let shapes = match option.get("shapes") {
                Some(Value::Object(pairs)) => pairs.iter().map(|(k, w)| (k.clone(), w.as_f64().unwrap_or(0.0))).collect(),
                _ => Vec::new(),
            };
            facts.options.push(OptionFacts { name: option_name, clip_sets, hides, shapes });
        }
        // What the slot does with nothing on is checked as an option named none.
        if let Some(none) = slot.get("none").filter(|v| !v.is_null()) {
            let hides = none.get("hides").and_then(Value::as_array).map_or(&[][..], |l| l).iter().filter_map(Value::as_str).map(str::to_owned).collect();
            let shapes = match none.get("shapes") {
                Some(Value::Object(pairs)) => pairs.iter().map(|(k, w)| (k.clone(), w.as_f64().unwrap_or(0.0))).collect(),
                _ => Vec::new(),
            };
            facts.options.push(OptionFacts { name: "none".to_owned(), clip_sets: Vec::new(), hides, shapes });
        }
    } else {
        for part in slot.get("alternatives").and_then(Value::as_array).map_or(&[][..], |l| l).iter().filter_map(Value::as_str) {
            facts.options.push(OptionFacts { name: part.to_owned(), ..OptionFacts::default() });
        }
    }
    Ok(facts)
}

/// Whether a scene token is meant as a path: it is listed, or it has `/` and
/// the extension of an asset.
fn looks_like_path(token: &str, root: &Path, known: &BTreeSet<String>) -> bool {
    if known.contains(token) {
        return true;
    }
    if !token.contains('/') || token.contains("://") || token.starts_with('/') {
        return false;
    }
    let listed = Path::new(token).extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(e.to_ascii_lowercase().as_str(), "gltf" | "glb" | "obj" | "gcook" | "gskin" | "png" | "jpg" | "jpeg" | "gtex" | "material" | "json" | "wav" | "ogg" | "scene" | "rhai")
    });
    listed || root.join(token).exists()
}

/// Terrain paths start at the scene's folder and can include spaces.
/// Other scene fields name individual paths from the project root.
fn scene(text: &str, path: &str, root: &Path, known: &BTreeSet<String>) -> Vec<Edge> {
    let dir = Path::new(path).parent().unwrap_or_else(|| Path::new(""));
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let mut words = line.split_whitespace();
        let Some(word) = words.next() else { continue };
        if word.starts_with('#') {
            continue;
        }
        if word == "terrain-vehicle" {
            if let Some(start) = line.find('{') {
                if let Ok(vehicle) = genos_json::parse(&line[start..]) {
                    for part in ["body", "wheel"] {
                        if let Some(name) = vehicle.get(part).and_then(Value::as_str) {
                            let target = AssetRef::path(slash(&dir.join(name)));
                            out.push(Edge::new(format!("line {} {word} {part}", n + 1), target).expecting(&[Kind::Model]));
                        }
                    }
                }
            }
            continue;
        }
        let terrain = match word {
            "terrain" | "terrain-inset" | "terrain-grass" => Some((0, Kind::Terrain)),
            "terrain-level" => Some((3, Kind::Terrain)),
            "terrain-detail" => Some((0, Kind::Texture)),
            "terrain-model" => Some((0, Kind::Model)),
            _ => None,
        };
        if let Some((skip, kind)) = terrain {
            let name = words.skip(skip)
                .take_while(|part| word != "terrain-detail" || !part.starts_with("span-mm="))
                .collect::<Vec<_>>().join(" ");
            if !name.is_empty() {
                let target = AssetRef::path(slash(&dir.join(name)));
                out.push(Edge::new(format!("line {} {word}", n + 1), target).expecting(&[kind]));
            }
            continue;
        }
        for token in words {
            if looks_like_path(token, root, known) {
                out.push(Edge::new(format!("line {} {word}", n + 1), AssetRef::path(token)));
            }
        }
    }
    out
}

/// A script's weak references: string literals that name a listed asset, from
/// the project root or from the script's folder.
fn script(text: &str, path: &str, known: &BTreeSet<String>) -> Vec<Edge> {
    let dir = Path::new(path).parent().unwrap_or_else(|| Path::new(""));
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let code = line.split("//").next().unwrap_or("");
        for (i, literal) in code.split('"').enumerate() {
            if i % 2 == 0 || literal.is_empty() {
                continue;
            }
            let found = if known.contains(literal) { Some(literal.to_owned()) } else { Some(slash(&dir.join(literal))).filter(|p| known.contains(p)) };
            if let Some(target) = found {
                let mut edge = Edge::new(format!("line {} string", n + 1), AssetRef::path(target));
                edge.weak = true;
                out.push(edge);
            }
        }
    }
    out
}

/// A text material's `texture` line, from the material's folder.
fn material(text: &str, path: &str) -> Vec<Edge> {
    let dir = Path::new(path).parent().unwrap_or_else(|| Path::new(""));
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            (words.next() == Some("texture")).then(|| words.next()).flatten()
        })
        .map(|name| Edge::new("texture", AssetRef::path(slash(&dir.join(name)))).expecting(&[Kind::Texture]))
        .collect()
}

/// A glTF's images and buffers by uri, from the model's folder.
fn gltf(doc: &Value, path: &str) -> Vec<Edge> {
    let dir = Path::new(path).parent().unwrap_or_else(|| Path::new(""));
    let mut out = Vec::new();
    for (list, kinds) in [("images", &[Kind::Texture][..]), ("buffers", &[][..])] {
        for (i, item) in doc.get(list).and_then(Value::as_array).map_or(&[][..], |l| l).iter().enumerate() {
            if let Some(uri) = item.get("uri").and_then(Value::as_str).filter(|u| !u.starts_with("data:")) {
                out.push(Edge::new(format!("{list}[{i}].uri"), AssetRef::path(slash(&dir.join(uri)))).expecting(kinds));
            }
        }
    }
    out
}
