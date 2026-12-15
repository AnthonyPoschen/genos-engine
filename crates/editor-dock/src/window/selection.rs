//! The selection panel: a bill of materials for the selected object.
//!
//! One description serves the painted panel and the agent. [`Editor::bill`]
//! builds it and [`Editor::inspect`] writes the same rows. A row is a label
//! and a value. A row that names another thing, the mesh, can be opened with
//! a click or with the `open` drive. No row is a number field.

use genos_ecs::SceneHandle;
use genos_json::Value;
use genos_scene::{Model, Quat, Scene, DOCUMENT_SOURCE};

use super::tools::{ToolChoice, LIGHT_SETTINGS};
use super::{light_index, tuning::RowAct, wall_index, Editor};

/// The kind of asset a viewer opens. A viewer for each kind plugs in here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum AssetKind {
    Mesh,
    /// Any asset: opening it selects the file in Inspect, so a person can
    /// walk the reference graph from the Inspector.
    Asset,
}

impl AssetKind {
    /// The name an agent uses for this kind.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Mesh => "mesh",
            Self::Asset => "asset",
        }
    }
}

/// What a row opens: one asset, in the viewer for its kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub kind: AssetKind,
    /// The asset as the scene names it: a path or an id.
    pub asset: String,
}

/// One row of the bill: a label, a value, and what a double click opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub label: String,
    pub value: String,
    pub opens: Option<Open>,
    /// A button opens an asset or a built-in control in one press.
    pub button: bool,
    /// What a press on the row does, for a tuning row.
    pub(crate) act: Option<super::tuning::RowAct>,
}

impl Line {
    pub(super) fn new(label: &str, value: impl Into<String>) -> Self {
        Self {
            label: label.to_string(),
            value: value.into(),
            opens: None,
            button: false,
            act: None,
        }
    }

    /// A button row: one press opens `opens`.
    pub(super) fn pressing(label: &str, value: impl Into<String>, opens: Open) -> Self {
        Self {
            button: true,
            ..Self::opening(label, value, opens)
        }
    }

    /// A nested row naming another asset; opening it selects that asset.
    pub(super) fn asset(label: &str, value: impl Into<String>, path: &str) -> Self {
        Self::opening(&format!(" {label}"), value, Open { kind: AssetKind::Asset, asset: path.to_owned() })
    }

    fn opening(label: &str, value: impl Into<String>, opens: Open) -> Self {
        Self {
            opens: Some(opens),
            ..Self::new(label, value)
        }
    }

    /// A row one step in from the one above it.
    pub(super) fn nested(label: &str, value: impl Into<String>) -> Self {
        Self::new(&format!(" {label}"), value)
    }
}

/// What the editor knows about the selected object beyond the scene.
pub(crate) struct Subject<'a> {
    pub handle: SceneHandle,
    pub name: &'a str,
    pub kind: &'a str,
    pub scene: &'a str,
    pub parent: Option<&'a str>,
    pub children: usize,
    pub world: Option<[f32; 3]>,
    /// Objects selected with this one, the primary included.
    pub selected: usize,
}

impl Editor {
    /// The bill of materials for the primary selected object or selected asset.
    /// Empty when nothing is selected.
    #[must_use]
    pub(crate) fn bill(&self) -> Vec<Line> {
        self.bill_for(self.selection, self.selected().len())
    }

    pub(super) fn bill_for(&self, handle: Option<SceneHandle>, selected: usize) -> Vec<Line> {
        let mut lines = self.tuning_lines();
        if self.kind_of(handle) == Some("light") {
            let mut settings = Line::new(LIGHT_SETTINGS, "Brightness, warmth");
            settings.button = true;
            settings.act = Some(RowAct::LightSettings);
            lines.insert(0, settings);
        }
        if let Some(handle) = handle {
            lines.extend(self.selection_lines(handle, selected));
        } else if self.assets.selected_path().is_some() {
            lines.extend(self.assets.inspector_lines());
        }
        lines
    }

    fn selection_lines(&self, handle: SceneHandle, selected: usize) -> Vec<Line> {
        let Some(row) = self.rows.iter().find(|row| row.handle == handle) else {
            return Vec::new();
        };
        let parent = row
            .parent
            .and_then(|parent| self.rows.iter().find(|item| item.handle == parent))
            .map(|item| item.name.as_str());
        let subject = Subject {
            handle,
            name: &row.name,
            kind: row.kind,
            scene: &self.scene_name,
            parent,
            children: self
                .rows
                .iter()
                .filter(|item| item.parent == Some(handle))
                .count(),
            world: self.world_of(handle),
            selected,
        };
        describe(&self.scene, &subject)
    }

    /// The bill as the agent reads it.
    pub(crate) fn bill_json(&self) -> Vec<Value> {
        self.bill()
            .iter()
            .map(|line| {
                genos_json::object([
                    ("label", genos_json::string(line.label.trim())),
                    ("value", genos_json::string(line.value.clone())),
                    ("button", genos_json::bool(line.button)),
                    (
                        "opens",
                        line.opens
                            .as_ref()
                            .map_or(Value::Null, |open| genos_json::string(open.kind.name())),
                    ),
                ])
            })
            .collect()
    }

    /// Open what bill row `index` names.
    ///
    /// # Errors
    ///
    /// The row opens nothing, or no view for it is in the editor yet.
    pub(crate) fn open_row(&mut self, index: usize) -> Result<(), String> {
        let bill = self.bill();
        if matches!(bill.get(index).and_then(|line| line.act.as_ref()), Some(RowAct::LightSettings)) {
            return self.begin_preview(&ToolChoice::LightSettings);
        }
        let open = bill
            .get(index)
            .and_then(|line| line.opens.clone())
            .ok_or("that row opens nothing")?;
        self.open_thing(open)
    }

    /// Open what the row called `label` names.
    ///
    /// # Errors
    ///
    /// No row has that label, it opens nothing, or no view for it is in the
    /// editor yet.
    pub(crate) fn open_label(&mut self, label: &str) -> Result<(), String> {
        let index = self
            .bill()
            .iter()
            .position(|line| line.label.trim() == label)
            .ok_or_else(|| format!("no row called {label}"))?;
        self.open_row(index)
    }

    fn open_thing(&mut self, open: Open) -> Result<(), String> {
        if open.kind == AssetKind::Asset {
            return self.select_asset_path(&open.asset);
        }
        if open.kind == AssetKind::Mesh {
            if let Some(doc) = open.asset.strip_prefix(DOCUMENT_SOURCE) {
                return self.request_mesh(super::viewer_load::Target::Document(doc.to_owned()));
            }
            if !open.asset.is_empty() && !open.asset.contains(':') && self.mesh_source.is_some() {
                return self.request_mesh(super::viewer_load::Target::File(open.asset));
            }
        }
        let message = format!(
            "no {} view in the editor yet: {}",
            open.kind.name(),
            open.asset
        );
        self.opens.push(open);
        Err(message)
    }

    /// What double clicks asked to open since the last call. The editor has
    /// no mesh view yet, so the window reports each one and nothing opens.
    pub fn take_opens(&mut self) -> Vec<Open> {
        std::mem::take(&mut self.opens)
    }
}

/// Describe `subject` in `scene`.
pub(crate) fn describe(scene: &Scene, subject: &Subject) -> Vec<Line> {
    let mut lines = Vec::new();
    if subject.selected > 1 {
        lines.push(Line::new("Selected", format!("{} objects", subject.selected)));
    }
    lines.push(Line::new("Object", subject.name));
    lines.push(Line::new("Kind", subject.kind));
    if !subject.scene.is_empty() {
        lines.push(Line::new("Scene", subject.scene));
    }
    if let Some(parent) = subject.parent {
        lines.push(Line::new("Parent", parent));
    }
    if subject.children > 0 {
        lines.push(Line::new("Children", subject.children.to_string()));
    }
    match scene.models().find(|(handle, _)| *handle == subject.handle) {
        Some((_, model)) => model_lines(model, &mut lines),
        None => primitive_lines(scene, subject, &mut lines),
    }
    lines
}

fn primitive_lines(scene: &Scene, subject: &Subject, lines: &mut Vec<Line>) {
    if let Some(world) = subject.world {
        lines.push(Line::new("Position", triple(world)));
    }
    let pose = scene.local_transform(subject.handle);
    lines.push(Line::new("Rotation", turn(pose.rotation)));
    lines.push(Line::new(
        "Scale",
        triple([pose.scale.x, pose.scale.y, pose.scale.z]),
    ));
    let handle = subject.handle;
    if handle == scene.floor_handle() {
        lines.push(Line::new("Material", format!("flat {}", triple(scene.floor.color))));
    } else if let Some(wall) = wall_index(scene, handle).and_then(|i| scene.wall_at(i)) {
        lines.push(Line::new(
            "Material",
            format!("flat {}", triple(wall.color)),
        ));
        lines.push(Line::nested("albedo", albedo(wall.reflectance)));
    } else if let Some(solid) = scene.solid_index(handle).and_then(|i| scene.solid_at(i)) {
        lines.push(Line::new(
            "Material",
            format!("flat {}", triple(solid.color)),
        ));
        lines.push(Line::nested("albedo", albedo(solid.reflectance)));
    }
    if let Some(light) = light_index(scene, handle).and_then(|i| scene.light_at(i)) {
        let shape = if light.direction.length_squared() > 0.0 {
            "directional lamp"
        } else {
            "point lamp"
        };
        lines.push(Line::new("Light", shape));
        lines.push(Line::nested("colour", triple(light.color)));
    } else {
        lines.push(Line::new("Light", "none"));
    }
    lines.push(Line::new("Textures", "none"));
    lines.push(Line::new("Problems", "none"));
}

fn model_lines(model: &Model, lines: &mut Vec<Line>) {
    if let Some(doc) = model.document() {
        lines.push(Line::pressing(
            "Open mesh",
            doc,
            Open {
                kind: AssetKind::Mesh,
                asset: model.source.clone(),
            },
        ));
    }
    let asset = if model.asset.is_empty() {
        &model.name
    } else {
        &model.asset
    };
    lines.push(Line::opening(
        "Mesh",
        file_name(asset),
        Open {
            kind: AssetKind::Mesh,
            asset: if model.document().is_some() { model.source.clone() } else { asset.clone() },
        },
    ));
    lines.push(Line::nested("parts", model.submeshes.to_string()));
    lines.push(Line::nested("triangles", model.triangles.to_string()));
    lines.push(Line::nested("vertices", model.vertices.to_string()));
    lines.push(Line::new("Position", triple(model.translation)));
    let rotation = Quat {
        x: model.rotation[0],
        y: model.rotation[1],
        z: model.rotation[2],
        w: model.rotation[3],
    };
    lines.push(Line::new("Rotation", turn(rotation)));
    lines.push(Line::new("Scale", triple(model.scale)));
    let mut unbound = 0_usize;
    for material in &model.materials {
        lines.push(Line::new("Material", material.name.as_str()));
        for slot in &material.slots {
            let shown = match (&slot.path, slot.image) {
                (Some(path), _) => file_name(path),
                (None, Some(image)) => format!("image {image}"),
                (None, None) => {
                    unbound += 1;
                    "unbound".to_string()
                }
            };
            lines.push(Line::nested(&slot.slot, shown));
        }
    }
    if model.materials.is_empty() {
        lines.push(Line::new("Material", "none"));
    }
    let glowing: Vec<f32> = model
        .materials
        .iter()
        .map(|material| material.emissive.iter().copied().fold(0.0_f32, f32::max))
        .filter(|peak| *peak > 0.0)
        .collect();
    if glowing.is_empty() {
        lines.push(Line::new("Light", "none"));
    } else {
        let peak = glowing.iter().copied().fold(0.0_f32, f32::max);
        lines.push(Line::new(
            "Light",
            format!("{} of {} glow", glowing.len(), model.materials.len()),
        ));
        lines.push(Line::nested("peak", format!("{peak:.2}")));
    }
    if !model.joints.is_empty() {
        let name = if model.skeleton.is_empty() {
            "rig"
        } else {
            &model.skeleton
        };
        lines.push(Line::new("Rig", name));
        lines.push(Line::nested("bones", model.joints.len().to_string()));
    }
    if !model.clips.is_empty() {
        lines.push(Line::new("Clips", model.clips.len().to_string()));
        for clip in &model.clips {
            lines.push(Line::nested(&clip.name, format!("{:.2} s", clip.duration)));
        }
    }
    lines.push(Line::new(
        "Problems",
        if unbound == 0 {
            "none".to_string()
        } else {
            format!("{unbound} unbound")
        },
    ));
}

fn albedo(reflectance: f32) -> String {
    if reflectance < 0.0 {
        "default".to_string()
    } else {
        format!("{reflectance:.2}")
    }
}

fn triple(value: [f32; 3]) -> String {
    format!("{:.2} {:.2} {:.2}", value[0], value[1], value[2])
}

/// The last part of a path.
fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

/// A turn as yaw about Y, pitch about X, and roll about Z, in degrees.
fn turn(q: Quat) -> String {
    let pitch = (2.0 * (q.w * q.x - q.y * q.z)).clamp(-1.0, 1.0).asin();
    let yaw = (2.0 * (q.w * q.y + q.x * q.z)).atan2(1.0 - 2.0 * (q.x * q.x + q.y * q.y));
    let roll = (2.0 * (q.w * q.z + q.x * q.y)).atan2(1.0 - 2.0 * (q.x * q.x + q.z * q.z));
    format!(
        "{:.1} {:.1} {:.1}",
        yaw.to_degrees(),
        pitch.to_degrees(),
        roll.to_degrees()
    )
}
