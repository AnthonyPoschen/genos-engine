//! Stable MCP ids identify solids across edits. Override ordinals are local
//! to a single saved draw list and must follow their object across deletion.
use super::text;
use crate::json::{array, object, string, Value};
use genos_scene::saved::{Overrides, SavedObjects, SavedSolid};
use genos_scene::{Scene, Vec3};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write;

const ID_MARKER: &str = "# genos-solid-ids";

pub(super) fn implicit_ids(count: usize, next: u64) -> bool {
    usize::try_from(next - 1) == Ok(count)
}

pub(super) fn id_line(line: &str) -> Option<&str> {
    line.trim_start()
        .strip_prefix(ID_MARKER)
        .filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
}

pub(super) fn saved_ids(
    text: &str,
    solids: &[SavedSolid],
) -> Result<Option<(Vec<u64>, u64)>, String> {
    let mut lines = text.lines().filter_map(id_line);
    let Some(line) = lines.next() else {
        return Ok(None);
    };
    let invalid = "invalid genos-solid-ids in scene";
    let mut words = line.split_whitespace();
    let next = words
        .next()
        .and_then(|word| word.parse().ok())
        .ok_or(invalid)?;
    let mut ids = Vec::with_capacity(solids.len());
    for solid in solids {
        let (handle, id) = words
            .next()
            .and_then(|word| word.split_once('='))
            .ok_or(invalid)?;
        let (index, generation) = solid.handle;
        if handle != format!("{index}:{generation}") {
            return Err("genos-solid-ids do not match the scene handles".into());
        }
        ids.push(id.parse().map_err(|_| invalid)?);
    }
    if words.next().is_some() || lines.next().is_some() {
        return Err(invalid.into());
    }
    Ok(Some((ids, next)))
}

#[derive(Clone, PartialEq)]
struct Row {
    solid: SavedSolid,
    values: BTreeMap<String, String>,
}

impl Row {
    fn new(solid: SavedSolid) -> Self {
        Self {
            solid,
            values: BTreeMap::new(),
        }
    }

    fn value(&self) -> Value {
        let saved = SavedObjects {
            solids: vec![self.solid.clone()],
            ..SavedObjects::default()
        };
        object([
            ("solid", string(&saved.lines()[0])),
            (
                "values",
                Value::Object(
                    self.values
                        .iter()
                        .map(|(k, v)| (k.clone(), string(v)))
                        .collect(),
                ),
            ),
        ])
    }

    fn restore(value: &Value) -> Result<Self, String> {
        let mut saved = SavedObjects::default();
        saved.push(
            "solid",
            &text(value, "solid")?
                .split_whitespace()
                .skip(1)
                .collect::<Vec<_>>(),
        )?;
        let mut result = Self::new(saved.solids.pop().ok_or("missing solid")?);
        let Some(Value::Object(fields)) = value.get("values") else {
            return Err("missing overrides".into());
        };
        for (key, value) in fields {
            result.values.insert(
                key.clone(),
                value.as_str().ok_or("invalid override")?.to_owned(),
            );
        }
        Ok(result)
    }

    fn changed(&self, other: &Self) -> BTreeSet<String> {
        let mut keys = BTreeSet::new();
        if self.solid.position.map(f32::to_bits) != other.solid.position.map(f32::to_bits) {
            keys.insert("position".into());
        }
        if self.solid.size.to_bits() != other.solid.size.to_bits() {
            keys.insert("size".into());
        }
        if self.solid.height.to_bits() != other.solid.height.to_bits() {
            keys.insert("height".into());
        }
        for key in self.values.keys().chain(other.values.keys()) {
            if self.values.get(key) != other.values.get(key) {
                keys.insert(match key.as_str() {
                    "x" | "y" | "z" => "position".into(),
                    _ => key.clone(),
                });
            }
        }
        keys
    }

    fn apply(&mut self, row: &Self, fields: &BTreeSet<String>) {
        for key in fields {
            let field = key.as_str();
            let keys = match field {
                "position" => {
                    self.solid.position = row.solid.position;
                    &["x", "y", "z"][..]
                }
                "size" => {
                    self.solid.size = row.solid.size;
                    &["size"][..]
                }
                "height" => {
                    self.solid.height = row.solid.height;
                    &["height"][..]
                }
                _ => std::slice::from_ref(&field),
            };
            for &name in keys {
                if let Some(value) = row.values.get(name) {
                    self.values.insert(name.into(), value.clone());
                } else {
                    self.values.remove(name);
                }
            }
        }
    }

    fn update(
        &mut self,
        old: Option<(&Scene, usize)>,
        after: &Scene,
        i: usize,
        label: Option<&str>,
    ) -> Result<(), String> {
        let solid = after.solid(i);
        let previous = old.map(|(s, k)| s.solid(k));
        if previous.is_none_or(|v| v.position != solid.position) {
            self.solid.position = [solid.position.x, solid.position.y, solid.position.z];
            for axis in ["x", "y", "z"] {
                self.values.remove(axis);
            }
        }
        if previous.is_none_or(|v| v.size.to_bits() != solid.size.to_bits()) {
            self.solid.size = solid.size;
            self.values.remove("size");
        }
        if previous.is_none_or(|v| v.height.to_bits() != solid.height.to_bits()) {
            self.solid.height = solid.height;
            self.values.remove("height");
        }
        let handle = after.solid_handle(i).ok_or("missing edited solid")?;
        let pose = after.local_transform(handle);
        let prior = old.map_or_else(genos_scene::LocalTransform::identity, |(s, _)| {
            s.local_transform(handle)
        });
        for (field, changed) in [
            ("rotation", pose.rotation != prior.rotation),
            (
                "color",
                solid.color.map(f32::to_bits)
                    != previous.map_or([1.; 3], |v| v.color).map(f32::to_bits),
            ),
            (
                "shape",
                solid.shape != previous.map_or(genos_scene::Shape::Square, |v| v.shape),
            ),
            (
                "absorption",
                solid.absorption.to_bits() != previous.map_or(0., |v| v.absorption).to_bits(),
            ),
        ] {
            if changed {
                self.values.insert(
                    field.into(),
                    after.get_field(handle, field).map_err(|e| e.to_string())?,
                );
            }
        }
        if prior.scale != pose.scale {
            let Vec3 { x, y, z } = pose.scale;
            for (key, next, prev) in [
                ("scale_x", x, prior.scale.x),
                ("scale_y", y, prior.scale.y),
                ("scale_z", z, prior.scale.z),
            ] {
                if next.to_bits() != prev.to_bits() {
                    self.values.insert(key.into(), next.to_string());
                }
            }
        }
        if let Some(name) = label {
            self.values.insert("name".into(), name.into());
        }
        Ok(())
    }
}

pub(super) struct Delta {
    pub target: String,
    pub fields: BTreeSet<String>,
    old: Option<Row>,
}
impl Delta {
    pub fn index(&self) -> Option<u32> {
        self.old.as_ref().map(|r| r.solid.handle.0)
    }

    pub fn value(&self) -> Value {
        object([
            ("target", string(&self.target)),
            ("fields", array(self.fields.iter().map(string).collect())),
            ("old", self.old.as_ref().map_or(Value::Null, Row::value)),
        ])
    }

    pub fn restore(value: &Value) -> Result<Self, String> {
        let old = value.get("old").ok_or("invalid solid undo")?;
        Ok(Self {
            target: text(value, "target")?.into(),
            fields: value
                .get("fields")
                .and_then(Value::as_array)
                .ok_or("missing undo fields")?
                .iter()
                .map(|v| v.as_str().map(String::from).ok_or("bad field"))
                .collect::<Result<_, _>>()?,
            old: if old.is_null() {
                None
            } else {
                Some(Row::restore(old)?)
            },
        })
    }
}

pub(super) struct Rows {
    items: BTreeMap<u64, Row>,
    pub next: u64,
    extra: Overrides,
}

fn id(target: &str) -> Result<u64, String> {
    target
        .strip_prefix("solid:")
        .and_then(|t| t.parse().ok())
        .ok_or_else(|| "invalid solid id".into())
}

impl Rows {
    pub fn load(
        solids: &[SavedSolid],
        overrides: &Overrides,
        (ids, next): (Vec<u64>, u64),
    ) -> Result<Self, String> {
        let mut items: BTreeMap<_, _> = ids
            .iter()
            .copied()
            .zip(solids.iter().cloned().map(Row::new))
            .collect();
        let mut extra = Overrides::default();
        for line in overrides.lines() {
            let words = line.split_whitespace().skip(1).collect::<Vec<_>>();
            if let ["solid", index, key, rest @ ..] = words.as_slice() {
                if let Some(row) = index
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| ids.get(n))
                    .and_then(|key| items.get_mut(key))
                {
                    row.values.insert((*key).to_string(), rest.join(" "));
                    continue;
                }
            }
            extra.push(&words)?;
        }
        Ok(Self { items, next, extra })
    }

    pub fn ids(&self) -> Vec<u64> {
        self.items.keys().copied().collect()
    }

    pub fn append_ids(&self, text: &mut String) -> Result<(), String> {
        if implicit_ids(self.items.len(), self.next) {
            return Ok(());
        }
        if !text.ends_with('\n') {
            text.push('\n');
        }
        let error = "could not format genos-solid-ids";
        write!(text, "{ID_MARKER} {}", self.next).map_err(|_| error)?;
        for (id, row) in &self.items {
            let (index, generation) = row.solid.handle;
            write!(text, " {index}:{generation}={id}").map_err(|_| error)?;
        }
        text.push('\n');
        Ok(())
    }

    pub fn solids(&self) -> SavedObjects {
        SavedObjects {
            solids: self.items.values().map(|r| r.solid.clone()).collect(),
            ..SavedObjects::default()
        }
    }

    pub fn overrides(&self) -> Result<Overrides, String> {
        let mut edits = self.extra.clone();
        for (i, row) in self.items.values().enumerate() {
            for (key, value) in &row.values {
                let index = i.to_string();
                let mut words = vec!["solid", &index, key];
                words.extend(value.split_whitespace());
                edits.push(&words)?;
            }
        }
        Ok(edits)
    }

    pub fn diff(&self, new: &Self) -> Vec<Delta> {
        let ids: BTreeSet<_> = self.items.keys().chain(new.items.keys()).collect();
        let mut changes = Vec::new();
        for id in ids {
            let old = self.items.get(id);
            let next = new.items.get(id);
            if old == next {
                continue;
            }
            let fields = match (old, next) {
                (Some(a), Some(b)) => a.changed(b),
                _ => BTreeSet::new(),
            };
            changes.push(Delta {
                target: format!("solid:{id}"),
                old: old.cloned(),
                fields,
            });
        }
        changes
    }

    pub fn undo(&mut self, changes: &[Delta]) -> Result<(), String> {
        for edit in changes {
            let key = id(&edit.target)?;
            match &edit.old {
                None => {
                    self.items.remove(&key).ok_or("deleted solid")?;
                }
                Some(row) if edit.fields.is_empty() => self.insert(&edit.target, row.clone())?,
                Some(row) => self
                    .items
                    .get_mut(&key)
                    .ok_or("missing solid")?
                    .apply(row, &edit.fields),
            }
        }
        Ok(())
    }

    fn insert(&mut self, target: &str, row: Row) -> Result<(), String> {
        if self
            .items
            .values()
            .any(|r| r.solid.handle.0 == row.solid.handle.0)
            || self.items.insert(id(target)?, row).is_some()
        {
            return Err("solid index already taken".into());
        }
        Ok(())
    }

    pub fn restore_spawn(&mut self, target: &str, solid: SavedSolid) -> Result<(), String> {
        self.insert(target, Row::new(solid))
    }

    pub fn remove(&mut self, target: &str) -> Result<(), String> {
        self.items.remove(&id(target)?).ok_or("missing solid")?;
        Ok(())
    }

    pub fn update(
        &mut self,
        before: &Scene,
        after: &Scene,
        changes: &Overrides,
        reserved: impl Iterator<Item = u32>,
    ) -> Result<(), String> {
        let ids = self.ids();
        let names = changes.instance_names(after).collect::<BTreeMap<_, _>>();
        let indices: BTreeMap<_, _> = (0..before.solid_len())
            .filter_map(|i| before.solid_handle(i).map(|h| (h, i)))
            .collect();
        let mut used: HashSet<_> = self.items.values().map(|r| r.solid.handle.0).collect();
        let mut reserved = reserved.fuse();
        let mut rows = BTreeMap::new();
        let mut free = 1..=u32::MAX;
        for i in 0..after.solid_len() {
            let h = after.solid_handle(i).ok_or("missing solid")?;
            let old = indices.get(&h).copied();
            let (key, mut row) = if let Some(index) = old {
                let key = *ids.get(index).ok_or("missing stable id")?;
                (
                    key,
                    self.items.remove(&key).ok_or("missing original solid")?,
                )
            } else {
                let key = self.next;
                self.next = self.next.checked_add(1).ok_or("id exhausted")?;
                used.extend(reserved.by_ref());
                let slot = free
                    .find(|v| used.insert(*v))
                    .ok_or("no free solid index")?;
                (
                    key,
                    Row::new(SavedSolid {
                        handle: (slot, 1),
                        position: [0.; 3],
                        yaw: 0.,
                        size: 1.,
                        height: 1.,
                    }),
                )
            };
            let label = names.get(&h).copied();
            row.update(old.map(|index| (before, index)), after, i, label)?;
            rows.insert(key, row);
        }
        self.items = rows;
        Ok(())
    }
}
