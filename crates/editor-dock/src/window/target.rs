//! One predicate for tool offers, inspector rows and workspace controls.
//! Project solid IDs survive compaction. A native slot alone does not.
use super::Editor;
use genos_json::Value;
use genos_scene::SceneHandle;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Target {
    pub kind: Option<String>,
    scene: Option<String>,
    objects: BTreeSet<String>,
    labels: Labels,
}

#[derive(Default)]
struct Labels {
    groups: BTreeSet<String>,
    tags: BTreeSet<String>,
    components: BTreeSet<String>,
}

#[derive(Default)]
pub(super) struct Objects(BTreeMap<String, BTreeMap<String, Labels>>);

fn entries(v: &Value) -> Result<&[(String, Value)], String> {
    let Value::Object(pairs) = v else {
        return Err("expected a target configuration object".into());
    };
    Ok(pairs)
}

fn name(s: &str) -> Result<&str, String> {
    if s.trim() != s || s.is_empty() || s.chars().count() > 128 || s.contains(char::is_control) {
        return Err("expected 1–128 characters without outer spaces or control characters".into());
    }
    Ok(s)
}

fn scene_name(s: &str) -> Result<&str, String> {
    if s.trim().is_empty() || s.chars().any(char::is_control) || s.len() > 160 {
        return Err("expected a nonempty scene name up to 160 bytes".into());
    }
    Ok(s)
}

fn text(value: &Value) -> Result<&str, String> {
    name(value.as_str().ok_or("expected a target string")?)
}

fn kind(s: &str) -> Result<&str, String> {
    match s {
        "solid" | "light" | "model" | "wall" | "floor" => Ok(s),
        _ => Err(format!("unknown target kind {s}")),
    }
}

fn check_handle(s: &str) -> Result<(), String> {
    let Some((k, id)) = s.split_once(':') else {
        return Err(format!(
            "expected a stable object handle such as solid:1, got {s}"
        ));
    };
    kind(k)?;
    if k == "solid" && !id.starts_with('0') && id.parse::<u64>().is_ok_and(|n| n.to_string() == id)
    {
        return Ok(());
    }
    if let Some((i, g)) = id.split_once(':') {
        if i.parse::<u32>().is_ok_and(|n| n.to_string() == i)
            && g.parse::<u32>().is_ok_and(|n| n > 0 && n.to_string() == g)
        {
            return Ok(());
        }
    }
    Err(format!("invalid object handle {s}"))
}

fn names(v: &Value, key: &str) -> Result<BTreeSet<String>, String> {
    let mut values = BTreeSet::new();
    if let Some(items) = v.get(key) {
        for item in items
            .as_array()
            .filter(|a| (1..=64).contains(&a.len()))
            .ok_or_else(|| format!("{key} needs 1 to 64 entries"))?
        {
            if !values.insert(text(item)?.to_owned()) {
                return Err(format!("duplicate {key} entry"));
            }
        }
    }
    Ok(values)
}

impl Labels {
    fn parse(v: &Value) -> Result<Self, String> {
        Ok(Self {
            groups: names(v, "groups")?,
            tags: names(v, "tags")?,
            components: names(v, "components")?,
        })
    }

    fn empty(&self) -> bool {
        self.groups.is_empty() && self.tags.is_empty() && self.components.is_empty()
    }

    fn matches(&self, actual: &Self) -> bool {
        (self.groups.is_empty() || !self.groups.is_disjoint(&actual.groups))
            && self.tags.is_subset(&actual.tags)
            && self.components.is_subset(&actual.components)
    }
}

impl Objects {
    pub fn parse(input: Option<&Value>) -> Result<Self, String> {
        let mut scenes = Self::default();
        if let Some(input) = input {
            for (scene, values) in entries(input)? {
                let mut members = BTreeMap::new();
                for (id, labels) in entries(values)? {
                    check_handle(id)?;
                    for (key, _) in entries(labels)? {
                        if !matches!(key.as_str(), "groups" | "tags" | "components") {
                            return Err(format!("unexpected object label {key}"));
                        }
                    }
                    members.insert(id.clone(), Labels::parse(labels)?);
                }
                scenes.0.insert(scene_name(scene)?.to_owned(), members);
            }
        }
        Ok(scenes)
    }
}

impl Target {
    pub fn parse(input: Option<&Value>) -> Result<Self, String> {
        let Some(v) = input else {
            return Ok(Self::default());
        };
        for (key, _) in entries(v)? {
            if !matches!(
                key.as_str(),
                "scene" | "kind" | "objects" | "groups" | "tags" | "components"
            ) {
                return Err(format!("unknown target condition {key}"));
            }
        }
        let objects = names(v, "objects")?;
        let scene = v
            .get("scene")
            .map(|v| scene_name(v.as_str().ok_or("expected a scene name")?))
            .transpose()?
            .map(str::to_owned);
        let kind = v
            .get("kind")
            .map(|k| kind(text(k)?))
            .transpose()?
            .map(str::to_owned);
        if !objects.is_empty() && scene.is_none() {
            return Err("when.objects requires when.scene".into());
        }
        for id in &objects {
            check_handle(id)?;
        }
        Ok(Self {
            kind,
            scene,
            objects,
            labels: Labels::parse(v)?,
        })
    }

    pub fn matches(&self, editor: &Editor, handle: Option<SceneHandle>) -> bool {
        self.matches_row(editor, handle, editor.kind_of(handle))
    }

    pub fn matches_row(
        &self,
        editor: &Editor,
        handle: Option<SceneHandle>,
        kind: Option<&str>,
    ) -> bool {
        if self
            .scene
            .as_deref()
            .is_some_and(|s| s != editor.scene_name())
            || self.kind.as_deref().is_some_and(|k| Some(k) != kind)
        {
            return false;
        }
        if self.objects.is_empty() && self.labels.empty() {
            return true;
        }
        let Some(h) = handle else { return false };
        let Some(kind) = kind else {
            return false;
        };
        let id = editor.row_id(h, kind);
        if !self.objects.is_empty() && !self.objects.contains(&id) {
            return false;
        }
        self.labels.empty()
            || editor
                .custom
                .layout
                .objects
                .0
                .get(editor.scene_name())
                .and_then(|rows| rows.get(&id))
                .is_some_and(|labels| self.labels.matches(labels))
    }
}

impl Editor {
    /// Associate native solid slots with the current project snapshot.
    pub fn set_solid_ids(&mut self, ids: &[u64]) {
        self.tools.solid_ids = ids
            .iter()
            .enumerate()
            .filter_map(|(index, id)| {
                self.scene
                    .solid_handle(index)
                    .map(|h| ((h.index(), h.generation()), *id))
            })
            .collect();
    }

    pub(super) fn target_id(&self, h: SceneHandle) -> Option<String> {
        Some(self.row_id(h, self.kind_of(Some(h))?))
    }

    pub(super) fn row_id(&self, h: SceneHandle, kind: &str) -> String {
        if let Some(id) = self.tools.solid_ids.get(&(h.index(), h.generation())) {
            return format!("solid:{id}");
        }
        format!("{kind}:{}:{}", h.index(), h.generation())
    }
}
