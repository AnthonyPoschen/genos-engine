//! The asset manifest (`.manifest`, format `genos-asset-manifest`): a small
//! JSON file at the root of a family or library item that says what the item
//! is for, which files are its own, and the mounts it provides or accepts.
//!
//! One manifest describes one item. A library manifest holds `items` instead
//! (a material library, for example), and each item inherits the library's
//! role when it names none. The record is `docs/systems/asset-organization.md`.

use genos_json::{array, encode, string, Value};

use crate::key::Key;
use crate::mount::Mount;
use crate::reference::AssetRef;

/// A manifest's `format`.
pub const FORMAT: &str = "genos-asset-manifest";
/// A manifest's file extension.
pub const EXTENSION: &str = "manifest";
const VERSION: i64 = 1;

/// The roles a top-level asset can have, with what each is for.
pub const ROLES: [(&str, &str); 17] = [
    ("character", "a playable or non-playable person or creature: body, rig, clothing slots"),
    ("weapon", "a firearm or melee weapon: its body, rig and slots"),
    ("attachment", "an item that mounts on a weapon slot: optic, muzzle device, grip, light, laser, sight, mount"),
    ("magazine", "a magazine that fits a magazine well"),
    ("clothing", "a garment that fits a body type"),
    ("kit", "worn equipment: helmet, pouch, carrier, eyewear"),
    ("prop", "a placed object that is not worn or held"),
    ("material", "a material recipe or a set of PBR maps"),
    ("animation_set", "skin clips and actions for one skeleton"),
    ("animator", "a graph and layers that play a character"),
    ("rig", "a skeleton that meshes share"),
    ("template", "a base mesh to start new work from"),
    ("texture_set", "PBR maps with no mesh beside them"),
    ("scene", "a scene file"),
    ("script", "a script"),
    ("source", "originals, references and build scripts; not loaded by the game"),
    ("test_fixture", "an engine test asset; not game art"),
];

/// Whether `role` is one of [`ROLES`].
#[must_use]
pub fn known_role(role: &str) -> bool {
    ROLES.iter().any(|(r, _)| *r == role)
}

/// One anchor on a named strip of discrete positions local to this item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Space {
    pub name: String,
    /// Zero-based first position occupied when mounting here.
    pub start: u32,
    /// Total positions on the strip, shared by all its anchors.
    pub length: u32,
}

impl Space {
    fn parse(v: &Value, at: &str) -> Result<Self, String> {
        let name = text(v, "name").ok_or_else(|| format!("{at}.space needs a name"))?;
        let number = |key: &str| v.get(key).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| format!("{at}.space.{key} must be a nonnegative integer"));
        let start = number("start")?;
        let length = number("length")?;
        if start >= length {
            return Err(format!("{at}.space: start {start} is outside {name} of length {length}"));
        }
        Ok(Self { name, start, length })
    }

    pub(crate) fn to_json(&self) -> Value {
        genos_json::object([("name", string(self.name.clone())), ("start", genos_json::int(self.start.into())), ("length", genos_json::int(self.length.into()))])
    }
}

/// A slot on a weapon, body or equipment item and the per-item
/// overrides of this one owner.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slot {
    /// The slot's name in the main mesh document.
    pub name: String,
    /// Slots without a space are independent.
    pub space: Option<Space>,
    /// Any one of these mounts will do.
    pub accepts: Vec<Mount>,
    /// The attachment categories the slot takes; empty takes any.
    pub categories: Vec<String>,
    /// Items that match the mount and do not fit here (a clash the mount
    /// data cannot see), by item name.
    pub exclude: Vec<String>,
    /// Per-item placement corrections, metres from the slot's socket.
    pub fit: Vec<(String, [f64; 3])>,
}

/// One described item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub name: String,
    pub role: String,
    /// One line: what it is and what it is for.
    pub description: String,
    pub tags: Vec<String>,
    /// For an attachment: optic, sight, muzzle, grip, light, laser or mount.
    pub category: Option<String>,
    /// The family or library the item belongs to.
    pub family: Option<String>,
    /// The item's own files; the first is its main file.
    pub files: Vec<AssetRef>,
    /// The mounts the item provides (an attachment, a magazine, clothing).
    pub provides: Vec<Mount>,
    /// The slots the item has (a weapon, a character).
    pub slots: Vec<Slot>,
}

/// A parsed manifest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Manifest {
    pub key: Option<Key>,
    pub items: Vec<Item>,
    /// A library manifest's name; `None` for a one-item manifest.
    pub library: Option<String>,
}

fn texts(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map_or(&[][..], |l| l).iter().filter_map(Value::as_str).map(str::to_owned).collect()
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned).filter(|s| !s.trim().is_empty())
}

fn mounts(v: Option<&Value>, at: &str) -> Result<Vec<Mount>, String> {
    match v {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => list.iter().map(|m| Mount::from_json(m).map_err(|e| format!("{at}: {e}"))).collect(),
        Some(one) => Ok(vec![Mount::from_json(one).map_err(|e| format!("{at}: {e}"))?]),
    }
}

fn slot(v: &Value) -> Result<Slot, String> {
    let name = text(v, "name").ok_or("a slot needs a name")?;
    let at = format!("slots[{name}]");
    let fit = match v.get("fit") {
        Some(Value::Object(pairs)) => pairs
            .iter()
            .map(|(item, offset)| {
                let metres: Vec<f64> = offset.as_array().map_or(&[][..], |l| l).iter().filter_map(Value::as_f64).collect();
                match metres.as_slice() {
                    [right, up, forward] => Ok((item.clone(), [*right, *up, *forward])),
                    _ => Err(format!("{at}.fit[{item}] is [x, y, z] in metres")),
                }
            })
            .collect::<Result<Vec<_>, _>>()?,
        _ => Vec::new(),
    };
    let space = v.get("space").map(|s| Space::parse(s, &at)).transpose()?;
    let accepts = mounts(v.get("accepts"), &format!("{at}.accepts"))?;
    if space.is_some() && (accepts.is_empty() || accepts.iter().any(|m| m.span_param().is_none())) {
        return Err(format!("{at}.space requires mounts with a discrete footprint"));
    }
    Ok(Slot { space, accepts, categories: texts(v.get("categories")), exclude: texts(v.get("exclude")), fit, name })
}

fn item(v: &Value, library: Option<(&str, Option<&str>)>) -> Result<Item, String> {
    let name = text(v, "name").ok_or("an item needs a name")?;
    let files = match v.get("files") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(list)) => list.iter().enumerate().map(|(i, f)| AssetRef::from_json(f).map_err(|e| format!("{name}: files[{i}]: {e}"))).collect::<Result<_, _>>()?,
        Some(_) => return Err(format!("{name}: files is a list of references")),
    };
    let slots: Vec<Slot> = v.get("slots").and_then(Value::as_array).map_or(&[][..], |l| l).iter().map(slot).collect::<Result<_, _>>().map_err(|e| format!("{name}: {e}"))?;
    let mut lengths = std::collections::BTreeMap::new();
    for space in slots.iter().filter_map(|s| s.space.as_ref()) {
        if lengths.insert(&space.name, space.length).is_some_and(|n| n != space.length) {
            return Err(format!("{name}: inconsistent lengths for shared space {}", space.name));
        }
    }
    Ok(Item {
        role: text(v, "role").or_else(|| library.and_then(|(_, role)| role.map(str::to_owned))).unwrap_or_default(),
        description: text(v, "description").unwrap_or_default(),
        tags: texts(v.get("tags")),
        category: text(v, "category"),
        family: text(v, "family").or_else(|| library.map(|(lib, _)| lib.to_owned())),
        provides: mounts(v.get("provides"), &format!("{name}.provides"))?,
        files,
        slots,
        name,
    })
}

impl Manifest {
    /// # Errors
    /// The document is not a `genos-asset-manifest`, or a field has the wrong shape.
    pub fn from_json(doc: &Value) -> Result<Manifest, String> {
        if doc.get("format").and_then(Value::as_str) != Some(FORMAT) {
            return Err(format!("a manifest has format {FORMAT}"));
        }
        let key = text(doc, "key").map(|k| Key::parse(&k)).transpose()?;
        if let Some(list) = doc.get("items").and_then(Value::as_array) {
            let lib = text(doc, "name").ok_or("a library manifest needs a name")?;
            let role = text(doc, "role");
            let items = list.iter().map(|v| item(v, Some((&lib, role.as_deref())))).collect::<Result<_, _>>()?;
            return Ok(Manifest { key, items, library: Some(lib) });
        }
        Ok(Manifest { key, items: vec![item(doc, None)?], library: None })
    }

    /// The text of a one-item manifest, one field per line, as `new` writes it.
    #[must_use]
    pub fn item_text(key: &Key, item: &Item) -> String {
        let refs = |list: &[AssetRef]| array(list.iter().map(AssetRef::to_json).collect());
        let mut fields: Vec<(&str, Value)> = vec![
            ("format", string(FORMAT)),
            ("version", genos_json::int(VERSION)),
            ("key", string(key.as_str())),
            ("name", string(item.name.clone())),
            ("role", string(item.role.clone())),
            ("description", string(item.description.clone())),
            ("tags", array(item.tags.iter().cloned().map(string).collect())),
        ];
        if let Some(c) = &item.category {
            fields.push(("category", string(c.clone())));
        }
        if let Some(f) = &item.family {
            fields.push(("family", string(f.clone())));
        }
        fields.push(("files", refs(&item.files)));
        if !item.provides.is_empty() {
            fields.push(("provides", array(item.provides.iter().map(Mount::to_json).collect())));
        }
        if !item.slots.is_empty() {
            let slots = item
                .slots
                .iter()
                .map(|s| {
                    let mut pairs = vec![("name".to_owned(), string(s.name.clone())), ("accepts".to_owned(), array(s.accepts.iter().map(Mount::to_json).collect()))];
                    if let Some(space) = &s.space {
                        pairs.push(("space".to_owned(), space.to_json()));
                    }
                    if !s.categories.is_empty() {
                        pairs.push(("categories".to_owned(), array(s.categories.iter().cloned().map(string).collect())));
                    }
                    Value::Object(pairs)
                })
                .collect();
            fields.push(("slots", array(slots)));
        }
        let lines: Vec<String> = fields.into_iter().map(|(k, v)| format!("  \"{k}\": {}", encode(&v))).collect();
        format!("{{\n{}\n}}\n", lines.join(",\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_written_item_reads_back_the_same() {
        let key = Key::parse("0123456789abcdef").unwrap_or_else(|_| unreachable!());
        let written = Item {
            name: "elcan".into(),
            role: "attachment".into(),
            description: "A 1x/4x combat optic.".into(),
            tags: vec!["scope".into()],
            category: Some("optic".into()),
            family: None,
            files: vec![AssetRef::path("assets/attachments/optics/elcan/elcan.json")],
            provides: vec![Mount::parse("picatinny,rail_slots=5").unwrap_or_default()],
            slots: vec![Slot { name: "rail".into(), space: Some(Space { name: "top".into(), start: 1, length: 3 }), accepts: vec![Mount::parse("picatinny,rail_slots=2").unwrap_or_default()], categories: vec!["light".into()], ..Slot::default() }],
        };
        let text = Manifest::item_text(&key, &written);
        let read = genos_json::parse(&text).and_then(|v| Manifest::from_json(&v)).unwrap_or_default();
        assert_eq!(read.key, Some(key));
        assert_eq!(read.items, [written]);
    }

    #[test]
    fn a_library_item_takes_the_library_role_and_family() {
        let doc = r#"{"format":"genos-asset-manifest","version":1,"name":"materials","role":"material","items":[{"name":"brass","description":"Polished brass."}]}"#;
        let m = genos_json::parse(doc).and_then(|v| Manifest::from_json(&v)).unwrap_or_default();
        assert_eq!(m.library.as_deref(), Some("materials"));
        assert_eq!((m.items[0].role.as_str(), m.items[0].family.as_deref()), ("material", Some("materials")));
    }
}
