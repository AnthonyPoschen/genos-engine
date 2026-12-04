//! The mesh viewer: a floating panel over the viewport that shows one open
//! mesh document, read only.
//!
//! The panel draws the document with its own orbit camera. Wire, bone, weight
//! and seam overlays are switches, and a list gives each check's result. The
//! window polls the document's revision every frame, so an agent's edit lands
//! in the panel the frame after it is made. Nothing here edits the document: a
//! person looks, an agent edits through `mesh_doc_command`.
//!
//! The editor does not link the mesh stack. The program hands it a
//! [`MeshSource`], three functions over plain data.

use genos_scene::MeshSnapshot;
use genos_ui::Rect;

use super::live::OrbitCamera;
use super::viewer_shade::{self, PreviewMaterial};
use super::{inside, Editor};

/// Where the editor reads open mesh documents.
#[derive(Clone, Copy)]
pub struct MeshSource {
    /// The names of the open documents.
    pub names: fn() -> Vec<String>,
    /// The revision of one, or `None` when it is not open.
    pub revision: fn(&str) -> Option<u64>,
    /// One as the viewer draws it.
    pub snapshot: fn(&str) -> Result<MeshSnapshot, String>,
}

/// Frames the panel's edge shows amber after a change lands.
pub(super) const FRESH_FRAMES: u32 = 90;
/// Radians of orbit per pixel dragged.
const ORBIT_PER_PX: f32 = 0.01;
/// How much bigger than the bounding sphere the picture is. A short panel and a
/// slight pitch still leave a margin around the mesh.
const FIT_MARGIN: f32 = 1.6;

fn fit_distance(radius: f32) -> f32 {
    radius * FIT_MARGIN / genos_gizmo::DEFAULT_VIEW_TAN.max(0.1)
}


/// The four overlays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "four independent view switches")]
pub(super) struct Overlays {
    pub wire: bool,
    pub bones: bool,
    pub weights: bool,
    pub seams: bool,
}

/// One open viewer.
pub(super) struct Viewer {
    pub doc: String,
    pub snapshot: MeshSnapshot,
    /// The unique edges of the snapshot's faces.
    pub edges: Vec<[u32; 2]>,
    pub camera: OrbitCamera,
    /// Half the diagonal of the mesh's box: the zoom keeps to a multiple of it.
    pub radius: f32,
    pub overlays: Overlays,
    /// Frames of amber left since the last live change.
    pub fresh: u32,
    /// How many times a change landed since the viewer opened.
    pub updates: u32,
    /// Set when the document went away.
    pub error: Option<String>,
    /// A left drag on the picture is orbiting.
    pub orbiting: bool,
    /// Fill the faces, lit, under the strokes.
    pub solid: bool,
    /// What the fill draws every face with.
    pub material: PreviewMaterial,
    /// The last fill: what it was made for, its rectangles, and the pixels it covers.
    shaded: Option<(ShadeKey, Vec<genos_ui::Paint>, usize)>,
    /// How many times the fill was made since the viewer opened.
    pub renders: u32,
}

/// What a fill was made for. Any change to these draws it again.
#[derive(Clone, Copy, PartialEq)]
struct ShadeKey {
    revision: u64,
    view: [f32; 6],
    size: [f32; 2],
    material: PreviewMaterial,
}

impl Viewer {
    fn new(snapshot: MeshSnapshot) -> Self {
        let mut viewer = Self {
            doc: snapshot.name.clone(),
            edges: snapshot.edges(),
            snapshot,
            camera: OrbitCamera { target: super::Vec3::new(0.0, 0.0, 0.0), yaw: 0.7, pitch: -0.45, distance: 3.0 },
            radius: 1.0,
            overlays: Overlays { wire: false, bones: true, weights: true, seams: true },
            fresh: 0,
            updates: 0,
            error: None,
            orbiting: false,
            solid: true,
            material: PreviewMaterial::default(),
            shaded: None,
            renders: 0,
        };
        viewer.fit();
        viewer
    }

    /// Centre on the mesh and back off until it fills the picture.
    pub(super) fn fit(&mut self) {
        let (centre, radius) = self.snapshot.bounds();
        self.radius = radius;
        self.camera.target = super::Vec3::new(centre[0], centre[1], centre[2]);
        self.camera.distance = fit_distance(radius);
    }

    /// The fill's rectangles for `area`, drawn again only when something it
    /// shows changed.
    pub(super) fn solid_paints(&mut self, area: Rect) -> &[genos_ui::Paint] {
        let camera = self.camera;
        let key = ShadeKey {
            revision: self.snapshot.revision,
            view: [camera.target.x, camera.target.y, camera.target.z, camera.yaw, camera.pitch, camera.distance],
            size: [area.w, area.h],
            material: self.material,
        };
        if self.shaded.as_ref().is_none_or(|(made, _, _)| *made != key) {
            let size = [viewer_shade::cells(area.w), viewer_shade::cells(area.h)];
            let picture = camera.picture(viewer_shade::float(size[0]), viewer_shade::float(size[1]));
            let image = viewer_shade::render(&self.snapshot, &picture, size, &self.material);
            let paints = viewer_shade::paints(&image, area);
            self.shaded = Some((key, paints, image.covered));
            self.renders += 1;
        }
        self.shaded.as_ref().map_or(&[], |(_, paints, _)| paints.as_slice())
    }

    pub(super) fn zoom(&mut self, wheel: f32) {
        self.camera.distance = (self.camera.distance * 0.88_f32.powf(wheel)).clamp(self.radius * 0.3, self.radius * 40.0);
    }

    pub(super) fn orbit(&mut self, dx: f32, dy: f32) {
        self.camera.yaw += dx * ORBIT_PER_PX;
        self.camera.pitch = (self.camera.pitch - dy * ORBIT_PER_PX).clamp(-1.5, 1.5);
    }

    /// Take a newer snapshot of the same document. The view stays where it is.
    fn replace(&mut self, snapshot: MeshSnapshot) {
        let (_, radius) = snapshot.bounds();
        self.edges = snapshot.edges();
        self.snapshot = snapshot;
        self.radius = radius;
        // Pull back if the new mesh no longer fits; leave the orbit where it is.
        self.camera.distance = self.camera.distance.max(fit_distance(radius));
        self.fresh = FRESH_FRAMES;
        self.updates += 1;
        self.error = None;
    }
}

/// The buttons on the panel's tool row, and the rows it keeps.
pub(super) struct Layout {
    pub panel: Rect,
    pub title: Rect,
    pub close: Rect,
    pub buttons: Vec<(&'static str, &'static str, Rect)>,
    pub area: Rect,
    pub checks: Rect,
}

const PANEL_W: f32 = 540.0;
const PANEL_H: f32 = 620.0;
const MARGIN: f32 = 8.0;
const ROW: f32 = crate::widgets::ROW_H;
/// Rows kept for the check list.
const CHECK_ROWS: f32 = 6.0;

impl Layout {
    /// The panel in the viewport's top right corner, with `documents` open.
    pub(super) fn new(content: Rect, documents: usize) -> Self {
        let w = PANEL_W.min(content.w - MARGIN * 2.0).max(120.0);
        let h = PANEL_H.min(content.h - MARGIN * 2.0).max(160.0);
        let panel = Rect { x: content.x + content.w - w - MARGIN, y: content.y + MARGIN, w, h };
        let title = Rect { x: panel.x, y: panel.y, w, h: ROW };
        let close = Rect { x: panel.x + w - 28.0, y: panel.y, w: 28.0, h: ROW };
        let mut buttons = Vec::new();
        let mut x = panel.x + 6.0;
        let y = panel.y + ROW + 4.0;
        let mut ids = vec![("solid", "Solid"), ("wire", "Wire"), ("bones", "Bones"), ("weights", "Weights"), ("seams", "Seams"), ("fit", "Fit")];
        if documents > 1 {
            ids.extend([("prev", "<"), ("next", ">")]);
        }
        for (id, label) in ids {
            let width = crate::widgets::text_width(label) + 12.0;
            buttons.push((id, label, Rect { x, y, w: width, h: ROW }));
            x += width + 4.0;
        }
        let top = y + ROW + 6.0;
        let checks_h = CHECK_ROWS * ROW + 6.0;
        let area = Rect { x: panel.x + 4.0, y: top, w: w - 8.0, h: (panel.y + h - checks_h - top - 4.0).max(40.0) };
        let checks = Rect { x: panel.x + 4.0, y: area.y + area.h + 4.0, w: w - 8.0, h: checks_h };
        Self { panel, title, close, buttons, area, checks }
    }
}

impl Editor {
    /// Tell the editor where open mesh documents are. The mesh viewer opens
    /// only once this is set.
    pub fn set_mesh_source(&mut self, source: MeshSource) {
        self.mesh_source = Some(source);
    }

    /// Open the viewer on the open mesh document `doc`, or switch it to that one.
    ///
    /// # Errors
    ///
    /// The editor has no mesh source, or no document is open by that name.
    pub fn open_viewer(&mut self, doc: &str) -> Result<(), String> {
        let source = self.mesh_source.ok_or("this program has no mesh documents to open")?;
        let snapshot = (source.snapshot)(doc)?;
        let overlays = self.viewer.as_ref().map(|viewer| viewer.overlays);
        let mut viewer = Viewer::new(snapshot);
        if let Some(overlays) = overlays {
            viewer.overlays = overlays;
        }
        self.viewer = Some(viewer);
        Ok(())
    }

    /// Close the viewer.
    pub fn close_viewer(&mut self) {
        self.viewer_waits = None;
        self.viewer = None;
    }

    /// The document the viewer shows, when it is open.
    #[must_use]
    pub fn viewer_document(&self) -> Option<&str> {
        self.viewer.as_ref().map(|viewer| viewer.doc.as_str())
    }

    /// Follow the document: a newer revision is drawn the frame it appears.
    pub(super) fn refresh_viewer(&mut self) {
        let Some(source) = self.mesh_source else { return };
        if let Some(doc) = self.viewer_waits.clone().filter(|doc| (source.revision)(doc).is_some()) {
            self.viewer_waits = None;
            if self.open_viewer(&doc).is_ok() {
                if let Some(view) = self.viewer_wait_view.take() {
                    let _ = self.viewer_view(&view);
                }
            }
        }
        let Some(viewer) = self.viewer.as_mut() else { return };
        viewer.fresh = viewer.fresh.saturating_sub(1);
        match (source.revision)(&viewer.doc) {
            None => viewer.error = Some(format!("{} is no longer open", viewer.doc)),
            Some(revision) if revision != viewer.snapshot.revision || viewer.error.is_some() => {
                match (source.snapshot)(&viewer.doc) {
                    Ok(snapshot) => viewer.replace(snapshot),
                    Err(err) => viewer.error = Some(err),
                }
            }
            Some(_) => {}
        }
    }

    /// The panel's box over `content`, when the viewer is open.
    pub(super) fn viewer_panel(&self, content: Rect) -> Option<Rect> {
        self.viewer_layout(content).map(|layout| layout.panel)
    }

    /// The viewer's picture box `[x, y, w, h]` in window pixels, when it is open.
    #[must_use]
    pub fn viewer_picture_box(&self) -> Option<[f32; 4]> {
        let placed = super::dock::layout(&self.root, super::view_rect(self.viewport));
        let content = placed.leaves.iter().find(|leaf| leaf.leaf == super::Leaf::Viewport)?.content;
        let layout = self.viewer_layout(content)?;
        Some([layout.area.x, layout.area.y, layout.area.w, layout.area.h])
    }

    /// The viewport's content box, when the layout has one.
    fn viewer_layout(&self, content: Rect) -> Option<Layout> {
        self.viewer.as_ref()?;
        let documents = self.mesh_source.map_or(0, |source| (source.names)().len());
        Some(Layout::new(content, documents))
    }

    /// A pointer frame over the viewer panel. True when the panel took it.
    pub(super) fn viewer_input(&mut self, content: Rect, input: &super::live::EditorInput, dx: f32, dy: f32, pressed: bool) -> Result<bool, String> {
        let Some(layout) = self.viewer_layout(content) else { return Ok(false) };
        if let Some(viewer) = self.viewer.as_mut().filter(|viewer| viewer.orbiting) {
            if input.buttons[0] {
                viewer.orbit(dx, dy);
            } else {
                viewer.orbiting = false;
            }
            return Ok(true);
        }
        let (x, y) = (input.x, input.y);
        if !inside(layout.panel, x, y) {
            return Ok(false);
        }
        if input.wheel != 0.0 && inside(layout.area, x, y) {
            if let Some(viewer) = self.viewer.as_mut() {
                viewer.zoom(input.wheel);
            }
        }
        if !pressed {
            return Ok(true);
        }
        if inside(layout.close, x, y) {
            self.close_viewer();
            return Ok(true);
        }
        if let Some((id, ..)) = layout.buttons.iter().find(|(_, _, rect)| inside(*rect, x, y)) {
            return self.viewer_button(id).map(|()| true);
        }
        if inside(layout.area, x, y) {
            if let Some(viewer) = self.viewer.as_mut() {
                viewer.orbiting = true;
            }
        }
        Ok(true)
    }

    /// A press on one of the panel's buttons: a view control, never an edit.
    pub(super) fn viewer_button(&mut self, id: &str) -> Result<(), String> {
        let Some(viewer) = self.viewer.as_mut() else { return Err("the viewer is not open".into()) };
        match id {
            "solid" => viewer.solid = !viewer.solid,
            "wire" => viewer.overlays.wire = !viewer.overlays.wire,
            "bones" => viewer.overlays.bones = !viewer.overlays.bones,
            "weights" => viewer.overlays.weights = !viewer.overlays.weights,
            "seams" => viewer.overlays.seams = !viewer.overlays.seams,
            "fit" => viewer.fit(),
            "prev" | "next" => return self.viewer_step(id == "next"),
            other => return Err(format!("the viewer has no button {other}")),
        }
        Ok(())
    }

    /// Show the next or the previous open document.
    fn viewer_step(&mut self, forward: bool) -> Result<(), String> {
        let source = self.mesh_source.ok_or("no mesh documents")?;
        let current = self.viewer.as_ref().map(|viewer| viewer.doc.clone()).ok_or("the viewer is not open")?;
        let names = (source.names)();
        let at = names.iter().position(|name| *name == current).unwrap_or(0);
        let count = names.len().max(1);
        let next = if forward { (at + 1) % count } else { (at + count - 1) % count };
        let name = names.get(next).ok_or("no mesh documents")?.clone();
        self.open_viewer(&name)
    }

    /// The viewer's state as the agent reads it.
    pub(super) fn viewer_json(&self) -> genos_json::Value {
        use genos_json::{array, bool as flag, float as number, int, object, string, Value};
        let Some(viewer) = &self.viewer else {
            return object([("open", flag(false)), ("waiting_for", self.viewer_waits.clone().map_or(Value::Null, string))]);
        };
        let snapshot = &viewer.snapshot;
        let count = |n: usize| int(i64::try_from(n).unwrap_or(i64::MAX));
        let checks = snapshot
            .checks
            .iter()
            .map(|check| object([("name", string(check.name.clone())), ("ok", flag(check.ok)), ("detail", string(check.detail.clone()))]))
            .collect();
        object([
            ("open", flag(true)),
            ("doc", string(viewer.doc.clone())),
            ("kind", string(snapshot.kind.clone())),
            ("revision", int(i64::try_from(snapshot.revision).unwrap_or(i64::MAX))),
            ("updates", int(i64::from(viewer.updates))),
            ("vertices", count(snapshot.positions.len())),
            ("faces", count(snapshot.faces.len())),
            ("bones", count(snapshot.bones.len())),
            ("seams", count(snapshot.seams.len())),
            ("solid", flag(viewer.solid)),
            ("renders", int(i64::from(viewer.renders))),
            ("metallic", number(f64::from(viewer.material.metallic))),
            ("roughness", number(f64::from(viewer.material.roughness))),
            ("wire", flag(viewer.overlays.wire)),
            ("show_bones", flag(viewer.overlays.bones)),
            ("show_weights", flag(viewer.overlays.weights)),
            ("show_seams", flag(viewer.overlays.seams)),
            ("yaw", number(f64::from(viewer.camera.yaw))),
            ("pitch", number(f64::from(viewer.camera.pitch))),
            ("distance", number(f64::from(viewer.camera.distance))),
            ("error", viewer.error.as_ref().map_or(Value::Null, |text| string(text.clone()))),
            ("checks", array(checks)),
        ])
    }

    /// A drive action for the viewer. `None` when the action is not one of its.
    pub(super) fn drive_viewer(&mut self, action: &str, value: &genos_json::Value) -> Option<Result<(), String>> {
        let flag = |name: &str| value.get(name).and_then(genos_json::Value::as_bool);
        Some(match action {
            "open_viewer" => match value.get("doc").and_then(genos_json::Value::as_str) {
                // With `wait`, a document that is not open yet is opened on when it appears.
                // The view settings in the same action apply when it opens.
                Some(doc) => match self.open_viewer(doc) {
                    Err(_) if flag("wait") == Some(true) && self.mesh_source.is_some() => {
                        self.viewer_waits = Some(doc.to_owned());
                        self.viewer_wait_view = Some(value.clone());
                        Ok(())
                    }
                    Ok(()) => self.viewer_view(value),
                    other => other,
                },
                None => Err("open_viewer needs doc".into()),
            },
            "close_viewer" => {
                self.close_viewer();
                Ok(())
            }
            "viewer_view" => self.viewer_view(value),
            "viewer_step" => self.viewer_step(flag("back") != Some(true)),
            _ => return None,
        })
    }

    fn viewer_view(&mut self, value: &genos_json::Value) -> Result<(), String> {
        let flag = |name: &str| value.get(name).and_then(genos_json::Value::as_bool);
        let number = |name: &str| value.get(name).and_then(genos_json::Value::as_f64);
        let viewer = self.viewer.as_mut().ok_or("the viewer is not open")?;
        if flag("fit") == Some(true) {
            viewer.fit();
        }
        let switches = [
            (&mut viewer.overlays.wire, "wire"),
            (&mut viewer.overlays.bones, "bones"),
            (&mut viewer.overlays.weights, "weights"),
            (&mut viewer.overlays.seams, "seams"),
            (&mut viewer.solid, "solid"),
        ];
        for (field, name) in switches {
            if let Some(on) = flag(name) {
                *field = on;
            }
        }
        if let Some(yaw) = number("yaw") {
            viewer.camera.yaw = super::px(yaw)?;
        }
        if let Some(pitch) = number("pitch") {
            viewer.camera.pitch = super::px(pitch)?.clamp(-1.5, 1.5);
        }
        if let Some(distance) = number("distance") {
            viewer.camera.distance = super::px(distance)?.clamp(viewer.radius * 0.3, viewer.radius * 40.0);
        }
        if let Some(metallic) = number("metallic") {
            viewer.material.metallic = super::px(metallic)?.clamp(0.0, 1.0);
        }
        if let Some(roughness) = number("roughness") {
            viewer.material.roughness = super::px(roughness)?.clamp(0.0, 1.0);
        }
        if let Some(colour) = value.get("base_color").and_then(genos_json::Value::as_array) {
            let channels: Vec<f32> = colour.iter().filter_map(genos_json::Value::as_f64).filter_map(|c| super::px(c).ok()).collect();
            let [red, green, blue] = channels[..] else { return Err("base_color is [red, green, blue]".into()) };
            viewer.material.base = [red.clamp(0.0, 1.0), green.clamp(0.0, 1.0), blue.clamp(0.0, 1.0)];
        }
        Ok(())
    }
}
