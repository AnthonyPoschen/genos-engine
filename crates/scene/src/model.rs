//! A model row in the scene store.
//!
//! A glTF instance and a mesh-workbench object are rows here, addressed by a
//! scene handle. The draw lists do not include them, so the picture is unchanged.

use genos_ecs::{push_bytes, push_u32, read_u32, take, Component, DecodeError};
use genos_json::{self, Value};

/// One PBR texture slot on a model.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelSlot {
    pub slot: String,
    pub path: Option<String>,
    pub texcoord: u32,
    pub image: Option<u64>,
}

/// Factors and slots for one material.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelMaterial {
    pub name: String,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: [f32; 3],
    pub slots: Vec<ModelSlot>,
}

/// One clip on the model.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelClip {
    pub name: String,
    pub duration: f32,
    pub skin: Option<u64>,
}

/// One joint. `parent` is an index into the same list, or none for a root.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelJoint {
    pub name: String,
    pub parent: Option<u32>,
}

/// One placed model. The handle is the entity id.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub name: String,
    pub asset: String,
    pub source: String,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub vertices: u64,
    pub submeshes: u64,
    pub triangles: u64,
    pub materials: Vec<ModelMaterial>,
    pub clips: Vec<ModelClip>,
    pub joints: Vec<ModelJoint>,
    pub skeleton: String,
    pub center: [f32; 3],
    pub half: [f32; 3],
}

impl Component for Model {
    fn component_name() -> &'static str {
        "model"
    }

    fn encode(&self, out: &mut Vec<u8>) {
        let bytes = genos_json::encode(&self.to_json()).into_bytes();
        push_u32(out, u32::try_from(bytes.len()).unwrap_or(0));
        push_bytes(out, &bytes);
    }

    fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        let mut input = bytes;
        let len = read_u32(&mut input)?;
        let body = take(&mut input, usize::try_from(len).map_err(|_| DecodeError::Truncated)?)?;
        if !input.is_empty() {
            return Err(DecodeError::Trailing);
        }
        let text = std::str::from_utf8(body).map_err(|_| DecodeError::Truncated)?;
        let value = genos_json::parse(text).map_err(|_| DecodeError::Truncated)?;
        Self::from_json(&value).ok_or(DecodeError::Truncated)
    }
}

/// What a model row's `source` starts with when the row stands for an open
/// mesh document placed in the scene. The rest of the text is the
/// document's name.
pub const DOCUMENT_SOURCE: &str = "mesh_doc:";

impl Model {
    /// Stable placement key supplied by the terrain importer.
    #[must_use]
    pub fn terrain_child_id(&self) -> Option<u64> {
        Self::parse_child_id(self.source.strip_prefix("terrain-child:")?)
    }

    pub(crate) fn parse_child_id(key: &str) -> Option<u64> {
        if key.len() == 16 && key.bytes().all(|c| c.is_ascii_hexdigit()) {
            u64::from_str_radix(key, 16).ok()
        } else {
            None
        }
    }

    /// The open mesh document this row draws, when it is a placed one. The
    /// inspector's Open mesh button reads this name.
    #[must_use]
    pub fn document(&self) -> Option<&str> {
        self.source.strip_prefix(DOCUMENT_SOURCE)
    }

    fn to_json(&self) -> Value {
        genos_json::object([
            ("name", genos_json::string(self.name.clone())),
            ("asset", genos_json::string(self.asset.clone())),
            ("source", genos_json::string(self.source.clone())),
            ("translation", floats(&self.translation)),
            ("rotation", floats(&self.rotation)),
            ("scale", floats(&self.scale)),
            ("vertices", count(self.vertices)),
            ("submeshes", count(self.submeshes)),
            ("triangles", count(self.triangles)),
            ("skeleton", genos_json::string(self.skeleton.clone())),
            ("center", floats(&self.center)),
            ("half", floats(&self.half)),
            (
                "materials",
                genos_json::array(self.materials.iter().map(ModelMaterial::to_json).collect()),
            ),
            (
                "clips",
                genos_json::array(self.clips.iter().map(ModelClip::to_json).collect()),
            ),
            (
                "joints",
                genos_json::array(self.joints.iter().map(ModelJoint::to_json).collect()),
            ),
        ])
    }

    fn from_json(value: &Value) -> Option<Self> {
        Some(Self {
            name: text(value, "name")?,
            asset: text(value, "asset")?,
            source: text(value, "source")?,
            translation: vec3(value, "translation")?,
            rotation: vec4(value, "rotation")?,
            scale: vec3(value, "scale")?,
            vertices: number(value, "vertices")?,
            submeshes: number(value, "submeshes")?,
            triangles: number(value, "triangles")?,
            skeleton: text(value, "skeleton").unwrap_or_default(),
            center: vec3(value, "center")?,
            half: vec3(value, "half")?,
            materials: list(value, "materials", ModelMaterial::from_json)?,
            clips: list(value, "clips", ModelClip::from_json)?,
            joints: list(value, "joints", ModelJoint::from_json)?,
        })
    }
}

impl ModelMaterial {
    fn to_json(&self) -> Value {
        genos_json::object([
            ("name", genos_json::string(self.name.clone())),
            ("base_color", floats(&self.base_color)),
            ("metallic", genos_json::float(f64::from(self.metallic))),
            ("roughness", genos_json::float(f64::from(self.roughness))),
            ("emissive", floats(&self.emissive)),
            (
                "slots",
                genos_json::array(self.slots.iter().map(ModelSlot::to_json).collect()),
            ),
        ])
    }

    fn from_json(value: &Value) -> Option<Self> {
        Some(Self {
            name: text(value, "name")?,
            base_color: vec4(value, "base_color")?,
            metallic: float(value, "metallic")?,
            roughness: float(value, "roughness")?,
            emissive: vec3(value, "emissive")?,
            slots: list(value, "slots", ModelSlot::from_json)?,
        })
    }
}

impl ModelSlot {
    fn to_json(&self) -> Value {
        genos_json::object([
            ("slot", genos_json::string(self.slot.clone())),
            (
                "path",
                self.path
                    .as_ref()
                    .map_or(Value::Null, |path| genos_json::string(path.clone())),
            ),
            ("texcoord", count(u64::from(self.texcoord))),
            ("image", self.image.map_or(Value::Null, count)),
        ])
    }

    fn from_json(value: &Value) -> Option<Self> {
        let path = match value.get("path") {
            None | Some(Value::Null) => None,
            Some(Value::String(path)) => Some(path.clone()),
            Some(_) => return None,
        };
        let image = match value.get("image") {
            None | Some(Value::Null) => None,
            Some(_) => Some(number(value, "image")?),
        };
        Some(Self {
            slot: text(value, "slot")?,
            path,
            texcoord: u32::try_from(number(value, "texcoord")?).ok()?,
            image,
        })
    }
}

impl ModelClip {
    fn to_json(&self) -> Value {
        genos_json::object([
            ("name", genos_json::string(self.name.clone())),
            ("duration", genos_json::float(f64::from(self.duration))),
            (
                "skin",
                self.skin.map_or(Value::Null, count),
            ),
        ])
    }

    fn from_json(value: &Value) -> Option<Self> {
        let skin = match value.get("skin") {
            None | Some(Value::Null) => None,
            Some(_) => Some(number(value, "skin")?),
        };
        Some(Self {
            name: text(value, "name")?,
            duration: float(value, "duration")?,
            skin,
        })
    }
}

impl ModelJoint {
    fn to_json(&self) -> Value {
        genos_json::object([
            ("name", genos_json::string(self.name.clone())),
            (
                "parent",
                self.parent
                    .map_or(Value::Null, |parent| count(u64::from(parent))),
            ),
        ])
    }

    fn from_json(value: &Value) -> Option<Self> {
        let parent = match value.get("parent") {
            None | Some(Value::Null) => None,
            Some(_) => Some(u32::try_from(number(value, "parent")?).ok()?),
        };
        Some(Self {
            name: text(value, "name")?,
            parent,
        })
    }
}

fn floats(values: &[f32]) -> Value {
    genos_json::array(values.iter().copied().map(|value| genos_json::float(f64::from(value))).collect())
}

fn count(value: u64) -> Value {
    genos_json::int(i64::try_from(value).unwrap_or(i64::MAX))
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

fn number(value: &Value, key: &str) -> Option<u64> {
    value.get(key).and_then(Value::as_u64)
}

fn narrow(value: f64) -> Option<f32> {
    if !value.is_finite() {
        return None;
    }
    format!("{value}")
        .parse::<f32>()
        .ok()
        .filter(|parsed| parsed.is_finite())
}

fn float(value: &Value, key: &str) -> Option<f32> {
    narrow(value.get(key)?.as_f64()?)
}

fn vec3(value: &Value, key: &str) -> Option<[f32; 3]> {
    let items = value.get(key)?.as_array()?;
    Some([
        narrow(items.first()?.as_f64()?)?,
        narrow(items.get(1)?.as_f64()?)?,
        narrow(items.get(2)?.as_f64()?)?,
    ])
}

fn vec4(value: &Value, key: &str) -> Option<[f32; 4]> {
    let items = value.get(key)?.as_array()?;
    Some([
        narrow(items.first()?.as_f64()?)?,
        narrow(items.get(1)?.as_f64()?)?,
        narrow(items.get(2)?.as_f64()?)?,
        narrow(items.get(3)?.as_f64()?)?,
    ])
}

fn list<T>(value: &Value, key: &str, parse: impl Fn(&Value) -> Option<T>) -> Option<Vec<T>> {
    value.get(key).and_then(Value::as_array)?.iter().map(parse).collect()
}
