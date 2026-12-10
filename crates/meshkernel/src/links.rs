//! What a mesh document refers to (ADR 0047): its asset key, its skeleton,
//! the clip sets it opts in to, its own actions, and its texture's key.
//! The slot options' references live on the slots.

use genos_assets::anim::{self, Action};
use genos_assets::{AssetRef, Index, Key, Resolution};
use genos_json::{array, string, Value};

use crate::Mesh;

/// A named frame (animation plan stage 5): `position` and `rotation` (Euler
/// degrees, `Rz · Ry · Rx` as clip keys turn) in the rest pose. On a bone it
/// moves with the bone; with no bone it stays in the document's frame, as on
/// a weapon with no rig. `weapon` on a character is where a weapon's `grip_r`
/// goes, turned so the weapon's axes take the socket's; a weapon's
/// `foregrip_l` is where off-hand IK puts the left wrist.
#[derive(Clone, Debug, PartialEq)]
pub struct Socket {
    pub name: String,
    pub bone: Option<String>,
    pub position: [f64; 3],
    pub rotation: [f64; 3],
}

impl Socket {
    /// The saved form: `bone` and `rotation` only when they are set.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let numbers = |v: [f64; 3]| array(v.iter().map(|c| genos_json::float(*c)).collect());
        let mut pairs = vec![("name".to_owned(), string(self.name.clone()))];
        if let Some(bone) = &self.bone {
            pairs.push(("bone".to_owned(), string(bone.clone())));
        }
        pairs.push(("position".to_owned(), numbers(self.position)));
        if self.rotation.iter().any(|c| c.abs() > 0.0) {
            pairs.push(("rotation".to_owned(), numbers(self.rotation)));
        }
        Value::Object(pairs)
    }
}

/// The document's references, saved beside the mesh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Links {
    /// The document's own key. The save command gives it one when it has none.
    pub key: Option<Key>,
    pub skeleton: Option<AssetRef>,
    /// The `.anim` document that plays the character.
    pub anim: Option<AssetRef>,
    pub clip_sets: Vec<AssetRef>,
    /// The document's own actions: variants of its clips, or of skin clip documents.
    pub actions: Vec<Action>,
    /// The key of the image `Mesh::texture` names.
    pub texture_key: Option<Key>,
    pub sockets: Vec<Socket>,
}

impl Links {
    /// The top-level fields: `key`, `skeleton`, `clip_sets`, `actions`.
    #[must_use]
    pub fn fields(&self) -> Vec<(String, Value)> {
        vec![
            ("key".into(), self.key.as_ref().map_or(Value::Null, |k| string(k.as_str()))),
            ("skeleton".into(), self.skeleton.as_ref().map_or(Value::Null, AssetRef::to_json)),
            ("anim".into(), self.anim.as_ref().map_or(Value::Null, AssetRef::to_json)),
            ("clip_sets".into(), array(self.clip_sets.iter().map(AssetRef::to_json).collect())),
            ("actions".into(), array(self.actions.iter().map(Action::to_json).collect())),
            (
                "sockets".into(),
                array(self.sockets.iter().map(Socket::to_json).collect()),
            ),
        ]
    }

    /// Read the top-level fields. A document saved before references has none.
    ///
    /// # Errors
    /// A field is wrong.
    pub fn from_document(root: &Value) -> Result<Links, String> {
        Ok(Links {
            key: root.get("key").and_then(Value::as_str).map(Key::parse).transpose()?,
            skeleton: root.get("skeleton").filter(|v| !v.is_null()).map(AssetRef::from_json).transpose().map_err(|e| format!("skeleton: {e}"))?,
            anim: root.get("anim").filter(|v| !v.is_null()).map(AssetRef::from_json).transpose().map_err(|e| format!("anim: {e}"))?,
            clip_sets: anim::refs_from(root.get("clip_sets"), "clip_sets")?,
            actions: anim::actions_from(root.get("actions"))?,
            texture_key: None,
            sockets: sockets_from(root.get("sockets"))?,
        })
    }
}

impl Mesh {
    /// The texture as saved: a reference with its key, or a plain path.
    #[must_use]
    pub fn texture_value(&self) -> Value {
        match (&self.texture, &self.links.texture_key) {
            (None, _) => Value::Null,
            (Some(path), None) => string(path.clone()),
            (Some(path), Some(key)) => AssetRef::new(path.clone(), Some(key.clone())).to_json(),
        }
    }

    /// The key a save to `file` writes when the document holds none: the key
    /// the JSON file there already holds, or the one the project registry (in
    /// the working directory) has for that path, or a new one. `None` when the
    /// document has its own key. The document does not change, so a save is
    /// not an undo step; a save to a new file gets a new key.
    ///
    /// # Errors
    /// The random source cannot be read.
    pub fn key_for_save(&self, file: &std::path::Path) -> Result<Option<Key>, String> {
        if self.links.key.is_some() {
            return Ok(None);
        }
        let held = genos_assets::key::head_text(file).ok().and_then(|head| genos_assets::key::json_head_key(&head).ok().flatten());
        let registered = || {
            let path = file.to_str()?.trim_start_matches("./");
            genos_assets::Registry::load(std::path::Path::new(".")).ok()?.by_path(path).map(|e| e.key.clone())
        };
        match held.or_else(registered) {
            Some(key) => Ok(Some(key)),
            None => Key::mint().map(Some),
        }
    }

    /// Every reference the document holds, to read or rewrite in place.
    pub fn refs_mut(&mut self) -> Vec<&mut AssetRef> {
        let mut out: Vec<&mut AssetRef> = Vec::new();
        out.extend(self.links.skeleton.iter_mut());
        out.extend(self.links.anim.iter_mut());
        out.extend(self.links.clip_sets.iter_mut());
        for action in &mut self.links.actions {
            for variant in &mut action.variants {
                if let anim::ClipSource::External { from, .. } = &mut variant.clip {
                    out.push(from);
                }
            }
        }
        for slot in self.slots.values_mut() {
            out.extend(slot.refs_mut());
        }
        for part in self.parts.values_mut() {
            if let Some(genos_assets::recipe::MaterialRef::Recipe(r)) = &mut part.material {
                out.push(r);
            }
        }
        out
    }

    /// Follow each reference whose path finds no file through its key, in
    /// the project at `root`, and write the path the key found. The texture
    /// moves with its key too. Returns `old -> new` per change. Indexes the
    /// project only when a path is missing.
    pub fn repair_refs(&mut self, root: &std::path::Path) -> Vec<String> {
        let texture = self.texture.clone().map(|path| AssetRef::new(path, self.links.texture_key.clone()));
        let gone = |r: &AssetRef| r.key.is_some() && !root.join(&r.path).exists();
        if !self.refs_mut().into_iter().any(|r| gone(r)) && !texture.as_ref().is_some_and(gone) {
            return Vec::new();
        }
        let index = Index::build(root);
        let mut changes = Vec::new();
        let mut follow = |r: &mut AssetRef| {
            if let (Some(to), Resolution::Moved) = index.resolve(r) {
                changes.push(format!("{} -> {to}", r.path));
                r.path = to;
            }
        };
        for r in self.refs_mut() {
            follow(r);
        }
        if let Some(mut t) = texture {
            follow(&mut t);
            self.texture = Some(t.path);
        }
        changes
    }
}

fn only(command: &Value, known: &[&str]) -> Result<(), String> {
    if let Value::Object(pairs) = command {
        if let Some((key, _)) = pairs.iter().find(|(k, _)| !known.contains(&k.as_str())) {
            return Err(format!("this command has no field {key}; it takes {}", known[1..].join(", ")));
        }
    }
    Ok(())
}

/// The document's references as a reply.
fn reply(mesh: &Mesh) -> Value {
    let mut pairs = mesh.links.fields();
    pairs.push(("texture".into(), mesh.texture_value()));
    Value::Object(pairs)
}

/// `links`, `set_skeleton`, `set_clip_sets`, `set_action` and `remove_action`.
///
/// # Errors
/// A field is wrong, an own variant names a clip the document does not have,
/// or `remove_action` names no action.
pub(crate) fn command(mesh: &mut Mesh, command: &Value) -> Result<Value, String> {
    match command.get("command").and_then(Value::as_str).unwrap_or_default() {
        "set_skeleton" => {
            only(command, &["command", "skeleton"])?;
            mesh.links.skeleton = command.get("skeleton").filter(|v| !v.is_null()).map(AssetRef::from_json).transpose()?;
        }
        "set_anim" => {
            only(command, &["command", "anim"])?;
            mesh.links.anim = command.get("anim").filter(|v| !v.is_null()).map(AssetRef::from_json).transpose()?;
        }
        "set_clip_sets" => {
            only(command, &["command", "clip_sets"])?;
            mesh.links.clip_sets = anim::refs_from(Some(command.get("clip_sets").ok_or("set_clip_sets needs clip_sets: a list of references")?), "clip_sets")?;
        }
        "set_action" => {
            only(command, &["command", "name", "mode", "variants"])?;
            let mut fields = command.clone();
            if let Value::Object(pairs) = &mut fields {
                pairs.retain(|(k, _)| k != "command");
            }
            let action = Action::from_json(&fields)?;
            for variant in &action.variants {
                if let anim::ClipSource::Local(clip) = &variant.clip {
                    if !mesh.clips().iter().any(|c| &c.name == clip) {
                        return Err(format!("variant {}: this document has no clip named {clip}", variant.name));
                    }
                }
            }
            match mesh.links.actions.iter_mut().find(|a| a.name == action.name) {
                Some(old) => *old = action,
                None => mesh.links.actions.push(action),
            }
        }
        "set_socket" => {
            only(command, &["command", "name", "bone", "position", "rotation"])?;
            let mut fields = command.clone();
            if let Value::Object(pairs) = &mut fields {
                pairs.retain(|(k, _)| k != "command");
            }
            let socket = sockets_from(Some(&array(vec![fields])))?.remove(0);
            if let Some(bone) = socket.bone.as_ref().filter(|bone| !mesh.model.bones.iter().any(|b| &b.name == *bone)) {
                return Err(format!("no bone named {bone}; leave bone out for a socket in the document's frame"));
            }
            mesh.links.sockets.retain(|s| s.name != socket.name);
            mesh.links.sockets.push(socket);
        }
        "remove_socket" => {
            only(command, &["command", "name"])?;
            let name = command.get("name").and_then(Value::as_str).ok_or("remove_socket needs name")?;
            let before = mesh.links.sockets.len();
            mesh.links.sockets.retain(|s| s.name != name);
            if mesh.links.sockets.len() == before {
                return Err(format!("no socket named {name}"));
            }
        }
        "remove_action" => {
            only(command, &["command", "name"])?;
            let name = command.get("name").and_then(Value::as_str).ok_or("remove_action needs name")?;
            let before = mesh.links.actions.len();
            mesh.links.actions.retain(|a| a.name != name);
            if mesh.links.actions.len() == before {
                return Err(format!("no action named {name}"));
            }
        }
        _ => only(command, &["command"])?,
    }
    Ok(reply(mesh))
}

pub(crate) fn sockets_from(value: Option<&Value>) -> Result<Vec<Socket>, String> {
    let Some(list) = value.filter(|v| !v.is_null()) else { return Ok(Vec::new()) };
    list.as_array()
        .ok_or("sockets is a list")?
        .iter()
        .map(|s| {
            let name = s.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()).ok_or("a socket needs a name")?.to_owned();
            let bone = match s.get("bone") {
                None | Some(Value::Null) => None,
                Some(b) => Some(b.as_str().filter(|b| !b.is_empty()).ok_or_else(|| format!("socket {name}: bone is a bone name"))?.to_owned()),
            };
            let three = |field: &str, default: Option<[f64; 3]>| -> Result<[f64; 3], String> {
                let Some(p) = s.get(field).filter(|v| !v.is_null()) else { return default.ok_or_else(|| format!("socket {name} needs {field} [x, y, z]")) };
                let p = p.as_array().filter(|p| p.len() == 3).ok_or_else(|| format!("socket {name}: {field} is [x, y, z]"))?;
                let at = |i: usize| p[i].as_f64().filter(|v| v.is_finite()).ok_or_else(|| format!("socket {name}: {field} is three numbers"));
                Ok([at(0)?, at(1)?, at(2)?])
            };
            Ok(Socket { bone, position: three("position", None)?, rotation: three("rotation", Some([0.0; 3]))?, name })
        })
        .collect()
}
