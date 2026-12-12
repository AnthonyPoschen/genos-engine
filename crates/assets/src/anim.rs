//! Shared skeletons, clip sets, actions and variants (ADR 0047).
//!
//! A skeleton (`.skeleton`, `genos-skeleton`) is its own document. A clip set
//! (`.clips`, `genos-clip-set`) names the skeleton it is keyed for and holds
//! an array of skin clips, with optional actions that group them into
//! variants. A mesh opts in to clip sets; its actions are the clip sets'
//! actions, then the active slot options' clip sets, then its own clips and
//! actions, in that order ([`resolve`]). A game plays an exact variant or asks
//! [`pick`] for one with a seed.

use genos_json::{array, float, object, string, Value};
pub use genos_math::joint_limit::{JointLimit, LimitShape, ShareRule};

use crate::key::Key;
use crate::reference::{AssetRef, Edge};
use crate::Kind;

pub const SKELETON_FORMAT: &str = "genos-skeleton";
pub const CLIP_SET_FORMAT: &str = "genos-clip-set";
pub const VERSION: i64 = 1;

/// Where a variant's keys are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipSource {
    /// A clip of the same document, by name: a clip set's clip, or a mesh
    /// document's own clip.
    Local(String),
    /// A clip of another clip set, by name.
    External { from: AssetRef, clip: String },
}

impl ClipSource {
    /// The clip's name.
    #[must_use]
    pub fn clip(&self) -> &str {
        match self {
            ClipSource::Local(clip) | ClipSource::External { clip, .. } => clip,
        }
    }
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
        let from = match &self.clip {
            ClipSource::Local(_) => Value::Null,
            ClipSource::External { from, .. } => from.to_json(),
        };
        object([
            ("name", string(self.name.clone())),
            ("clip", string(self.clip.clip())),
            ("from", from),
            ("weight", float(self.weight)),
            ("tags", array(self.tags.iter().cloned().map(string).collect())),
        ])
    }

    /// # Errors
    /// A field is missing or wrong; the error names it.
    pub fn from_json(value: &Value) -> Result<Variant, String> {
        known_fields(value, "a variant", &["name", "clip", "from", "weight", "tags"])?;
        let name = name_of(value, "a variant")?;
        let clip_name = value.get("clip").and_then(Value::as_str).filter(|c| !c.is_empty()).ok_or_else(|| format!("variant {name} needs clip: the name of a clip in this document, or in the clip set from names"))?.to_owned();
        let clip = match value.get("from").filter(|v| !v.is_null()) {
            None => ClipSource::Local(clip_name),
            Some(from) => ClipSource::External { from: AssetRef::from_json(from).map_err(|e| format!("variant {name} from: {e}"))?, clip: clip_name },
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
    pub fn from_json(value: &Value) -> Result<Action, String> {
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
            .map(|v| Variant::from_json(v).map_err(|e| format!("action {name}: {e}")))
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

    /// The other clip sets this action's variants name, with their fields.
    #[must_use]
    pub fn edges(&self) -> Vec<Edge> {
        self.variants
            .iter()
            .filter_map(|v| match &v.clip {
                ClipSource::External { from, .. } => Some(Edge::new(format!("actions[{}].variants[{}].from", self.name, v.name), from.clone()).expecting(&[Kind::ClipSet])),
                ClipSource::Local(_) => None,
            })
            .collect()
    }
}

/// Read a list of actions.
///
/// # Errors
/// An action is wrong, or two share a name.
pub fn actions_from(value: Option<&Value>) -> Result<Vec<Action>, String> {
    let Some(list) = value.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let actions = list.as_array().ok_or("actions is a list")?.iter().map(Action::from_json).collect::<Result<Vec<_>, _>>()?;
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
    /// The joint's range of motion in the bone's rest frame, when it has one
    /// (`genos_math::joint_limit`: flex, side and twist, degrees, a box or a cone).
    pub limit: Option<JointLimit>,
}

/// A skeleton shared by meshes: the bones, the bind pose, the bone
/// groups that layer masks name (group to bone to weight, 0 to 1), and the
/// share rules (how a turn asked of a chain spreads over its bones).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skeleton {
    pub key: Option<Key>,
    pub bones: Vec<Bone>,
    pub groups: std::collections::BTreeMap<String, std::collections::BTreeMap<String, f32>>,
    pub shares: Vec<ShareRule>,
}

fn quat_mul(a: genos_math::Quat, b: genos_math::Quat) -> genos_math::Quat {
    genos_math::Quat::new(
        a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
    )
}

fn range(value: Option<&Value>, what: &str) -> Result<[f32; 2], String> {
    match value.and_then(Value::as_array) {
        None => Ok([-180.0, 180.0]),
        Some([lo, hi]) => {
            let n = |v: &Value| v.as_f64().map(genos_math::f32_from_f64).ok_or_else(|| format!("{what} is two numbers, degrees"));
            Ok([n(lo)?, n(hi)?])
        }
        Some(_) => Err(format!("{what} is two numbers, degrees")),
    }
}

fn limit_from(bone: &str, value: &Value) -> Result<JointLimit, String> {
    let shape = LimitShape::parse(value.get("shape").and_then(Value::as_str).unwrap_or("box")).map_err(|e| format!("bone {bone}: {e}"))?;
    let limit = JointLimit {
        shape,
        roll: match value.get("roll") {
            None | Some(Value::Null) => 0.0,
            Some(r) => r.as_f64().map(genos_math::f32_from_f64).ok_or_else(|| format!("bone {bone}: roll is degrees"))?,
        },
        flex: range(value.get("flex"), "flex").map_err(|e| format!("bone {bone}: {e}"))?,
        side: range(value.get("side"), "side").map_err(|e| format!("bone {bone}: {e}"))?,
        twist: range(value.get("twist"), "twist").map_err(|e| format!("bone {bone}: {e}"))?,
    };
    limit.check().map_err(|e| format!("bone {bone}: limit {e}"))?;
    Ok(limit)
}

fn range_json(r: [f32; 2]) -> Value {
    array(r.iter().map(|v| float(f64::from(*v))).collect())
}

fn limit_json(limit: &JointLimit) -> Value {
    object([("shape", string(limit.shape.name())), ("roll", float(f64::from(limit.roll))), ("flex", range_json(limit.flex)), ("side", range_json(limit.side)), ("twist", range_json(limit.twist))])
}

fn parts(value: Option<&Value>, rule: &str, axis: &str) -> Result<Vec<f32>, String> {
    value
        .and_then(Value::as_array)
        .ok_or_else(|| format!("share {rule}: {axis} is a list of parts"))?
        .iter()
        .map(|v| v.as_f64().map(genos_math::f32_from_f64).ok_or_else(|| format!("share {rule}: {axis} is a list of numbers")))
        .collect()
}

fn share_from(value: &Value, bones: &[Bone]) -> Result<ShareRule, String> {
    let name = value.get("name").and_then(Value::as_str).ok_or("a share rule needs a name")?.to_owned();
    let names: Vec<String> = value
        .get("bones")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("share {name}: bones is a list of bone names, root first"))?
        .iter()
        .map(|v| v.as_str().map(str::to_owned).ok_or_else(|| format!("share {name}: bones is a list of names")))
        .collect::<Result<_, _>>()?;
    let rule = ShareRule { flex: parts(value.get("flex"), &name, "flex")?, side: parts(value.get("side"), &name, "side")?, twist: parts(value.get("twist"), &name, "twist")?, bones: names, name };
    rule.check()?;
    // Root first, each bone the child of the one before.
    for (i, bone) in rule.bones.iter().enumerate() {
        let found = bones.iter().find(|b| &b.name == bone).ok_or_else(|| format!("share {}: bone {bone} is not on the skeleton", rule.name))?;
        if i > 0 && found.parent.as_deref() != Some(rule.bones[i - 1].as_str()) {
            return Err(format!("share {}: {bone} is not the child of {}", rule.name, rule.bones[i - 1]));
        }
    }
    Ok(rule)
}

fn share_json(rule: &ShareRule) -> Value {
    let list = |p: &[f32]| array(p.iter().map(|v| float(f64::from(*v))).collect());
    object([
        ("name", string(rule.name.clone())),
        ("bones", array(rule.bones.iter().cloned().map(string).collect())),
        ("flex", list(&rule.flex)),
        ("side", list(&rule.side)),
        ("twist", list(&rule.twist)),
    ])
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
                    limit: b.get("limit").filter(|l| !l.is_null()).map(|l| limit_from(b.get("name").and_then(Value::as_str).unwrap_or("?"), l)).transpose()?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut groups = std::collections::BTreeMap::new();
        if let Some(Value::Object(list)) = value.get("groups") {
            for (group, weights) in list {
                let Value::Object(weights) = weights else { return Err(format!("group {group} is bone name to weight")) };
                let mut bones_of = std::collections::BTreeMap::new();
                for (bone, w) in weights {
                    let w = w.as_f64().filter(|w| (0.0..=1.0).contains(w)).ok_or_else(|| format!("group {group}: bone {bone} needs a weight 0 to 1"))?;
                    if !bones.iter().any(|b| &b.name == bone) {
                        return Err(format!("group {group} names bone {bone}, which is not on the skeleton"));
                    }
                    bones_of.insert(bone.clone(), genos_math::f32_from_f64(w));
                }
                groups.insert(group.clone(), bones_of);
            }
        }
        let shares = match value.get("shares") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(list)) => list.iter().map(|r| share_from(r, &bones)).collect::<Result<Vec<_>, String>>()?,
            Some(_) => return Err("shares is a list of share rules".into()),
        };
        Ok(Skeleton { key, bones, groups, shares })
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        let bones = self
            .bones
            .iter()
            .map(|b| {
                let mut fields = vec![
                    ("name", string(b.name.clone())),
                    ("parent", b.parent.clone().map_or(Value::Null, string)),
                    ("position", point_json(b.position)),
                    ("tail", b.tail.map_or(Value::Null, point_json)),
                ];
                if let Some(limit) = &b.limit {
                    fields.push(("limit", limit_json(limit)));
                }
                Value::Object(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
            })
            .collect();
        let groups = Value::Object(self.groups.iter().map(|(g, w)| (g.clone(), Value::Object(w.iter().map(|(b, x)| (b.clone(), float(f64::from(*x)))).collect()))).collect());
        object([("format", string(SKELETON_FORMAT)), ("version", genos_json::int(VERSION)), ("key", key_pair(self.key.as_ref())), ("bones", array(bones)), ("groups", groups), ("shares", array(self.shares.iter().map(share_json).collect()))])
    }

    /// The bone named `name`.
    #[must_use]
    pub fn bone(&self, name: &str) -> Option<&Bone> {
        self.bones.iter().find(|b| b.name == name)
    }

    /// How far a clip key's turn of `bone` (Euler degrees X, Y, Z, applied
    /// Z after Y after X, as the mesh kernel keys them) is past the bone's
    /// limit, degrees; `None` when the bone has no limit.
    #[must_use]
    pub fn key_excess(&self, bone: &str, euler: [f64; 3]) -> Option<f32> {
        let b = self.bone(bone)?;
        let limit = b.limit?;
        let axis = |d: f64, v: genos_math::Vec3| genos_math::Quat::from_axis_angle(v, genos_math::f32_from_f64(d.to_radians()));
        let q = quat_mul(quat_mul(axis(euler[2], genos_math::Vec3::new(0.0, 0.0, 1.0)), axis(euler[1], genos_math::Vec3::new(0.0, 1.0, 0.0))), axis(euler[0], genos_math::Vec3::new(1.0, 0.0, 0.0)));
        Some(limit.excess(genos_math::joint_limit::decompose(q, self.axes(bone)?)))
    }

    /// The swing-twist axes of `bone`: its rest direction from head to tail
    /// (+Y when it has no tail), turned by its limit's roll.
    #[must_use]
    pub fn axes(&self, bone: &str) -> Option<genos_math::joint_limit::JointAxes> {
        let b = self.bone(bone)?;
        let d = b.tail.map_or([0.0, 1.0, 0.0], |t| [t[0] - b.position[0], t[1] - b.position[1], t[2] - b.position[2]]);
        let roll = b.limit.map_or(0.0, |l| l.roll);
        Some(genos_math::joint_limit::JointAxes::of(genos_math::Vec3::new(genos_math::f32_from_f64(d[0]), genos_math::f32_from_f64(d[1]), genos_math::f32_from_f64(d[2]))).rolled(roll))
    }

    /// The share rule named `name`.
    #[must_use]
    pub fn share(&self, name: &str) -> Option<&ShareRule> {
        self.shares.iter().find(|r| r.name == name)
    }

    #[must_use]
    pub fn has_bone(&self, name: &str) -> bool {
        self.bones.iter().any(|b| b.name == name)
    }
}

/// One skin clip of a clip set: keys on the bones of its skeleton. The keys
/// stay as JSON here; this crate reads only what the references and checks need.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipInfo {
    pub name: String,
    pub duration: f64,
    /// The bones the tracks key.
    pub bones: Vec<String>,
    /// Each rotation key: the bone, the time, and the Euler degrees (X, Y, Z).
    pub turns: Vec<(String, f64, [f64; 3])>,
    /// The anchor bones of an anchored layer (`model_space`). The animator
    /// holds an anchor's model-space turn from the clip's own pose, and that
    /// pose keys the anchor on its parent like any bone (the generators key
    /// the parents too), so the limit check reads its keys as joint turns.
    pub model_space: Vec<String>,
}

impl ClipInfo {
    /// `{name, duration, tracks: [{bone, keys}]}`, the mesh document's clip form.
    ///
    /// # Errors
    /// A field is missing.
    pub fn from_json(value: &Value) -> Result<ClipInfo, String> {
        let name = name_of(value, "a clip")?;
        let duration = value.get("duration").and_then(Value::as_f64).ok_or_else(|| format!("clip {name} needs duration: seconds"))?;
        let bones = value
            .get("tracks")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("clip {name} needs tracks: a list"))?
            .iter()
            .map(|t| t.get("bone").and_then(Value::as_str).map(str::to_owned).ok_or_else(|| format!("clip {name}: a track needs a bone")))
            .collect::<Result<Vec<String>, _>>()?;
        let mut turns = Vec::new();
        for (track, bone) in value.get("tracks").and_then(Value::as_array).into_iter().flatten().zip(&bones) {
            for key in track.get("keys").and_then(Value::as_array).into_iter().flatten() {
                if let Some(r) = key.get("rotation").filter(|r| !r.is_null()) {
                    turns.push((bone.clone(), key.get("time").and_then(Value::as_f64).unwrap_or(0.0), point(r).map_err(|e| format!("clip {name}: bone {bone}: rotation: {e}"))?));
                }
            }
        }
        let model_space = value.get("model_space").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>();
        Ok(ClipInfo { name, duration, bones, turns, model_space })
    }
}

/// An array of skin clips for one skeleton, with optional actions that group
/// them into variants. A mesh opts in to it.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipSet {
    pub key: Option<Key>,
    pub skeleton: AssetRef,
    pub clips: Vec<ClipInfo>,
    pub actions: Vec<Action>,
}

impl ClipSet {
    /// # Errors
    /// The document is not a clip set, or a field is wrong.
    pub fn from_json(value: &Value) -> Result<ClipSet, String> {
        let key = header(value, CLIP_SET_FORMAT)?;
        let skeleton = AssetRef::from_json(value.get("skeleton").ok_or("a clip set needs skeleton: a reference")?)?;
        let clips = value.get("clips").and_then(Value::as_array).ok_or("a clip set needs clips: a list")?.iter().map(ClipInfo::from_json).collect::<Result<Vec<_>, _>>()?;
        for (i, c) in clips.iter().enumerate() {
            if clips[..i].iter().any(|d| d.name == c.name) {
                return Err(format!("two clips are named {}", c.name));
            }
        }
        Ok(ClipSet { key, skeleton, clips, actions: actions_from(value.get("actions"))? })
    }

    #[must_use]
    pub fn edges(&self) -> Vec<Edge> {
        let mut out = vec![Edge::new("skeleton", self.skeleton.clone()).expecting(&[Kind::Skeleton])];
        out.extend(self.actions.iter().flat_map(Action::edges));
        out
    }

    #[must_use]
    pub fn clip_names(&self) -> Vec<String> {
        self.clips.iter().map(|c| c.name.clone()).collect()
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

/// A document's clips and actions as one layer: one action of one variant
/// per clip that no action of the document names, then its actions. A clip
/// set and a mesh document's own clips follow the same rule.
#[must_use]
pub fn clip_layer(clip_names: &[String], actions: &[Action]) -> Vec<Action> {
    let grouped = |clip: &str| actions.iter().any(|a| a.variants.iter().any(|v| v.clip == ClipSource::Local(clip.to_owned())));
    let mut out: Vec<Action> = clip_names
        .iter()
        .filter(|c| !grouped(c) && !actions.iter().any(|a| &a.name == *c))
        .map(|c| Action { name: c.clone(), mode: Mode::Replace, variants: vec![Variant { name: c.clone(), clip: ClipSource::Local(c.clone()), weight: 1.0, tags: Vec::new() }] })
        .collect();
    out.extend(actions.iter().cloned());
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
