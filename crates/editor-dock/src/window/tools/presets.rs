//! Presets live in the same validated layers as the rest of the inspector.
//! Resolve membership when opening a preview and freeze it for that interaction.
use super::{keys, label, list, text, Editor, Slider, Tool, MAX_LABEL, MAX_SLIDERS, MAX_TARGETS};
use crate::window::target::Target;
use genos_json::{array, bool as flag, object, string, Value};
use genos_scene::SceneHandle;

pub(in crate::window) struct Template {
    pub(super) name: String,
    target: Target,
    sliders: Vec<Slider>,
    enabled: bool,
}

pub(super) fn sliders(input: &Value) -> Result<Vec<Slider>, String> {
    let mut result = Vec::new();
    for item in list(input, "sliders", MAX_SLIDERS)? {
        let slider = Slider::parse(item)?;
        if result
            .iter()
            .any(|s: &Slider| s.field == slider.field || s.label == slider.label)
        {
            return Err("repeated slider field or label".into());
        }
        result.push(slider);
    }
    Ok(result)
}

pub(in crate::window) fn templates(value: Option<&Value>) -> Result<Vec<Template>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let Value::Object(entries) = value else {
        return Err("tools must be a map of named presets".into());
    };
    if entries.len() > 64 {
        return Err("at most 64 tool presets".into());
    }
    entries
        .iter()
        .map(|(name, definition)| {
            keys(definition, &["when", "sliders", "enabled"])?;
            if name.trim().is_empty()
                || name.trim() != name
                || name.chars().count() > MAX_LABEL
                || name.contains(char::is_control)
            {
                return Err("invalid tool preset name".into());
            }
            let when = definition
                .get("when")
                .ok_or_else(|| format!("{name} needs a when selector"))?;
            if !matches!(when, Value::Object(fields) if fields.iter().any(|(k,_)| k != "scene")) {
                return Err("specify a kind, objects, groups, tags or components in when".into());
            }
            let target = Target::parse(Some(when))?;
            let sliders = sliders(definition)?;
            if let Some(kind) = &target.kind {
                if let Some(slider) = sliders.iter().find(|s| !s.supports(kind)) {
                    return Err(format!("{} is unavailable on {kind}", slider.field));
                }
            }
            let enabled = definition
                .get("enabled")
                .map_or(Ok(true), |v| v.as_bool().ok_or("enabled must be boolean"))?;
            Ok(Template {
                name: name.clone(),
                target,
                sliders,
                enabled,
            })
        })
        .collect()
}

impl Slider {
    fn supports(&self, kind: &str) -> bool {
        match self.field.as_str() {
            "brightness" | "warmth" => kind == "light",
            "size" => kind == "solid",
            "height" | "absorption" => matches!(kind, "solid" | "wall"),
            "base" => kind == "wall",
            "half_x" | "half_z" => matches!(kind, "wall" | "floor"),
            "x" | "y" | "z" => true,
            _ => false,
        }
    }
}

impl Template {
    pub(super) fn matches(&self, editor: &Editor, h: SceneHandle) -> bool {
        self.enabled
            && editor
                .kind_of(Some(h))
                .is_some_and(|kind| self.matches_row(editor, h, kind))
    }

    fn matches_row(&self, editor: &Editor, h: SceneHandle, kind: &str) -> bool {
        self.sliders.iter().all(|s| s.supports(kind))
            && self.target.matches_row(editor, Some(h), Some(kind))
    }

    pub(super) fn resolve(&self, editor: &Editor, primary: SceneHandle) -> Tool {
        let mut targets: Vec<_> = editor
            .rows
            .iter()
            .filter(|r| self.matches_row(editor, r.handle, r.kind))
            .take(MAX_TARGETS + 1)
            .map(|r| r.handle)
            .collect();
        // Never offer an "All" button that silently edits a truncated set.
        if targets.len() > MAX_TARGETS {
            targets = vec![primary];
        }
        Tool {
            name: self.name.clone(),
            targets,
            sliders: self.sliders.clone(),
            pinned: true,
        }
    }

    pub(super) fn describe(&self) -> Value {
        object([
            ("name", string(&self.name)),
            ("enabled", flag(self.enabled)),
            (
                "sliders",
                array(self.sliders.iter().map(|s| s.json(false)).collect()),
            ),
        ])
    }
}

impl Editor {
    pub(super) fn preset(&self, name: &str) -> Option<&Template> {
        self.custom.layout.tools.iter().find(|p| p.name == name)
    }

    pub(super) fn add_preset(&mut self, input: &Value) -> Result<(), String> {
        let name = label(input, "name")?;
        if input.get("targets").is_some() == input.get("when").is_some() {
            return Err("provide either targets or when".into());
        }
        let when = if let Some(when) = input.get("when") {
            when.clone()
        } else {
            let tool = self.explicit_tool(input, name.clone())?;
            let ids = tool
                .targets
                .into_iter()
                .map(|h| {
                    self.target_id(h)
                        .map(string)
                        .ok_or("cannot identify the object")
                })
                .collect::<Result<Vec<_>, _>>()?;
            object([
                ("scene", string(self.scene_name())),
                ("objects", array(ids)),
            ])
        };
        let definition = object([
            ("when", when),
            (
                "sliders",
                input.get("sliders").ok_or("provide sliders")?.clone(),
            ),
            (
                "enabled",
                input.get("enabled").cloned().unwrap_or_else(|| flag(true)),
            ),
        ]);
        let scope = if input.get("scope").is_some() {
            text(input, "scope")?
        } else {
            "session"
        };
        let patch = object([("tools", object([(name.as_str(), definition)]))]);
        self.ui_call(&object([
            ("action", string("apply")),
            ("scope", string(scope)),
            ("patch", patch),
        ]))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
