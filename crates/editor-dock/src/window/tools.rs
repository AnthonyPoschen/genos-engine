//! Each completed adjustment can be saved. The whole tool session forms one undo step.

use genos_json::{array, float, object, string, Value};
use genos_scene::{Scene, SceneHandle};

use super::tuning::Tuned;
use super::{field_value, handle_from_id, px, Editor, FieldValue, FieldWrite, Step};

const MAX_TOOLS_PER_OBJECT: usize = 8;
const MAX_TARGETS: usize = 64;
const MAX_SLIDERS: usize = 4;
const MAX_LABEL: usize = 40;

pub(super) const LIGHT_SETTINGS: &str = "Light settings";

/// Built-in actions never consume an agent registration or share its lifetime.
#[derive(Clone, Debug)]
pub(super) enum ToolChoice {
    LightSettings,
    Agent(String),
}

impl ToolChoice {
    pub(super) fn built_in(&self) -> bool {
        matches!(self, Self::LightSettings)
    }

    pub(super) fn label(&self) -> &str {
        match self {
            Self::LightSettings => LIGHT_SETTINGS,
            Self::Agent(name) => name,
        }
    }
}

mod light;
mod presets;
pub(super) use light::LightMode;
pub(super) use presets::{templates, Template};

#[derive(Default)]
pub(super) struct Tools {
    pub(super) solid_ids: std::collections::BTreeMap<(u32, u32), u64>,
    pub(super) lights: std::collections::BTreeMap<SceneHandle, light::Controls>,
    registered: Vec<Tool>,
    pub(super) panels: Vec<super::workspace::pins::Panel>,
    active: Option<Active>,
}

struct Tool {
    name: String,
    targets: Vec<SceneHandle>,
    sliders: Vec<Slider>,
    pinned: bool,
}

struct Active {
    primary: SceneHandle,
    originals: Vec<Tuned>,
    committed: Vec<String>,
    writes: Vec<FieldWrite>,
    preview: Preview,
}

#[derive(Clone)]
pub(super) struct Preview {
    pub(super) choice: ToolChoice,
    pub(super) object: String,
    pub(super) count: usize,
    pub(super) all: bool,
    pub(super) before: bool,
    // Only one-shot offers have a mutable pin.
    pub(super) pin: Option<bool>,
    pub(super) sliders: Vec<Slider>,
    // Pinned sliders stay relative to their starting color across undoable gestures.
    basis: Option<FieldValue>,
}

#[derive(Clone)]
pub(super) struct Slider {
    pub(super) label: String,
    pub(super) field: String,
    pub(super) min: f64,
    pub(super) max: f64,
    pub(super) value: f64,
    edited: bool,
}

fn keys(input: &Value, allowed: &[&str]) -> Result<(), String> {
    let Value::Object(entries) = input else {
        return Err("expected a tool, target or slider object".into());
    };
    for (index, (key, _)) in entries.iter().enumerate() {
        if !allowed.contains(&key.as_str()) || entries[..index].iter().any(|(name, _)| name == key)
        {
            return Err(format!("unexpected or repeated key {key}"));
        }
    }
    Ok(())
}

fn text<'a>(input: &'a Value, key: &str) -> Result<&'a str, String> {
    input
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty() && !s.contains(char::is_control))
        .ok_or_else(|| format!("expected a nonempty {key}"))
}

fn label(input: &Value, key: &str) -> Result<String, String> {
    let name = text(input, key)?;
    if name.trim() != name || name.chars().count() > MAX_LABEL {
        return Err(format!(
            "{key} needs at most {MAX_LABEL} characters and no outer spaces"
        ));
    }
    Ok(name.to_string())
}

fn list<'a>(input: &'a Value, key: &str, limit: usize) -> Result<&'a [Value], String> {
    input
        .get(key)
        .and_then(Value::as_array)
        .filter(|items| (1..=limit).contains(&items.len()))
        .ok_or_else(|| format!("{key} needs 1 to {limit} entries"))
}

fn overlaps(tuned: &Tuned, handle: SceneHandle, field: &str) -> bool {
    let pose = |key: &str| matches!(key, "x" | "y" | "z" | "rotation" | "scale");
    tuned.handle == handle && (tuned.field == field || (pose(&tuned.field) && pose(field)))
}

fn id(handle: SceneHandle) -> Value {
    string(format!("{}:{}", handle.index(), handle.generation()))
}

impl Tools {
    pub(super) fn active(&self) -> bool {
        self.active.is_some()
    }

    fn session(&self) -> Result<&Active, String> {
        self.active
            .as_ref()
            .ok_or_else(|| "no open tool preview".into())
    }
}

impl Slider {
    fn parse(input: &Value) -> Result<Self, String> {
        keys(input, &["label", "field", "min", "max"])?;
        let field = text(input, "field")?;
        let bound = |key| {
            input
                .get(key)
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("{field} needs a finite {key}"))
        };
        let min = bound("min")?;
        let max = bound("max")?;
        if px(min)? >= px(max)? {
            return Err(format!("{field} needs min < max in scene units"));
        }
        let value = match field {
            "brightness" if min >= 0.0 && max <= 4.0 && (min..=max).contains(&1.0) => 1.0,
            "warmth" if min >= 0.0 && max <= 1.0 && (min..=max).contains(&0.5) => 0.5,
            "brightness" => {
                return Err("brightness needs a range within 0 to 4 that includes 1".into())
            }
            "warmth" => return Err("warmth needs a range within 0 to 1 that includes 0.5".into()),
            "x" | "y" | "z" | "height" | "base" | "size" | "half_x" | "half_z" | "absorption" => {
                min
            }
            _ => return Err(format!("{field} is not a supported tool field")),
        };
        Ok(Self {
            label: label(input, "label")?,
            field: field.into(),
            min,
            max,
            value,
            edited: false,
        })
    }

    fn json(&self, preview: bool) -> Value {
        let mut fields = vec![
            ("label".into(), string(&self.label)),
            ("field".into(), string(&self.field)),
            ("min".into(), float(self.min)),
            ("max".into(), float(self.max)),
        ];
        if preview {
            fields.push(("value".into(), float(self.value)));
            fields.push(("edited".into(), genos_json::bool(self.edited)));
        }
        Value::Object(fields)
    }
}

fn black_light(original: &FieldValue) -> bool {
    matches!(original, FieldValue::Color(bits) if bits.iter().all(|&channel| f32::from_bits(channel) == 0.0))
}

impl Preview {
    fn change(&self, tuned: &Tuned) -> Result<Option<String>, String> {
        let edited = |field: &str| {
            self.sliders
                .iter()
                .find(|s| s.edited && s.field == field)
                .map(|s| s.value)
        };
        let original = self.basis.unwrap_or(tuned.original);
        let FieldValue::Color(bits) = original else {
            return Ok(edited(&tuned.field).map(|n| n.to_string()));
        };
        // A completely dark light has no hue to multiply. Start the built-in
        // control at zero and let the user bring it back from neutral white.
        let off = self.choice.built_in() && black_light(&original);
        let brightness = px(edited("brightness").unwrap_or(if off { 0.0 } else { 1.0 }))?;
        let warmth = px(edited("warmth").unwrap_or(0.5))?;
        let base = if off { [1.0; 3] } else { bits.map(f32::from_bits) };
        let [r, g, b] = base.map(|channel| channel * brightness);
        let red = r * (0.5 + warmth);
        let blue = b * (1.5 - warmth);
        if ![red, g, blue].into_iter().all(f32::is_finite) {
            return Err("light color is outside the scene range".into());
        }
        Ok(Some(format!("{red} {g} {blue}")))
    }
}

impl Tool {
    fn light_settings(handle: SceneHandle) -> Self {
        let control = |field: &str, label: &str, max, value| Slider {
            label: label.into(),
            field: field.into(),
            min: 0.0,
            max,
            value,
            edited: false,
        };
        Self {
            name: LIGHT_SETTINGS.into(),
            targets: vec![handle],
            sliders: vec![
                control("brightness", "Brightness", 4.0, 1.0),
                control("warmth", "Warmth", 1.0, 0.5),
            ],
            pinned: false,
        }
    }

    fn live(&self, scene: &Scene) -> bool {
        self.targets.iter().all(|h| scene.object_world().alive(*h))
    }

    fn matches(&self, editor: &Editor, handle: SceneHandle) -> bool {
        self.targets.contains(&handle) && self.live(&editor.scene)
    }

    fn snapshot(&self, editor: &Editor) -> Result<Vec<Tuned>, String> {
        let mut originals = Vec::new();
        for handle in &self.targets {
            let mut color = false;
            for slider in &self.sliders {
                if matches!(slider.field.as_str(), "brightness" | "warmth") {
                    if editor.kind_of(Some(*handle)) != Some("light") {
                        return Err(format!("{} needs a light", slider.field));
                    }
                    if !color {
                        originals.push(Tuned::snapshot(editor, *handle, "color")?);
                        color = true;
                    }
                    continue;
                }
                let tuned = Tuned::snapshot(editor, *handle, &slider.field)?;
                let value = tuned
                    .original_text
                    .parse::<f64>()
                    .map_err(|_| format!("{} is not numeric", slider.field))?;
                if !(slider.min..=slider.max).contains(&value) {
                    return Err(format!(
                        "{} of {} is outside the slider range",
                        slider.field,
                        editor.row_name(*handle)?
                    ));
                }
                originals.push(tuned);
            }
        }
        Ok(originals)
    }

    fn json(&self, editor: &Editor) -> Value {
        let targets = self
            .targets
            .iter()
            .map(|handle| {
                object([
                    ("id", id(*handle)),
                    (
                        "handle",
                        editor.target_id(*handle).map_or(Value::Null, string),
                    ),
                    ("name", editor.row_name(*handle).map_or(Value::Null, string)),
                    (
                        "kind",
                        editor.kind_of(Some(*handle)).map_or(Value::Null, string),
                    ),
                ])
            })
            .collect();
        object([
            ("name", string(&self.name)),
            ("targets", array(targets)),
            (
                "sliders",
                array(self.sliders.iter().map(|s| s.json(false)).collect()),
            ),
            ("pinned", genos_json::bool(self.pinned)),
        ])
    }
}

impl Editor {
    fn tool_target(&self, target: &Value) -> Result<SceneHandle, String> {
        if target.get("handle").is_some() {
            keys(target, &["handle"])?;
            let id = text(target, "handle")?;
            return self
                .rows
                .iter()
                .find(|r| self.row_id(r.handle, r.kind) == id)
                .map(|r| r.handle)
                .ok_or_else(|| format!("unknown object {id}"));
        }
        if target.get("id").is_some() {
            keys(target, &["kind", "id"])?;
            let handle = handle_from_id(text(target, "id")?)?;
            if self.kind_of(Some(handle)) != Some(text(target, "kind")?) {
                return Err("tool target is stale or has the wrong kind".into());
            }
            return Ok(handle);
        }
        keys(target, &["name"])?;
        let name = text(target, "name")?;
        let mut hits = self.rows.iter().filter(|row| row.name == name);
        let row = hits
            .next()
            .ok_or_else(|| format!("no object named {name}"))?;
        if hits.next().is_some() {
            return Err(format!(
                "more than one object named {name}, use kind and id"
            ));
        }
        Ok(row.handle)
    }

    pub(super) fn offer_exists(&self, name: &str) -> bool {
        self.tools
            .registered
            .iter()
            .any(|tool| tool.name == name && tool.live(&self.scene))
    }

    pub(super) fn register_tool(&mut self, input: &Value) -> Result<(), String> {
        keys(
            input,
            &[
                "scene", "name", "targets", "sliders", "scope", "when", "enabled",
            ],
        )?;
        if input
            .get("scene")
            .is_some_and(|scene| scene.as_str() != Some(self.scene_name()))
        {
            return Err(format!("tool scene does not match {}", self.scene_name()));
        }
        let name = label(input, "name")?;
        if self.preset(&name).is_some() || self.offer_exists(&name) {
            return Err(format!("tool {name} already exists"));
        }
        if ["scope", "when", "enabled"]
            .iter()
            .any(|key| input.get(key).is_some())
        {
            return self.add_preset(input);
        }
        let tool = self.explicit_tool(input, name)?;
        self.tools.registered.retain(|t| t.live(&self.scene));
        self.tools.registered.push(tool);
        Ok(())
    }

    fn explicit_tool(&self, input: &Value, name: String) -> Result<Tool, String> {
        let mut targets = Vec::new();
        for item in list(input, "targets", MAX_TARGETS)? {
            let handle = self.tool_target(item)?;
            if targets.contains(&handle) {
                return Err("repeated tool target".into());
            }
            if self
                .tools
                .registered
                .iter()
                .filter(|tool| tool.matches(self, handle))
                .count()
                >= MAX_TOOLS_PER_OBJECT
            {
                return Err(format!(
                    "an object can have at most {MAX_TOOLS_PER_OBJECT} tools"
                ));
            }
            targets.push(handle);
        }
        let sliders = presets::sliders(input)?;
        let tool = Tool {
            name,
            targets,
            sliders,
            pinned: false,
        };
        tool.snapshot(self)?;
        Ok(tool)
    }

    fn matching_tools(&self, handle: Option<SceneHandle>) -> Vec<String> {
        let Some(primary) = handle else {
            return Vec::new();
        };
        self.tools
            .registered
            .iter()
            .filter(|tool| tool.matches(self, primary))
            .map(|tool| tool.name.clone())
            .chain(
                self.custom
                    .layout
                    .tools
                    .iter()
                    .filter(|t| t.matches(self, primary))
                    .map(|t| t.name.clone()),
            )
            .collect()
    }

    pub(super) fn light_selected(&self) -> bool {
        self.kind_of(self.selection) == Some("light")
    }

    pub(super) fn selection_tools(&self) -> Vec<ToolChoice> {
        self.tools_for(self.selection)
    }

    pub(super) fn tools_for(&self, handle: Option<SceneHandle>) -> Vec<ToolChoice> {
        self.matching_tools(handle).into_iter().map(ToolChoice::Agent).collect()
    }

    pub(super) fn open_tool(&mut self, choice: &ToolChoice) -> Result<(), String> {
        if self.tools.active() {
            return Err("keep or discard the tool preview first".into());
        }
        let primary = self.selection.ok_or("select a tool target first")?;
        let resolved;
        let mut preset = false;
        let tool = match choice {
            ToolChoice::LightSettings => {
                resolved = Tool::light_settings(primary);
                &resolved
            }
            ToolChoice::Agent(name) => {
                if let Some(definition) = self.preset(name).filter(|t| t.matches(self, primary)) {
                    resolved = definition.resolve(self, primary);
                    preset = true;
                    &resolved
                } else {
                    self.tools
                        .registered
                        .iter()
                        .find(|tool| tool.name == *name && tool.matches(self, primary))
                        .ok_or_else(|| format!("tool {name} is unavailable for this selection"))?
                }
            }
        };
        let originals = tool.snapshot(self)?;
        for session in &self.tuning {
            if session
                .values()
                .iter()
                .any(|v| originals.iter().any(|t| overlaps(t, v.handle, &v.field)))
            {
                return Err(format!("close tuning session {} first", session.name()));
            }
        }
        let mut sliders = tool.sliders.clone();
        for slider in &mut sliders {
            if choice.built_in() && slider.field == "brightness" && originals.iter().any(|t| black_light(&t.original)) {
                slider.value = 0.0;
            }
            if let Some(tuned) = originals
                .iter()
                .find(|t| t.handle == primary && t.field == slider.field)
            {
                slider.value = tuned
                    .original_text
                    .parse()
                    .map_err(|_| "expected a numeric slider")?;
            }
        }
        let preview = Preview {
            choice: choice.clone(),
            object: self.row_name(primary)?,
            count: tool.targets.len(),
            all: false,
            before: false,
            pin: (!preset).then_some(tool.pinned),
            basis: None,
            sliders,
        };
        self.tools.active = Some(Active {
            primary,
            committed: originals.iter().map(|t| t.original_text.clone()).collect(),
            originals,
            writes: Vec::new(),
            preview,
        });
        Ok(())
    }

    pub(super) fn light_controls(&self, handle: SceneHandle) -> Preview {
        let mut light = Tool::light_settings(handle);
        if field_value(&self.scene, handle, "color").is_ok_and(|v| black_light(&v)) {
            light.sliders[0].value = 0.;
        }
        Preview {
            choice: ToolChoice::LightSettings,
            object: self.row_name(handle).unwrap_or_default(),
            count: 1,
            all: false,
            before: false,
            pin: None,
            basis: None,
            sliders: light.sliders,
        }
    }

    pub(super) fn keep_light(&mut self) -> Result<Preview, String> {
        let active = self.tools.session()?;
        let mut controls = active.preview.clone();
        controls.before = false;
        controls.basis = controls.basis.or_else(|| active.originals.first().map(|v| v.original));
        self.finish_tool(true)?;
        Ok(controls)
    }

    pub(super) fn tool_preview(&self) -> Option<Preview> {
        self.tools.active.as_ref().map(|a| a.preview.clone())
    }

    pub(super) fn check_tool_edit(&self, handle: SceneHandle, field: &str) -> Result<(), String> {
        if self
            .tools
            .active
            .as_ref()
            .is_some_and(|a| a.originals.iter().any(|v| overlaps(v, handle, field)))
        {
            return Err(format!(
                "keep or discard the tool preview before editing {field}"
            ));
        }
        Ok(())
    }

    fn update_preview(&mut self, preview: Preview) -> Result<(), String> {
        let session = self.tools.session()?;
        if self.selection != Some(session.primary) {
            return Err(format!(
                "select {} or discard this preview",
                session.preview.object
            ));
        }
        let mut changes = Vec::new();
        for tuned in &session.originals {
            if preview.before || (!preview.all && tuned.handle != session.primary) {
                continue;
            }
            if let Some(value) = preview.change(tuned)? {
                changes.push((tuned.handle, tuned.field.clone(), value));
            }
        }
        self.apply_tool_changes(preview, changes)
    }

    fn apply_tool_changes(
        &mut self,
        preview: Preview,
        changes: Vec<(SceneHandle, String, String)>,
    ) -> Result<(), String> {
        let previous = self.tools.session()?.writes.clone();
        self.revert_fields(&previous)?;
        let writes = match self.change_fields(changes) {
            Ok(writes) => writes,
            Err(err) => {
                self.reapply_fields(&previous)?;
                return Err(err);
            }
        };
        let session = self.tools.active.as_mut().ok_or("no open tool preview")?;
        session.preview = preview;
        session.writes = writes;
        Ok(())
    }

    pub(super) fn set_tool(&mut self, field: &str, value: f64) -> Result<(), String> {
        let mut preview = self.tools.session()?.preview.clone();
        let slider = preview
            .sliders
            .iter_mut()
            .find(|slider| slider.field == field)
            .ok_or_else(|| format!("tool has no slider for {field}"))?;
        if !(slider.min..=slider.max).contains(&value) {
            return Err(format!(
                "{field} must be between {} and {}",
                slider.min, slider.max
            ));
        }
        slider.value = value;
        slider.edited = true;
        preview.before = false;
        self.update_preview(preview)
    }

    pub(super) fn compare_tool(&mut self, before: bool) -> Result<(), String> {
        let mut preview = self.tools.session()?.preview.clone();
        preview.before = before;
        self.update_preview(preview)
    }

    pub(super) fn scope_tool(&mut self, all: bool) -> Result<(), String> {
        let mut preview = self.tools.session()?.preview.clone();
        if all && preview.count < 2 {
            return Err("this tool has only one target".into());
        }
        preview.all = all;
        preview.before = false;
        self.update_preview(preview)
    }

    pub(super) fn commit_tool(&mut self) -> Result<(), String> {
        let session = self.tools.active.as_mut().ok_or("no open tool preview")?;
        let current = session
            .originals
            .iter()
            .map(|t| {
                self.scene
                    .get_field(t.handle, &t.field)
                    .map_err(|e| e.to_string())
            })
            .collect::<Result<Vec<_>, _>>()?;
        if current == session.committed {
            return Ok(());
        }
        let mut before = self.scene.clone();
        for (tuned, old) in session.originals.iter().zip(&session.committed) {
            before
                .set_field(tuned.handle, &tuned.field, old)
                .map_err(|e| e.to_string())?;
        }
        self.live.edits.update(&before, &self.scene)?;
        session.committed = current;
        Ok(())
    }

    pub(super) fn pin_tool(&mut self, pinned: bool) -> Result<(), String> {
        let session = self.tools.active.as_mut().ok_or("no open tool preview")?;
        if session.preview.choice.built_in() {
            return Err("Light settings are always available".into());
        }
        *session
            .preview
            .pin
            .as_mut()
            .ok_or("Toggle a named preset with editor.ui")? = pinned;
        Ok(())
    }

    pub(super) fn leave_tool(&mut self) -> Result<(), String> {
        let session = self.tools.session()?;
        let changes: Vec<_> = session
            .originals
            .iter()
            .zip(&session.committed)
            .filter(|(t, value)| t.original_text != **value)
            .map(|(t, value)| (t.handle, t.field.clone(), value.clone()))
            .collect();
        if changes.is_empty() {
            return self.finish_tool(false);
        }
        let mut preview = session.preview.clone();
        preview.before = false;
        self.apply_tool_changes(preview, changes)?;
        self.as_author(super::Author::You, |editor| editor.finish_tool(true))
    }

    pub(super) fn finish_tool(&mut self, keep: bool) -> Result<(), String> {
        let session = self.tools.session()?;
        if keep {
            let before = session.preview.before;
            if before {
                self.compare_tool(false)?;
            }
            if let Err(err) = self.keep_in_held_scene() {
                if before {
                    self.compare_tool(true)?;
                }
                return Err(err);
            }
        } else {
            let writes = session.writes.clone();
            self.revert_fields(&writes)?;
        }
        if !keep || self.author == super::Author::You {
            self.commit_tool()?;
        }
        let session = self.tools.active.take().ok_or("no open tool preview")?;
        self.workspace.close_preview();
        if let (ToolChoice::Agent(name), Some(pinned)) =
            (session.preview.choice, session.preview.pin)
        {
            self.tools.registered.retain_mut(|tool| {
                if tool.name != name {
                    return true;
                }
                tool.pinned = pinned;
                tool.pinned
            });
        }
        if keep && !session.writes.is_empty() {
            self.record(Step::Fields(session.writes));
        }
        self.rebuild();
        Ok(())
    }

    fn keep_in_held_scene(&mut self) -> Result<(), String> {
        let Some((name, held, _)) = self.held.as_mut() else {
            return Ok(());
        };
        if name != &self.scene_name {
            return Ok(());
        }
        let mut updates = Vec::new();
        for tuned in &self.tools.session()?.originals {
            let current = self
                .scene
                .get_field(tuned.handle, &tuned.field)
                .map_err(|e| e.to_string())?;
            if current == tuned.original_text {
                continue;
            }
            if field_value(held, tuned.handle, &tuned.field) != Ok(tuned.original) {
                return Err(format!(
                    "held edit conflicts with {}. Discard the preview or release Hold first",
                    tuned.field
                ));
            }
            updates.push((tuned, current));
        }
        for (tuned, current) in updates {
            held.set_field(tuned.handle, &tuned.field, &current)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub(super) fn reconcile_tool(&mut self, incoming: &mut Scene) {
        let Some(session) = &self.tools.active else {
            return;
        };
        if !self.hold
            && session.originals.iter().all(|v| {
                field_value(incoming, v.handle, &v.field)
                    == field_value(&self.scene, v.handle, &v.field)
            })
        {
            return;
        }
        for (tuned, committed) in session.originals.iter().zip(&session.committed) {
            let restore = if self.hold { &tuned.original_text } else { committed };
            let current = self.scene.get_field(tuned.handle, &tuned.field);
            if incoming.get_field(tuned.handle, &tuned.field) == current
                && current.as_ref() != Ok(restore)
            {
                let _ = incoming.set_field(tuned.handle, &tuned.field, restore);
            }
        }
        if self.hold {
            return;
        }
        let name = session.preview.choice.label().to_string();
        let _ = self.leave_tool();
        self.note = format!("Closed {name} because the scene changed");
    }

    pub(super) fn tools_json(&self) -> Value {
        let preview = self.tools.active.as_ref().map_or(Value::Null, |session| {
            let p = &session.preview;
            let values = session
                .originals
                .iter()
                .map(|t| {
                    object([
                        ("id", id(t.handle)),
                        ("field", string(&t.field)),
                        ("original", string(&t.original_text)),
                        (
                            "current",
                            self.scene
                                .get_field(t.handle, &t.field)
                                .map_or(Value::Null, string),
                        ),
                    ])
                })
                .collect();
            object([
                ("name", string(p.choice.label())),
                ("built_in", genos_json::bool(p.choice.built_in())),
                ("object", string(&p.object)),
                ("id", id(session.primary)),
                (
                    "count",
                    genos_json::int(i64::try_from(p.count).unwrap_or(0)),
                ),
                ("all", genos_json::bool(p.all)),
                ("before", genos_json::bool(p.before)),
                ("pinned", genos_json::bool(p.pin.unwrap_or(false))),
                ("values", array(values)),
                (
                    "sliders",
                    array(p.sliders.iter().map(|s| s.json(true)).collect()),
                ),
            ])
        });
        object([
            ("scene", string(self.scene_name())),
            (
                "presets",
                array(
                    self.custom
                        .layout
                        .tools
                        .iter()
                        .map(Template::describe)
                        .collect(),
                ),
            ),
            (
                "built_in",
                array(if self.light_selected() {
                    vec![string(LIGHT_SETTINGS)]
                } else {
                    vec![]
                }),
            ),
            (
                "registered",
                array(
                    self.tools
                        .registered
                        .iter()
                        .filter(|tool| tool.live(&self.scene))
                        .map(|tool| tool.json(self))
                        .collect(),
                ),
            ),
            (
                "matching",
                array(self.matching_tools(self.selection).into_iter().map(string).collect()),
            ),
            ("preview", preview),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::{Editor, Value};
    use genos_json::{array, parse, string};

    const HEIGHT: &str = r#"{"do":"tool","name":"Adjust height","targets":[{"name":"Solid 1"},{"name":"Wall 1"}],"sliders":[{"label":"Height","field":"height","min":0.1,"max":6}]}"#;
    const OPEN: &str = r#"{"do":"preview","action":"open","name":"Adjust height"}"#;
    const SET: &str = r#"{"do":"preview","action":"set","field":"height","value":5}"#;
    const PIN: &str = r#"{"do":"preview","action":"pin","value":true}"#;
    const TONE: &str = r#"{"do":"tool","name":"Lamp tone","targets":[{"name":"Light 1"}],"sliders":[{"label":"Brightness","field":"brightness","min":0,"max":4},{"label":"Warmth","field":"warmth","min":0,"max":1}]}"#;

    fn demo() -> Editor {
        let mut editor = Editor::new();
        editor.open_demo();
        editor.set_scene_name("room");
        editor
    }

    fn action(editor: &mut Editor, name: &str) -> Result<(), String> {
        editor.drive(&format!(r#"{{"do":"preview","action":"{name}"}}"#))
    }

    fn tools(editor: &Editor, key: &str) -> Result<Value, String> {
        parse(&editor.inspect())?
            .get("workspace")
            .and_then(|v| v.get("tools"))
            .and_then(|v| v.get(key))
            .cloned()
            .ok_or_else(|| format!("missing tool data for {key}"))
    }

    fn heights(editor: &Editor) -> Result<(String, String), String> {
        let scene = editor.scene();
        let solid = scene.solid_handle(0).ok_or("solid")?;
        let wall = scene.wall_handle(0).ok_or("wall")?;
        Ok((
            scene
                .get_field(solid, "height")
                .map_err(|e| e.to_string())?,
            scene.get_field(wall, "height").map_err(|e| e.to_string())?,
        ))
    }

    #[test]
    fn preview_switches_scope_and_compares_without_extra_undo_steps() -> Result<(), String> {
        let mut editor = demo();
        editor.drive(HEIGHT)?;
        assert!(editor.drive(OPEN).is_err(), "the floor is not a target");
        editor.drive(r#"{"do":"select_name","name":"Solid 1"}"#)?;
        assert_eq!(
            tools(&editor, "matching")?,
            array(vec![string("Adjust height")])
        );
        assert_eq!(tools(&editor, "preview")?, Value::Null);
        editor.drive(OPEN)?;
        editor.drive(SET)?;
        assert_eq!(heights(&editor)?, ("5".into(), "3".into()));
        action(&mut editor, "all")?;
        assert_eq!(heights(&editor)?, ("5".into(), "5".into()));
        action(&mut editor, "this")?;
        assert_eq!(heights(&editor)?, ("5".into(), "3".into()));
        action(&mut editor, "all")?;
        action(&mut editor, "before")?;
        assert_eq!(heights(&editor)?, ("1".into(), "3".into()));
        action(&mut editor, "after")?;
        assert_eq!(heights(&editor)?, ("5".into(), "5".into()));
        assert!(editor
            .drive(r#"{"do":"preview","action":"set","field":"height","value":7}"#)
            .is_err());
        action(&mut editor, "before")?;
        action(&mut editor, "keep")?;
        assert_eq!(heights(&editor)?, ("5".into(), "5".into()));
        assert!(editor.take_scene_edits().is_empty(), "scripted previews stay local");
        assert!(editor.drive(OPEN).is_err(), "unpinned tool has ended");
        editor.run("undo_agent")?;
        assert_eq!(heights(&editor)?, ("1".into(), "3".into()));
        assert!(editor.run("undo_agent").is_err());
        Ok(())
    }

    #[test]
    fn a_pinned_tool_follows_the_same_handles_only_in_its_scene() -> Result<(), String> {
        let mut editor = demo();
        editor.add_scene("copy", editor.scene().clone())?;
        editor.drive(HEIGHT)?;
        editor.drive(r#"{"do":"select_name","name":"Solid 1"}"#)?;
        editor.drive(OPEN)?;
        editor.drive(PIN)?;
        editor.drive(SET)?;
        action(&mut editor, "keep")?;
        editor.drive(r#"{"do":"select_name","name":"Light 1"}"#)?;
        assert!(editor.drive(OPEN).is_err());
        editor.drive(r#"{"do":"select_name","name":"Wall 1"}"#)?;
        editor.drive(r#"{"do":"rename","name":"Front"}"#)?;
        editor.drive(OPEN)?;
        editor.drive(SET)?;
        editor.view_scene("copy")?;
        editor.drive(r#"{"do":"select_name","name":"Wall 1"}"#)?;
        assert!(editor.drive(OPEN).is_err());
        editor.view_scene("room")?;
        assert_eq!(heights(&editor)?, ("5".into(), "3".into()));
        editor.drive(OPEN)?;
        action(&mut editor, "discard")?;
        editor.run("delete")?;
        editor.run("undo")?;
        assert!(
            editor.drive(OPEN).is_err(),
            "undo created a different generation"
        );
        Ok(())
    }

    #[test]
    fn each_light_keeps_its_own_color_and_strength_through_preview_and_undo() -> Result<(), String>
    {
        let mut editor = demo();
        let mut scene = editor.scene().clone();
        let mut second = scene.light_at(0).ok_or("first light")?.clone();
        second.color = [0.25, 0.5, 1.0];
        scene.push_light(second);
        editor.open_scene(scene);
        let first = editor.scene().light_handle(0).ok_or("first light")?;
        let second = editor.scene().light_handle(1).ok_or("second light")?;
        let color = |editor: &Editor, h| {
            editor
                .scene()
                .get_field(h, "color")
                .map_err(|e| e.to_string())
        };
        editor.drive(&TONE.replace(
            r#"{"name":"Light 1"}"#,
            r#"{"name":"Light 1"},{"name":"Light 2"}"#,
        ))?;
        editor.select(second)?;
        editor.drive(r#"{"do":"preview","action":"open","name":"Lamp tone"}"#)?;
        editor.drive(r#"{"do":"preview","action":"set","field":"brightness","value":2}"#)?;
        assert_eq!(color(&editor, first)?, "1 0.9 0.7");
        assert_eq!(color(&editor, second)?, "0.5 1 2");
        action(&mut editor, "all")?;
        assert_eq!(color(&editor, first)?, "2 1.8 1.4");
        editor.drive(r#"{"do":"preview","action":"set","field":"warmth","value":1}"#)?;
        assert_eq!(color(&editor, second)?, "0.75 1 1");
        action(&mut editor, "keep")?;
        editor.run("undo_agent")?;
        assert_eq!(color(&editor, first)?, "1 0.9 0.7");
        assert_eq!(color(&editor, second)?, "0.25 0.5 1");
        Ok(())
    }

    #[test]
    fn discard_preserves_redo_and_rejects_overlapping_edits() -> Result<(), String> {
        let mut editor = demo();
        editor.drive(r#"{"do":"select_name","name":"Solid 1"}"#)?;
        editor.drive(r#"{"do":"set_field","field":"height","value":2}"#)?;
        editor.run("undo_agent")?;
        editor.take_scene_edits();
        editor.drive(HEIGHT)?;
        editor.drive(OPEN)?;
        editor.drive(SET)?;
        assert!(editor
            .drive(r#"{"do":"set_field","field":"height","value":4}"#)
            .is_err());
        assert!(editor
            .tune_open("manual", &[("Solid 1".into(), "height".into())])
            .is_err());
        action(&mut editor, "discard")?;
        assert_eq!(heights(&editor)?, ("1".into(), "3".into()));
        assert!(editor.take_scene_edits().is_empty());
        editor.drive(r#"{"do":"command","id":"redo"}"#)?;
        assert_eq!(heights(&editor)?, ("2".into(), "3".into()));
        Ok(())
    }

    #[test]
    fn an_incoming_edit_cancels_conflicting_preview_without_leaking_other_staged_fields(
    ) -> Result<(), String> {
        let mut editor = demo();
        editor.drive(HEIGHT)?;
        let solid = editor.scene().solid_handle(0).ok_or("solid")?;
        editor.select(solid)?;
        editor.drive(OPEN)?;
        editor.drive(SET)?;
        action(&mut editor, "all")?;
        let mut incoming = editor.scene().clone();
        incoming
            .set_field(solid, "size", "3")
            .map_err(|e| e.to_string())?;
        editor.adopt_scene(incoming);
        assert_eq!(heights(&editor)?, ("5".into(), "5".into()));
        let mut incoming = editor.scene().clone();
        incoming
            .set_field(solid, "height", "4")
            .map_err(|e| e.to_string())?;
        editor.adopt_scene(incoming);
        assert_eq!(tools(&editor, "preview")?, Value::Null);
        assert_eq!(heights(&editor)?, ("4".into(), "3".into()));
        assert_eq!(
            editor
                .scene()
                .get_field(solid, "size")
                .map_err(|e| e.to_string())?,
            "3"
        );
        Ok(())
    }

    #[test]
    fn held_changes_leave_the_preview_in_view_and_never_replay_discarded_values(
    ) -> Result<(), String> {
        let mut editor = demo();
        let solid = editor.scene().solid_handle(0).ok_or("solid")?;
        editor.select(solid)?;
        editor.drive(HEIGHT)?;
        editor.drive(OPEN)?;
        editor.drive(SET)?;
        action(&mut editor, "all")?;
        editor.set_hold(true);
        let mut incoming = editor.scene().clone();
        incoming
            .set_field(solid, "height", "4")
            .map_err(|e| e.to_string())?;
        editor.adopt_scene(incoming);
        assert_eq!(heights(&editor)?, ("5".into(), "5".into()));
        assert!(action(&mut editor, "keep").is_err());
        action(&mut editor, "discard")?;
        editor.set_hold(false);
        assert_eq!(heights(&editor)?, ("4".into(), "3".into()));
        Ok(())
    }

    #[test]
    fn keep_and_release_combines_disjoint_edits() -> Result<(), String> {
        let mut editor = demo();
        let solid = editor.scene().solid_handle(0).ok_or("solid")?;
        editor.select(solid)?;
        editor.drive(HEIGHT)?;
        editor.drive(OPEN)?;
        editor.drive(SET)?;
        editor.set_hold(true);
        let mut incoming = editor.scene().clone();
        incoming
            .set_field(solid, "size", "2")
            .map_err(|e| e.to_string())?;
        editor.adopt_scene(incoming);
        action(&mut editor, "keep")?;
        editor.set_hold(false);
        assert_eq!(heights(&editor)?, ("5".into(), "3".into()));
        assert_eq!(
            editor
                .scene()
                .get_field(solid, "size")
                .map_err(|e| e.to_string())?,
            "2"
        );
        Ok(())
    }

    #[test]
    fn invalid_tools_never_replace_or_partially_register_controls() -> Result<(), String> {
        let mut editor = demo();
        let original = parse(HEIGHT)?;
        for invalid in [
            HEIGHT.replace(r#""do":"tool""#, r#""do":"tool","scene":"elsewhere""#),
            HEIGHT.replace(r#""do":"tool""#, r#""do":"tool","command":"delete""#),
            HEIGHT.replace("Wall 1", "Light 1"),
            HEIGHT.replace("Wall 1", "Solid 1"),
            HEIGHT.replace(r#""field":"height""#, r#""field":"color""#),
            HEIGHT.replace(r#""min":0.1"#, r#""min":6"#),
            TONE.replace(r#""max":1"#, r#""max":2"#),
            TONE.replace("Light 1", "Solid 1"),
        ] {
            assert!(editor.drive(&invalid).is_err(), "accepted {invalid}");
        }
        assert_eq!(tools(&editor, "registered")?, array(Vec::new()));
        assert!(
            editor.agent_tool(&original).is_err(),
            "raw MCP args reject the do key"
        );
        editor.drive(HEIGHT)?;
        assert!(editor.drive(HEIGHT).is_err());
        Ok(())
    }

    #[test]
    fn ambiguous_names_need_kind_and_id() -> Result<(), String> {
        let mut editor = demo();
        let wall = editor.scene().wall_handle(0).ok_or("wall")?;
        editor.select(wall)?;
        editor.drive(r#"{"do":"rename","name":"Solid 1"}"#)?;
        let solid = editor.scene().solid_handle(0).ok_or("solid")?;
        let name = r#"{"name":"Solid 1"}"#;
        let single = HEIGHT.replace(r#",{"name":"Wall 1"}"#, "");
        assert!(editor.drive(&single).is_err());
        let target = format!(
            r#"{{"id":"{}:{}","kind":"solid"}}"#,
            solid.index(),
            solid.generation()
        );
        editor.drive(&single.replace(name, &target))?;
        assert!(editor.drive(OPEN).is_err());
        editor.select(solid)?;
        editor.drive(OPEN)?;
        editor.drive(SET)?;
        assert_eq!(heights(&editor)?, ("5".into(), "3".into()));
        Ok(())
    }
}
