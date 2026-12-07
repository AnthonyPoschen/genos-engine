//! Shared skeletons, skin clips, clip sets, actions and variants (ADR 0047).
//!
//! A skeleton (`genos-skeleton`) is its own document. A skin clip
//! (`genos-skin-clip`) and a clip set (`genos-clip-set`) each name the
//! skeleton they are keyed for. A mesh opts in to clip sets; its actions are
//! the clip sets' actions, then the active slot options' clip sets, then its
//! own clips and actions, in that order ([`resolve`]). A game plays an exact
//! variant or asks [`pick`] for one with a seed.

use genos_json::{array, float, object, string, Value};

use crate::key::Key;
use crate::reference::{AssetRef, Edge};
use crate::Kind;

pub const SKELETON_FORMAT: &str = "genos-skeleton";
pub const SKIN_CLIP_FORMAT: &str = "genos-skin-clip";
pub const CLIP_SET_FORMAT: &str = "genos-clip-set";
pub const VERSION: i64 = 1;

/// Where a variant's keys are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipSource {
    /// A skin clip document.
    File(AssetRef),
    /// A clip inside the mesh document, by name. Only a mesh's own actions use this.
    Own(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Variant {
    pub name: String,
    pub clip: ClipSource,
    /// Above 0. Default 1.
    pub weight: f64,
    pub tags: Vec<String>,
}

/// How an action meets an earlier one of the same name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// It takes the earlier one's place.
    Replace,
    /// It adds its variants to the earlier one's.
    Extend,
}

impl Mode {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Mode::Replace => "replace",
            Mode::Extend => "extend",
        }
    }
}

/// A name for one or more variants, for example `death`.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub name: String,
    pub mode: Mode,
    pub variants: Vec<Variant>,
}

fn words(value: Option<&Value>, what: &str) -> Result<Vec<String>, String> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(v) => v
            .as_array()
            .ok_or_else(|| format!("{what} is a list of words"))?
            .iter()
            .map(|w| w.as_str().map(str::to_owned).ok_or_else(|| format!("{what} is a list of words")))
            .collect(),
    }
}

fn name_of(value: &Value, what: &str) -> Result<String, String> {
    let name = value.get("name").and_then(Value::as_str).ok_or_else(|| format!("{what} needs a name"))?;
    if name.is_empty() || name.contains('/') {
        return Err(format!("{what} name {name:?} is empty or holds a /"));
    }
    Ok(name.to_owned())
}

fn known_fields(value: &Value, what: &str, known: &[&str]) -> Result<(), String> {
    if let Value::Object(pairs) = value {
        if let Some((name, _)) = pairs.iter().find(|(name, _)| !known.contains(&name.as_str())) {
            return Err(format!("{what} has no field {name}; it takes {}", known.join(", ")));
        }
    }
    Ok(())
}

impl Variant {
    #[must_use]
    pub fn to_json(&self) -> Value {
        let clip = match &self.clip {
            ClipSource::File(r) => ("clip", r.to_json()),
            ClipSource::Own(name) => ("own", string(name.clone())),
        };
        object([
            ("name", string(self.name.clone())),
            clip,
            ("weight", float(self.weight)),
            ("tags", array(self.tags.iter().cloned().map(string).collect())),
        ])
    }

    /// # Errors
    /// A field is missing or wrong; the error names it.
    pub fn from_json(value: &Value, own_allowed: bool) -> Result<Variant, String> {
        known_fields(value, "a variant", &["name", "clip", "own", "weight", "tags"])?;
        let name = name_of(value, "a variant")?;
        let clip = match (value.get("clip"), value.get("own")) {
            (Some(c), None) => ClipSource::File(AssetRef::from_json(c)?),
            (None, Some(o)) if own_allowed => ClipSource::Own(o.as_str().ok_or("own names a clip of this mesh")?.to_owned()),
            (None, Some(_)) => return Err(format!("variant {name}: own names a clip inside a mesh; a clip set names a skin clip with clip")),
            (Some(_), Some(_)) | (None, None) => return Err(format!("variant {name} needs clip (a skin clip reference) or own (a clip of this mesh), not both")),
        };
        let weight = match value.get("weight") {
            None => 1.0,
            Some(w) => w.as_f64().ok_or_else(|| format!("variant {name}: weight is a number"))?,
        };
        if !(weight.is_finite() && weight > 0.0) {
            return Err(format!("variant {name}: weight {weight} is not above 0"));
        }
        Ok(Variant { name, clip, weight, tags: words(value.get("tags"), "tags")? })
    }
}

impl Action {
    #[must_use]
    pub fn to_json(&self) -> Value {
        object([
            ("name", string(self.name.clone())),
            ("mode", string(self.mode.name())),
            ("variants", array(self.variants.iter().map(Variant::to_json).collect())),
        ])
    }

    /// # Errors
    /// A field is missing or wrong, the action has no variants, or two variants share a name.
    pub fn from_json(value: &Value, own_allowed: bool) -> Result<Action, String> {
        known_fields(value, "an action", &["name", "mode", "variants"])?;
        let name = name_of(value, "an action")?;
        let mode = match value.get("mode").and_then(Value::as_str) {
            None | Some("replace") => Mode::Replace,
            Some("extend") => Mode::Extend,
            Some(other) => return Err(format!("action {name}: mode {other} is not replace or extend")),
        };
        let variants = value
            .get("variants")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("action {name} needs variants: a list"))?
            .iter()
            .map(|v| Variant::from_json(v, own_allowed).map_err(|e| format!("action {name}: {e}")))
            .collect::<Result<Vec<_>, _>>()?;
        if variants.is_empty() {
            return Err(format!("action {name} has no variants"));
        }
        for (i, v) in variants.iter().enumerate() {
            if variants[..i].iter().any(|w| w.name == v.name) {
                return Err(format!("action {name} has two variants named {}", v.name));
            }
        }
        Ok(Action { name, mode, variants })
    }

    /// The skin clip references this action holds, with their fields.
    #[must_use]
    pub fn edges(&self, prefix: &str) -> Vec<Edge> {
        self.variants
            .iter()
            .filter_map(|v| match &v.clip {
                ClipSource::File(r) => Some(Edge::new(format!("{prefix}actions[{}].variants[{}].clip", self.name, v.name), r.clone()).expecting(&[Kind::SkinClip])),
                ClipSource::Own(_) => None,
            })
            .collect()
    }
}

/// Read a list of actions.
///
/// # Errors
/// An action is wrong, or two share a name.
pub fn actions_from(value: Option<&Value>, own_allowed: bool) -> Result<Vec<Action>, String> {
    let Some(list) = value.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let actions = list.as_array().ok_or("actions is a list")?.iter().map(|a| Action::from_json(a, own_allowed)).collect::<Result<Vec<_>, _>>()?;
    for (i, a) in actions.iter().enumerate() {
        if actions[..i].iter().any(|b| b.name == a.name) {
            return Err(format!("two actions are named {}", a.name));
        }
    }
    Ok(actions)
}

/// Read a list of references.
///
/// # Errors
/// An item is not a reference.
pub fn refs_from(value: Option<&Value>, what: &str) -> Result<Vec<AssetRef>, String> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(v) => v.as_array().ok_or_else(|| format!("{what} is a list of references"))?.iter().map(|r| AssetRef::from_json(r).map_err(|e| format!("{what}: {e}"))).collect(),
    }
}

fn header(value: &Value, format: &str) -> Result<Option<Key>, String> {
    if value.get("format").and_then(Value::as_str) != Some(format) {
        return Err(format!("not a {format} document"));
    }
    if value.get("version").and_then(Value::as_i64) != Some(VERSION) {
        return Err(format!("{format}: version {VERSION} is the one this build reads"));
    }
    value.get("key").and_then(Value::as_str).map(Key::parse).transpose()
}

fn key_pair(key: Option<&Key>) -> Value {
    key.map_or(Value::Null, |k| string(k.as_str()))
}

/// One bone of a skeleton: the same fields as a mesh document's bone.
#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    pub parent: Option<String>,
    pub position: [f64; 3],
    pub tail: Option<[f64; 3]>,
}

/// A skeleton shared by meshes: the bones and the bind pose.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skeleton {
    pub key: Option<Key>,
    pub bones: Vec<Bone>,
}

fn point(value: &Value) -> Result<[f64; 3], String> {
    match value.as_array() {
        Some([x, y, z]) => Ok([x.as_f64().ok_or("a point is three numbers")?, y.as_f64().ok_or("a point is three numbers")?, z.as_f64().ok_or("a point is three numbers")?]),
        _ => Err("a point is three numbers".into()),
    }
}

fn point_json(p: [f64; 3]) -> Value {
    array(p.iter().map(|c| float(*c)).collect())
}

impl Skeleton {
    /// # Errors
    /// The document is not a skeleton, or a bone is wrong.
    pub fn from_json(value: &Value) -> Result<Skeleton, String> {
        let key = header(value, SKELETON_FORMAT)?;
        let bones = value
            .get("bones")
            .and_then(Value::as_array)
            .ok_or("a skeleton needs bones: a list")?
            .iter()
            .map(|b| {
                Ok(Bone {
                    name: b.get("name").and_then(Value::as_str).ok_or("a bone needs a name")?.to_owned(),
                    parent: b.get("parent").and_then(Value::as_str).map(str::to_owned),
                    position: point(b.get("position").ok_or("a bone needs a position")?)?,
                    tail: b.get("tail").filter(|t| !t.is_null()).map(point).transpose()?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Skeleton { key, bones })
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        let bones = self
            .bones
            .iter()
            .map(|b| {
                object([
                    ("name", string(b.name.clone())),
                    ("parent", b.parent.clone().map_or(Value::Null, string)),
                    ("position", point_json(b.position)),
                    ("tail", b.tail.map_or(Value::Null, point_json)),
                ])
            })
            .collect();
        object([("format", string(SKELETON_FORMAT)), ("version", genos_json::int(VERSION)), ("key", key_pair(self.key.as_ref())), ("bones", array(bones))])
    }

    #[must_use]
    pub fn has_bone(&self, name: &str) -> bool {
        self.bones.iter().any(|b| b.name == name)
    }
}

/// A skin clip document: keys on the bones of one skeleton. The keys stay as
/// JSON here; this crate reads only what the references and checks need.
#[derive(Clone, Debug, PartialEq)]
pub struct SkinClip {
    pub key: Option<Key>,
    pub skeleton: AssetRef,
    pub duration: f64,
    /// The bones the tracks key.
    pub bones: Vec<String>,
}

impl SkinClip {
    /// # Errors
    /// The document is not a skin clip, or a field is wrong.
    pub fn from_json(value: &Value) -> Result<SkinClip, String> {
        let key = header(value, SKIN_CLIP_FORMAT)?;
        let skeleton = AssetRef::from_json(value.get("skeleton").ok_or("a skin clip needs skeleton: a reference")?)?;
        let duration = value.get("duration").and_then(Value::as_f64).ok_or("a skin clip needs duration: seconds")?;
        let bones = value
            .get("tracks")
            .and_then(Value::as_array)
            .ok_or("a skin clip needs tracks: a list")?
            .iter()
            .map(|t| t.get("bone").and_then(Value::as_str).map(str::to_owned).ok_or_else(|| "a track needs a bone".to_owned()))
            .collect::<Result<_, _>>()?;
        Ok(SkinClip { key, skeleton, duration, bones })
    }
}

/// A list of actions for one skeleton. A mesh opts in to it.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipSet {
    pub key: Option<Key>,
    pub skeleton: AssetRef,
    pub actions: Vec<Action>,
}

impl ClipSet {
    /// # Errors
    /// The document is not a clip set, or a field is wrong.
    pub fn from_json(value: &Value) -> Result<ClipSet, String> {
        let key = header(value, CLIP_SET_FORMAT)?;
        let skeleton = AssetRef::from_json(value.get("skeleton").ok_or("a clip set needs skeleton: a reference")?)?;
        Ok(ClipSet { key, skeleton, actions: actions_from(value.get("actions"), false)? })
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        object([
            ("format", string(CLIP_SET_FORMAT)),
            ("version", genos_json::int(VERSION)),
            ("key", key_pair(self.key.as_ref())),
            ("skeleton", self.skeleton.to_json()),
            ("actions", array(self.actions.iter().map(Action::to_json).collect())),
        ])
    }

    #[must_use]
    pub fn edges(&self) -> Vec<Edge> {
        let mut out = vec![Edge::new("skeleton", self.skeleton.clone()).expecting(&[Kind::Skeleton])];
        out.extend(self.actions.iter().flat_map(|a| a.edges("")));
        out
    }
}

/// Where a resolved action or variant came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A clip set the mesh opts in to, by path.
    ClipSet(String),
    /// A clip set an active slot option adds.
    SlotOption { slot: String, option: String, clip_set: String },
    /// The mesh's own clips and actions.
    Own,
}

impl Source {
    /// `clip_set:<path>`, `slot:<slot>/<option>:<path>`, or `own`.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Source::ClipSet(path) => format!("clip_set:{path}"),
            Source::SlotOption { slot, option, clip_set } => format!("slot:{slot}/{option}:{clip_set}"),
            Source::Own => "own".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedVariant {
    pub variant: Variant,
    pub source: Source,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedAction {
    pub name: String,
    pub variants: Vec<ResolvedVariant>,
    /// The sources whose action of this name this one replaced, in order.
    pub replaced: Vec<Source>,
}

/// The actions a mesh can play, from layers in order: each layer's actions
/// replace or extend the earlier ones of the same name.
#[must_use]
pub fn resolve(layers: &[(Source, Vec<Action>)]) -> Vec<ResolvedAction> {
    let mut out: Vec<ResolvedAction> = Vec::new();
    for (source, actions) in layers {
        for action in actions {
            let variants: Vec<ResolvedVariant> = action.variants.iter().map(|v| ResolvedVariant { variant: v.clone(), source: source.clone() }).collect();
            match out.iter_mut().find(|r| r.name == action.name) {
                None => out.push(ResolvedAction { name: action.name.clone(), variants, replaced: Vec::new() }),
                Some(earlier) => match action.mode {
                    Mode::Extend => {
                        for v in variants {
                            earlier.variants.retain(|w| w.variant.name != v.variant.name);
                            earlier.variants.push(v);
                        }
                    }
                    Mode::Replace => {
                        let mut gone: Vec<Source> = Vec::new();
                        for v in &earlier.variants {
                            if !gone.contains(&v.source) {
                                gone.push(v.source.clone());
                            }
                        }
                        earlier.replaced.extend(gone);
                        earlier.variants = variants;
                    }
                },
            }
        }
    }
    out
}

/// A mesh's own clips as actions: one action per clip that no own action names.
#[must_use]
pub fn own_layer(clip_names: &[String], own_actions: &[Action]) -> Vec<Action> {
    let grouped = |clip: &str| own_actions.iter().any(|a| a.variants.iter().any(|v| v.clip == ClipSource::Own(clip.to_owned())));
    let mut out: Vec<Action> = clip_names
        .iter()
        .filter(|c| !grouped(c) && !own_actions.iter().any(|a| &a.name == *c))
        .map(|c| Action { name: c.clone(), mode: Mode::Replace, variants: vec![Variant { name: c.clone(), clip: ClipSource::Own(c.clone()), weight: 1.0, tags: Vec::new() }] })
        .collect();
    out.extend(own_actions.iter().cloned());
    out
}

/// `SplitMix64`: one well-mixed step from a seed.
#[must_use]
pub fn mix(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// A weighted choice among the variants that carry every tag in `tags`. The
/// same seed and tags always give the same variant. `None` when no variant has
/// the tags.
#[must_use]
pub fn pick<'a>(action: &'a ResolvedAction, seed: u64, tags: &[String]) -> Option<&'a ResolvedVariant> {
    let fits: Vec<&ResolvedVariant> = action.variants.iter().filter(|v| tags.iter().all(|t| v.variant.tags.contains(t))).collect();
    let total: f64 = fits.iter().map(|v| v.variant.weight).sum();
    if fits.is_empty() || total <= 0.0 {
        return None;
    }
    let high = u32::try_from(mix(seed) >> 32).unwrap_or(u32::MAX);
    let at = f64::from(high) / 4_294_967_296.0 * total;
    let mut sum = 0.0;
    for v in &fits {
        sum += v.variant.weight;
        if at < sum {
            return Some(v);
        }
    }
    fits.last().copied()
}
