//! The mesh viewer: a full-screen mode that shows one open mesh document, read only.
//!
//! Opening it takes over the whole editor window. The document has its own
//! orbit camera, a filled shaded picture, and overlays for wire, bones,
//! weights and seams. The check list and extra overlays stay hidden until a
//! toggle opens them. Escape or the close button returns to the main editor
//! and puts the scene camera and the selection back. The window polls the
//! document's revision every frame, so an agent's edit lands the frame after
//! it is made. Nothing here edits the document: a person looks, an agent
//! edits through `mesh_doc_command`.
//!
//! Three drawers sit on the left (`viewer_panels`): Meshes opens an open or
//! saved document, Slots shows or hides each clothing slot and picks which
//! alternative it shows, and Clips plays an animation. Slots and clips change
//! only the picture; the document keeps its own active parts and rest pose.
//! The fill draws each face in its part's colour, or through its UVs when the
//! document has a texture.
//!
//! The editor does not link the mesh stack. The program hands it a
//! [`MeshSource`], functions over plain data.

use std::collections::{BTreeMap, BTreeSet};

use genos_scene::{MeshSnapshot, SnapshotPose};
use genos_ui::Rect;

use super::live::OrbitCamera;
use super::viewer_bones::BoneFocus;
use super::viewer_shade::{self, PreviewMaterial};
use super::{inside, Editor};
use genos_ecs::SceneHandle;

/// An animator's sliders: set one when given, then each parameter's name, value, min and max.
pub type AnimSliders = fn(&str, Option<(&str, f32)>) -> Vec<(String, f32, f32, f32)>;

/// Where the editor reads open mesh documents.
#[derive(Clone, Copy)]
pub struct MeshSource {
    /// The names of the open documents.
    pub names: fn() -> Vec<String>,
    /// The revision of one, or `None` when it is not open.
    pub revision: fn(&str) -> Option<u64>,
    /// One as the viewer draws it.
    pub snapshot: fn(&str) -> Result<MeshSnapshot, String>,
    /// One posed by a clip at a time in seconds (looping).
    pub pose: fn(&str, &str, f32) -> Result<SnapshotPose, String>,
    /// Saved documents that can be opened, as paths.
    pub files: fn() -> Vec<String>,
    /// Open a saved document; replies with the name it is open under.
    pub open_file: fn(&str) -> Result<String, String>,
    /// Take a document back to one of its checkpoints (undoable).
    pub checkpoint: fn(&str, &str) -> Result<(), String>,
    /// The document's animator sliders, after setting one when given: name,
    /// value, min, max. Empty when it has no animator playing.
    pub anim: AnimSliders,
    /// Show an option in a slot (document, slot, option) without editing the
    /// document, so a held weapon's hand poses and IK targets play.
    pub wear: fn(&str, &str, &str) -> Result<(), String>,
    /// Run a weapon action on a document a `.weapon` mechanism drives (or
    /// read its state with `{}`); replies with the weapon's state.
    pub weapon: fn(&str, &genos_json::Value) -> Result<genos_json::Value, String>,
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


pub use genos_scene::ViewChannel;

/// What the GPU mesh viewer needs for one frame.
#[derive(Clone, Copy, Debug)]
pub struct ViewerState<'a> {
    pub doc: &'a str,
    pub look: u64,
    /// Increments only when the visible topology or bind-pose vertices change
    /// (slot toggles, document edits), not on GPU-skinned pose ticks.
    pub topology: u64,
    /// Unmodified bind-pose positions matching `snapshot.faces` for GPU skinning.
    pub rest_positions: &'a [[f32; 3]],
    pub snapshot: &'a MeshSnapshot,
    pub camera: OrbitCamera,
    pub solid: bool,
    pub material: PreviewMaterial,
    pub channel: ViewChannel,
    /// Aiming down a sight (`docs/systems/scopes.md`): the editor puts the eye
    /// on the sight's line and draws the optic's lens.
    pub ads: Option<&'a AdsView>,
}

/// An aim through one of the weapon's sights, set by `viewer_view {"ads": ...}`.
#[derive(Clone, Debug, PartialEq)]
pub struct AdsView {
    /// The `.weapon` sight: `primary` or `offset`.
    pub sight: String,
    /// The eye's offset from the optic's eye point, millimetres: right, up, back.
    pub eye_mm: [f32; 3],
    /// A test chart this many metres down the sight line; none draws no chart.
    pub chart_m: Option<f32>,
    /// The camera's vertical field of view at 1x, degrees.
    pub fov_deg: f32,
}

impl AdsView {
    /// `{"sight": "primary", "eye": [x, y, z] mm, "chart": metres, "fov": degrees}`.
    ///
    /// # Errors
    /// A field of the wrong type.
    pub fn from_json(value: &genos_json::Value) -> Result<Self, String> {
        let sight = value.get("sight").map_or(Ok("primary"), |v| v.as_str().ok_or("ads sight is text"))?.to_owned();
        let mut eye_mm = [0.0f32; 3];
        if let Some(eye) = value.get("eye") {
            let list = eye.as_array().ok_or("ads eye is [right, up, back] in mm")?;
            if list.len() != 3 {
                return Err("ads eye is [right, up, back] in mm".into());
            }
            for (o, v) in eye_mm.iter_mut().zip(list) {
                *o = super::px(v.as_f64().ok_or("ads eye is three numbers")?)?;
            }
        }
        let chart_m = match value.get("chart") {
            None | Some(genos_json::Value::Null) => None,
            Some(v) => Some(super::px(v.as_f64().ok_or("ads chart is metres")?)?.max(1.0)),
        };
        let fov_deg = match value.get("fov") {
            None | Some(genos_json::Value::Null) => 60.0,
            Some(v) => super::px(v.as_f64().ok_or("ads fov is degrees")?)?.clamp(10.0, 120.0),
        };
        Ok(Self { sight, eye_mm, chart_m, fov_deg })
    }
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
#[expect(clippy::struct_excessive_bools, reason = "view switches and pointer state stay independent")]
pub(super) struct Viewer {
    pub doc: String,
    pub snapshot: MeshSnapshot,
    /// What is drawn: the snapshot less hidden slots, posed by the clip.
    pub shown: MeshSnapshot,
    /// The unique edges of the shown faces.
    pub edges: Vec<[u32; 2]>,
    /// Slots hidden in the picture.
    pub hidden_slots: BTreeSet<String>,
    /// Per slot, the alternative the picture shows in place of the document's active one.
    pub wearing: BTreeMap<String, String>,
    /// The rest positions with the shown options' slot shapes on: what the
    /// picture skins from (`docs/systems/slot-hides-and-shapes.md`).
    pub worn_rest: Vec<[f32; 3]>,
    /// The clip the picture is posed by, and where in it.
    pub clip: Option<String>,
    pub time: f32,
    pub playing: bool,
    pub(super) pose: Option<SnapshotPose>,
    pub(super) last_tick: Option<std::time::Instant>,
    /// The drawer open on the left, if any.
    pub drawer: Option<super::viewer_panels::Drawer>,
    pub(super) slider: Option<super::viewer_panels::SliderDrag>,
    /// The first drawer row shown.
    pub scroll: usize,
    /// The saved documents, read when the Meshes drawer opens.
    pub files: Vec<String>,
    /// Counts every change to what is shown, so the fill knows to draw again.
    pub(super) look: u64,
    /// Counts changes to visible topology or bind-pose geometry (not pose-only ticks).
    pub(super) topology: u64,
    /// Value of `look` for which `shown.positions` has been CPU-skinned.
    pub(super) cpu_skinned_look: u64,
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
    /// Which PBR / diagnostic channel is displayed.
    pub channel: ViewChannel,
    /// Aiming down a sight; none is the orbit view.
    pub ads: Option<AdsView>,
    /// The last fill: what it was made for, its rectangles, the pixels it covers, and its depth.
    shaded: Option<Shaded>,
    /// The last key drawn by the GPU path, for counting redraws.
    gpu_key: Option<ShadeKey>,
    /// How many times the fill was made since the viewer opened.
    pub renders: u32,
    /// Show every bone's name, not only the hovered one.
    pub names: bool,
    /// The extra overlays popover is open.
    pub more: bool,
    /// The check list drawer is open.
    pub checks_open: bool,
    pub checks: super::viewer_checks::Status,
    pub selected: Option<u32>,
    /// A `selected_bone` name kept until that bone exists in the snapshot.
    pending_selected: Option<String>,
    pub hovered: Option<u32>,
    pub pointer: [f32; 2],
    /// Where a press on the picture began, until it becomes an orbit or a click.
    pub press: Option<[f32; 2]>,
}

/// The scene camera and selection as they were when the view opened.
#[derive(Clone, Debug)]
pub(super) struct ViewerRestore {
    pub camera: super::live::OrbitCamera,
    pub selection: Option<SceneHandle>,
    pub extra: Vec<SceneHandle>,
}

/// What a fill was made for. Any change to these draws it again.
#[derive(Clone, Copy, PartialEq)]
struct ShadeKey {
    look: u64,
    view: [f32; 6],
    size: [f32; 2],
    material: PreviewMaterial,
    channel: ViewChannel,
}

struct Shaded {
    key: ShadeKey,
    paints: Vec<genos_ui::Paint>,
    depth: Vec<f32>,
    size: [usize; 2],
}

impl Viewer {
    pub(super) fn state(&self) -> ViewerState<'_> {
        ViewerState {
            doc: &self.doc,
            look: self.look,
            topology: self.topology,
            rest_positions: &self.worn_rest,
            snapshot: &self.shown,
            camera: self.camera,
            solid: self.solid,
            material: self.material,
            channel: self.channel,
            ads: self.ads.as_ref(),
        }
    }

    pub(super) fn new(snapshot: MeshSnapshot) -> Self {
        let mut viewer = Self {
            doc: snapshot.name.clone(),
            // reshow builds the visible mesh and its edges after resolving slots.
            edges: Vec::new(),
            shown: MeshSnapshot::default(),
            snapshot,
            hidden_slots: BTreeSet::new(),
            wearing: BTreeMap::new(),
            worn_rest: Vec::new(),
            clip: None,
            time: 0.0,
            playing: false,
            pose: None,
            last_tick: None,
            drawer: None,
            slider: None,
            scroll: 0,
            files: Vec::new(),
            look: 0,
            topology: 0,
            cpu_skinned_look: 0,
            camera: OrbitCamera { target: super::Vec3::new(0.0, 0.0, 0.0), yaw: 0.7, pitch: -0.45, distance: 3.0 },
            radius: 1.0,
            overlays: Overlays { wire: false, bones: true, weights: false, seams: false },
            fresh: 0,
            updates: 0,
            error: None,
            orbiting: false,
            solid: true,
            material: PreviewMaterial::default(),
            channel: ViewChannel::Lit,
            ads: None,
            shaded: None,
            gpu_key: None,
            renders: 0,
            names: false,
            more: false,
            checks_open: false,
            checks: super::viewer_checks::Status::Ready,
            selected: None,
            pending_selected: None,
            hovered: None,
            pointer: [0.0, 0.0],
            press: None,
        };
        viewer.fit();
        viewer.reshow();
        viewer
    }

    /// Centre on the mesh and back off until it fills the picture.
    pub(super) fn fit(&mut self) {
        let (centre, radius) = self.snapshot.bounds();
        self.radius = radius;
        self.camera.target = super::Vec3::new(centre[0], centre[1], centre[2]);
        self.camera.distance = fit_distance(radius);
    }

    fn shade_key(&self, area: Rect) -> ShadeKey {
        let camera = self.camera;
        ShadeKey {
            look: self.look,
            view: [camera.target.x, camera.target.y, camera.target.z, camera.yaw, camera.pitch, camera.distance],
            size: [area.w, area.h],
            material: self.material,
            channel: self.channel,
        }
    }

    /// Record a GPU draw for `area`, counting a redraw only when inputs changed.
    pub(super) fn note_gpu_render(&mut self, area: Rect) {
        let key = self.shade_key(area);
        if self.gpu_key != Some(key) {
            self.gpu_key = Some(key);
            self.renders += 1;
        }
    }

    /// The fill's rectangles for `area`, drawn again only when something it
    /// shows changed.
    pub(super) fn solid_paints(&mut self, area: Rect) -> &[genos_ui::Paint] {
        let camera = self.camera;
        let key = self.shade_key(area);
        if self.shaded.as_ref().is_none_or(|made| made.key != key) {
            let size = [viewer_shade::cells(area.w), viewer_shade::cells(area.h)];
            let picture = camera.picture(viewer_shade::float(size[0]), viewer_shade::float(size[1]));
            let image = viewer_shade::render_channel(&self.shown, &picture, size, &self.material, self.channel);
            let paints = viewer_shade::paints(&image, area);
            self.shaded = Some(Shaded { key, paints, depth: image.depth, size });
            self.renders += 1;
        }
        self.shaded.as_ref().map_or(&[], |made| made.paints.as_slice())
    }

    /// The fill's depth buffer, once [`Self::solid_paints`] has run for this size.
    pub(super) fn shade_depth(&self) -> Option<(&[f32], [usize; 2])> {
        self.shaded.as_ref().map(|made| (made.depth.as_slice(), made.size))
    }

    pub(super) fn focus(&self) -> BoneFocus {
        BoneFocus { hovered: self.hovered, selected: self.selected }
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
        let grew = radius > self.radius * 1.2 + 0.05;
        let larger = radius > self.radius * 1.05;
        self.snapshot = snapshot;
        if self.clip.as_ref().is_some_and(|clip| !self.snapshot.clips.iter().any(|c| &c.name == clip)) {
            self.clip = None;
            self.pose = None;
            self.playing = false;
        }
        self.reshow();
        self.radius = radius;
        if grew {
            // The document was empty or small when the view opened; the agent has
            // since built the mesh. Fit the new bounds and keep the orbit.
            self.fit();
        } else if larger {
            // Pull back if the new mesh no longer fits; leave the orbit where it is.
            // A new revision of the same size (a weapon's finish, a material)
            // keeps a close-up where it is.
            self.camera.distance = self.camera.distance.max(fit_distance(radius));
        }
        self.resolve_selected();
        self.fresh = FRESH_FRAMES;
        self.updates += 1;
        self.error = None;
    }

    fn resolve_selected(&mut self) {
        let Some(name) = self.pending_selected.as_deref() else { return };
        self.selected = self.snapshot.bones.iter().position(|bone| bone.name == name).and_then(|i| u32::try_from(i).ok());
    }
}

/// The floating chrome over the full-screen picture.
pub(super) struct Layout {
    /// The whole window, which is also the picture.
    pub area: Rect,
    pub title: Rect,
    pub close: Rect,
    /// Always-visible view switches, plus View, Checks and Close.
    pub buttons: Vec<(&'static str, &'static str, Rect)>,
    /// Extra overlays, only when the View popover is open.
    pub more: Vec<(&'static str, &'static str, Rect)>,
    pub more_box: Rect,
    pub checks: Rect,
    /// The drawer on the left, and its rows top to bottom.
    pub drawer: Rect,
    pub rows: Vec<Rect>,
}

const MARGIN: f32 = 10.0;
const ROW: f32 = crate::widgets::ROW_H;
const CHECK_ROWS: f32 = 8.0;

fn button_row(ids: &[(&'static str, &'static str)], mut x: f32, y: f32, rightward: bool) -> (Vec<(&'static str, &'static str, Rect)>, f32) {
    let mut buttons = Vec::new();
    for &(id, label) in ids {
        let width = crate::widgets::text_width(label) + 14.0;
        if !rightward {
            x -= width;
        }
        buttons.push((id, label, Rect { x, y, w: width, h: ROW }));
        if rightward {
            x += width + 4.0;
        } else {
            x -= 4.0;
        }
    }
    (buttons, x)
}

impl Layout {
    /// Chrome over the full window `content`.
    pub(super) fn new(content: Rect, documents: usize, more_open: bool, checks_open: bool, drawer_rows: usize) -> Self {
        let area = content;
        let title = Rect { x: content.x + MARGIN, y: content.y + MARGIN, w: (content.w * 0.45).max(80.0), h: ROW };
        let y = content.y + MARGIN;
        let (mut buttons, x) = button_row(&[("close", "Close")], content.x + content.w - MARGIN, y, false);
        let (extra, x) = button_row(
            &[("checks", "Checks"), ("view", "View"), ("bones", "Bones"), ("wire", "Wire"), ("solid", "Solid"), ("clips", "Clips"), ("weapon", "Weapon"), ("slots", "Slots"), ("versions", "Versions"), ("meshes", "Meshes")],
            x,
            y,
            false,
        );
        buttons.extend(extra);
        let mut more = Vec::new();
        let more_box;
        if more_open {
            let mut ids = vec![("weights", "Weights"), ("seams", "Seams"), ("names", "Names"), ("fit", "Fit")];
            if documents > 1 {
                ids.extend([("prev", "<"), ("next", ">")]);
            }
            let width = ids.iter().map(|(_, label)| crate::widgets::text_width(label) + 16.0).fold(0.0_f32, f32::max).max(80.0);
            let height = f32::from(u16::try_from(ids.len()).unwrap_or(u16::MAX)) * (ROW + 2.0) + 8.0;
            let view = buttons.iter().find(|(id, ..)| *id == "view").map_or(title, |(_, _, r)| *r);
            more_box = Rect { x: (view.x + view.w - width).max(content.x + 4.0), y: view.y + view.h + 6.0, w: width, h: height };
            let mut row = more_box.y + 4.0;
            for (id, label) in ids {
                more.push((id, label, Rect { x: more_box.x + 4.0, y: row, w: more_box.w - 8.0, h: ROW }));
                row += ROW + 2.0;
            }
        } else {
            more_box = Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
        }
        let checks_w = 320.0_f32.min(content.w * 0.4).max(160.0);
        let checks = if checks_open {
            Rect { x: content.x + content.w - checks_w - MARGIN, y: y + ROW + 8.0, w: checks_w, h: (CHECK_ROWS * ROW + 10.0).min(content.h - ROW - 24.0) }
        } else {
            Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }
        };
        let _ = x;
        let (drawer, rows) = drawer_rects(content, title, drawer_rows);
        Self { area, title, close: buttons.iter().find(|(id, ..)| *id == "close").map_or(title, |(_, _, r)| *r), buttons, more, more_box, checks, drawer, rows }
    }

    /// True when the pointer is over chrome that should not start an orbit.
    pub(super) fn over_chrome(&self, x: f32, y: f32) -> bool {
        inside(self.close, x, y)
            || self.buttons.iter().any(|(_, _, rect)| inside(*rect, x, y))
            || self.more.iter().any(|(_, _, rect)| inside(*rect, x, y))
            || (self.more_box.w > 0.0 && inside(self.more_box, x, y))
            || (self.checks.w > 0.0 && inside(self.checks, x, y))
            || (self.drawer.w > 0.0 && inside(self.drawer, x, y))
    }
}

/// The drawer under the title, as many rows as fit up to `wanted`.
fn drawer_rects(content: Rect, title: Rect, wanted: usize) -> (Rect, Vec<Rect>) {
    if wanted == 0 {
        return (Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }, Vec::new());
    }
    let top = title.y + title.h + 8.0;
    let room = (content.y + content.h - top - 40.0).max(ROW);
    let fit = (1..=wanted).take_while(|n| f32::from(u16::try_from(*n).unwrap_or(u16::MAX)) * ROW + 8.0 <= room).last().unwrap_or(1);
    let width = 300.0_f32.min(content.w * 0.4).max(180.0);
    let drawer = Rect { x: content.x + MARGIN, y: top, w: width, h: f32::from(u16::try_from(fit).unwrap_or(u16::MAX)) * ROW + 8.0 };
    let rows = (0..fit).map(|n| Rect { x: drawer.x + 4.0, y: drawer.y + 4.0 + f32::from(u16::try_from(n).unwrap_or(u16::MAX)) * ROW, w: drawer.w - 8.0, h: ROW }).collect();
    (drawer, rows)
}

impl Editor {
    /// True while the full-screen mesh viewer is open.
    #[must_use]
    pub fn viewer_open(&self) -> bool {
        self.viewer.is_some()
    }

    /// Tell the editor where open mesh documents are. The mesh viewer opens
    /// only once this is set.
    pub fn set_mesh_source(&mut self, source: MeshSource) {
        self.mesh_load.cancel();
        self.mesh_source = Some(source);
    }

    /// Open the viewer on the open mesh document `doc`, or switch it to that one.
    ///
    /// # Errors
    ///
    /// The editor has no mesh source, or no document is open by that name.
    pub fn open_viewer(&mut self, doc: &str) -> Result<(), String> {
        let source = self.mesh_source.ok_or("this program has no mesh documents to open")?;
        self.mesh_load.cancel();
        self.show_mesh(Viewer::new((source.snapshot)(doc)?));
        Ok(())
    }

    pub(super) fn show_mesh(&mut self, mut viewer: Viewer) {
        self.stop_play();
        self.mesh_checks.reset(&mut viewer);
        if self.viewer.is_none() {
            self.viewer_restore = Some(ViewerRestore {
                camera: self.live.camera,
                selection: self.selection,
                extra: self.extra.clone(),
            });
        }
        let overlays = self.viewer.as_ref().map(|viewer| (viewer.overlays, viewer.solid, viewer.material, viewer.channel, viewer.names, viewer.drawer, viewer.files.clone()));
        if let Some((overlays, solid, material, channel, names, drawer, files)) = overlays {
            viewer.overlays = overlays;
            viewer.solid = solid;
            viewer.material = material;
            viewer.channel = channel;
            viewer.names = names;
            viewer.drawer = drawer;
            viewer.files = files;
        }
        self.viewer = Some(viewer);
    }

    /// Close the viewer and put the scene camera and the selection back.
    pub fn close_viewer(&mut self) {
        self.mesh_load.cancel();
        self.viewer_waits = None;
        self.viewer_wait_view = None;
        self.viewer = None;
        if let Some(restore) = self.viewer_restore.take() {
            self.live.camera = restore.camera;
            self.selection = restore.selection;
            self.extra = restore.extra;
        }
    }

    /// Tell the editor whether the program renders the mesh viewer on the GPU.
    /// When true, `paint` skips the CPU backdrop and software fill pass.
    pub fn set_viewer_gpu(&mut self, enabled: bool) {
        self.viewer_gpu = enabled;
    }

    /// The open mesh viewer's current geometry, camera, and preview material.
    #[must_use]
    pub fn viewer_state(&self) -> Option<ViewerState<'_>> {
        self.viewer.as_ref().map(Viewer::state)
    }

    /// The document the viewer shows, when it is open.
    #[must_use]
    pub fn viewer_document(&self) -> Option<&str> {
        self.viewer.as_ref().map(|viewer| viewer.doc.as_str())
    }

    /// Follow the document: a newer revision is drawn the frame it appears.
    pub(super) fn refresh_viewer(&mut self) {
        self.poll_mesh();
        if self.mesh_load.busy() {
            return;
        }
        let Some(source) = self.mesh_source else { return };
        if let Some(doc) = self.viewer_waits.clone().filter(|doc| (source.revision)(doc).is_some()) {
            self.viewer_waits = None;
            if self.open_viewer(&doc).is_ok() {
                if let Some(view) = self.viewer_wait_view.take() {
                    let _ = self.viewer_view(&view);
                }
            }
        }
        self.tick_clip();
        let Some(viewer) = self.viewer.as_mut().filter(|viewer| !viewer.doc.is_empty()) else { return };
        viewer.fresh = viewer.fresh.saturating_sub(1);
        match (source.revision)(&viewer.doc) {
            None => viewer.error = Some(format!("{} is no longer open", viewer.doc)),
            Some(revision) if revision != viewer.snapshot.revision || viewer.error.is_some() => {
                match (source.snapshot)(&viewer.doc) {
                    Ok(snapshot) => {
                        viewer.replace(snapshot);
                        self.mesh_checks.reset(viewer);
                    }
                    Err(err) => viewer.error = Some(err),
                }
            }
            Some(_) => {}
        }
        self.mesh_checks.poll(viewer);
    }

    /// The viewer's picture box `[x, y, w, h]` in window pixels, when it is open.
    #[must_use]
    pub fn viewer_picture_box(&self) -> Option<[f32; 4]> {
        self.viewer.as_ref()?;
        let area = super::view_rect(self.viewport);
        Some([area.x, area.y, area.w, area.h])
    }

    pub(super) fn viewer_layout(&self, content: Rect) -> Option<Layout> {
        let viewer = self.viewer.as_ref()?;
        let documents = self.mesh_names().len();
        let rows = self.drawer_rows().len();
        Some(Layout::new(content, documents, viewer.more, viewer.checks_open, rows))
    }

    /// A pointer frame while the full-screen view is open. It always takes the event.
    pub(super) fn viewer_input(&mut self, content: Rect, input: &super::live::EditorInput, dx: f32, dy: f32, pressed: bool) -> Result<bool, String> {
        if self.drag_slider(input.x, input.buttons[0]) {
            return Ok(true);
        }
        let Some(layout) = self.viewer_layout(content) else { return Ok(false) };
        let (x, y) = (input.x, input.y);
        if let Some(viewer) = self.viewer.as_mut() {
            viewer.pointer = [x, y];
            let picture = viewer.camera.picture(layout.area.w, layout.area.h);
            viewer.hovered = super::viewer_bones::pick(&viewer.shown, &picture, layout.area, [x, y]);
        }
        if let Some(viewer) = self.viewer.as_mut().filter(|viewer| viewer.orbiting) {
            if input.buttons[0] {
                viewer.orbit(dx, dy);
            } else {
                viewer.orbiting = false;
                viewer.press = None;
            }
            return Ok(true);
        }
        if input.wheel != 0.0 && layout.drawer.w > 0.0 && inside(layout.drawer, x, y) {
            self.scroll_drawer(input.wheel, layout.rows.len());
        } else if input.wheel != 0.0 && !layout.over_chrome(x, y) {
            if let Some(viewer) = self.viewer.as_mut() {
                viewer.zoom(input.wheel);
            }
        }
        if !input.buttons[0] {
            if let Some(viewer) = self.viewer.as_mut() {
                if let Some(from) = viewer.press.take() {
                    if !viewer.orbiting && (x - from[0]).hypot(y - from[1]) < super::camera::DRAG_START {
                        viewer.selected = viewer.hovered;
                    }
                }
                viewer.orbiting = false;
            }
        }
        if let Some(viewer) = self.viewer.as_mut().filter(|viewer| viewer.press.is_some() && input.buttons[0] && !viewer.orbiting) {
            if let Some(from) = viewer.press {
                if (x - from[0]).hypot(y - from[1]) >= super::camera::DRAG_START {
                    viewer.orbiting = true;
                    viewer.orbit(dx, dy);
                }
            }
            return Ok(true);
        }
        if !pressed {
            return Ok(true);
        }
        if inside(layout.close, x, y) || layout.buttons.iter().any(|(id, _, rect)| *id == "close" && inside(*rect, x, y)) {
            self.close_viewer();
            return Ok(true);
        }
        let hit = layout.buttons.iter().chain(layout.more.iter()).find(|(_, _, rect)| inside(*rect, x, y)).map(|(id, ..)| *id);
        if let Some(id) = hit {
            return self.viewer_button(id).map(|()| true);
        }
        if let Some(row) = layout.rows.iter().position(|rect| inside(*rect, x, y)) {
            if let Some(rect) = layout.rows.get(row).copied() {
                if self.drawer_slide(row, rect, x) {
                    return Ok(true);
                }
            }
            return self.drawer_click(row).map(|()| true);
        }
        if layout.over_chrome(x, y) {
            return Ok(true);
        }
        if let Some(viewer) = self.viewer.as_mut() {
            viewer.press = Some([x, y]);
            viewer.more = false;
        }
        Ok(true)
    }

    /// A press on one of the view's buttons: a view control, never an edit.
    pub(super) fn viewer_button(&mut self, id: &str) -> Result<(), String> {
        let Some(viewer) = self.viewer.as_mut() else { return Err("the viewer is not open".into()) };
        match id {
            "solid" => viewer.solid = !viewer.solid,
            "wire" => viewer.overlays.wire = !viewer.overlays.wire,
            "bones" => viewer.overlays.bones = !viewer.overlays.bones,
            "weights" => viewer.overlays.weights = !viewer.overlays.weights,
            "seams" => viewer.overlays.seams = !viewer.overlays.seams,
            "names" => viewer.names = !viewer.names,
            "view" => viewer.more = !viewer.more,
            "checks" => viewer.set_checks_open(!viewer.checks_open),
            "fit" => viewer.fit(),
            "meshes" | "slots" | "clips" | "weapon" | "versions" => return self.toggle_drawer(id),
            "close" => {
                self.close_viewer();
                return Ok(());
            }
            "prev" | "next" => return self.request_mesh(super::viewer_load::Target::Document(self.step_name(id == "next")?)),
            other => return Err(format!("the viewer has no button {other}")),
        }
        Ok(())
    }

    /// Show the next or the previous open document.
    fn step_name(&self, forward: bool) -> Result<String, String> {
        let current = self.viewer.as_ref().map(|viewer| viewer.doc.clone()).ok_or("the viewer is not open")?;
        let names = self.mesh_names();
        let at = names.iter().position(|name| *name == current).unwrap_or(0);
        let count = names.len().max(1);
        let next = if forward { (at + 1) % count } else { (at + count - 1) % count };
        names.get(next).cloned().ok_or_else(|| "no mesh documents".into())
    }

    /// The viewer's state as the agent reads it.
    pub(super) fn viewer_json(&self) -> genos_json::Value {
        use genos_json::{array, bool as flag, float as number, int, object, string, Value};
        let loading = self.mesh_load.pending().map_or(Value::Null, |s| string(s.to_owned()));
        let load_error = self.mesh_load.error.clone().map_or(Value::Null, string);
        let Some(viewer) = &self.viewer else {
            return object([("open", flag(false)), ("loading", loading), ("load_error", load_error), ("waiting_for", self.viewer_waits.clone().map_or(Value::Null, string))]);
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
            ("loading", loading),
            ("load_error", load_error),
            ("doc", string(viewer.doc.clone())),
            ("kind", string(snapshot.kind.clone())),
            ("revision", int(i64::try_from(snapshot.revision).unwrap_or(i64::MAX))),
            ("updates", int(i64::from(viewer.updates))),
            ("vertices", count(snapshot.positions.len())),
            ("faces", count(snapshot.faces.len())),
            ("bones", count(snapshot.bones.len())),
            ("seams", count(snapshot.seams.len())),
            ("fullscreen", flag(true)),
            ("renderer", string(if self.viewer_gpu { "gpu" } else { "cpu" })),
            ("ads", viewer.ads.as_ref().map_or(genos_json::Value::Null, |a| string(format!("{} eye {:?} mm chart {:?} m fov {} deg", a.sight, a.eye_mm, a.chart_m, a.fov_deg)))),
            ("solid", flag(viewer.solid)),
            ("channel", string(viewer.channel.name())),
            ("renders", int(i64::from(viewer.renders))),
            ("metallic", number(f64::from(viewer.material.metallic))),
            ("roughness", number(f64::from(viewer.material.roughness))),
            ("wire", flag(viewer.overlays.wire)),
            ("show_bones", flag(viewer.overlays.bones)),
            ("show_weights", flag(viewer.overlays.weights)),
            ("show_seams", flag(viewer.overlays.seams)),
            ("names", flag(viewer.names)),
            ("checks_open", flag(viewer.checks_open)),
            ("checks_status", string(viewer.checks_status())),
            ("checks_error", viewer.checks_error().map_or(Value::Null, |reason| string(reason.to_owned()))),
            ("selected_bone", viewer.selected.and_then(|i| viewer.snapshot.bones.get(usize::try_from(i).ok()?)).map_or(Value::Null, |b| string(b.name.clone()))),
            ("hovered_bone", viewer.hovered.and_then(|i| viewer.snapshot.bones.get(usize::try_from(i).ok()?)).map_or(Value::Null, |b| string(b.name.clone()))),
            ("yaw", number(f64::from(viewer.camera.yaw))),
            ("pitch", number(f64::from(viewer.camera.pitch))),
            ("distance", number(f64::from(viewer.camera.distance))),
            ("target", array(vec![number(f64::from(viewer.camera.target.x)), number(f64::from(viewer.camera.target.y)), number(f64::from(viewer.camera.target.z))])),
            ("error", viewer.error.as_ref().map_or(Value::Null, |text| string(text.clone()))),
            ("checks", array(checks)),
            ("textured", flag(snapshot.texture.is_some())),
            (
                "maps",
                object([
                    ("albedo", flag(snapshot.texture.is_some())),
                    ("normal", flag(snapshot.normal_map.is_some())),
                    ("ao", flag(snapshot.ao_map.is_some())),
                    ("roughness", flag(snapshot.roughness_map.is_some())),
                    ("metallic", flag(snapshot.metallic_map.is_some())),
                ]),
            ),
            ("held_maps", count(snapshot.held_maps.len())),
            ("shown_map_sets", count(viewer.shown.map_sets().len())),
            ("shown_textured_sets", count(viewer.shown.map_sets().into_iter().filter(|set| viewer.shown.maps(*set).texture.is_some()).count())),
            ("coloured_faces", count(snapshot.face_colors.iter().filter(|c| c.is_some()).count())),
            ("shown_faces", count(viewer.shown.faces.len())),
            ("shown_centre", array(viewer.shown.bounds().0.iter().map(|c| number(f64::from(*c))).collect())),
            ("drawer", viewer.drawer.map_or(Value::Null, |d| string(d.name()))),
            ("weapon", self.mesh_source.filter(|_| !self.mesh_load.busy()).and_then(|source| (source.weapon)(&viewer.doc, &Value::Object(Vec::new())).ok()).unwrap_or(Value::Null)),
            ("slots", self.slots_json()),
            ("clips", array(snapshot.clips.iter().map(|c| object([("name", string(c.name.clone())), ("duration", number(f64::from(c.duration)))])).collect())),
            ("checkpoints", array(snapshot.checkpoints.iter().map(|c| object([("name", string(c.name.clone())), ("note", string(c.note.clone())), ("current", flag(c.current)), ("kept", flag(c.kept))])).collect())),
            ("clip", viewer.clip.clone().map_or(Value::Null, string)),
            ("time", number(f64::from(viewer.time))),
            ("playing", flag(viewer.playing)),
            ("rows", array(self.drawer_rows().into_iter().map(|row| string(row.label)).collect())),
        ])
    }

    /// The `editor_viewer` tool: run one viewer action when `do` names one
    /// (`open_viewer`, `close_viewer`, `viewer_view`, `open_browser`,
    /// `open_file`, `viewer_step`), then reply with what the viewer shows,
    /// as `inspect` reports it. An agent reads what the person sees.
    ///
    /// # Errors
    /// `do` is not a viewer action, or the action is refused.
    pub fn viewer_call(&mut self, request: &genos_json::Value) -> Result<genos_json::Value, String> {
        if let Some(action) = request.get("do") {
            let action = action.as_str().ok_or("do is a viewer action name")?;
            self.drive_viewer(action, request)
                .ok_or_else(|| format!("{action} is not a viewer action: open_viewer, close_viewer, viewer_view, open_browser, open_file or viewer_step"))??;
        } else if request.get("channel").is_some() || request.get("checks").is_some() {
            self.viewer_view(request)?;
        }
        if let Some(viewer) = self.viewer.as_mut().filter(|_| !self.mesh_load.busy()) {
            self.mesh_checks.poll(viewer);
        }
        Ok(self.viewer_json())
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
            "open_browser" => self.open_browser(),
            "open_file" => match value.get("path").and_then(genos_json::Value::as_str) {
                Some(path) => self.open_file(path),
                None => Err("open_file needs path".into()),
            },
            "viewer_step" => self.step_name(flag("back") != Some(true)).and_then(|name| self.open_viewer(&name)),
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
        match value.get("ads") {
            None => {}
            Some(genos_json::Value::Null) => viewer.ads = None,
            Some(ads) => viewer.ads = Some(AdsView::from_json(ads)?),
        }
        if let Some(open) = flag("checks") {
            viewer.set_checks_open(open);
        }
        let switches = [
            (&mut viewer.overlays.wire, "wire"),
            (&mut viewer.overlays.bones, "bones"),
            (&mut viewer.overlays.weights, "weights"),
            (&mut viewer.overlays.seams, "seams"),
            (&mut viewer.solid, "solid"),
            (&mut viewer.names, "names"),
        ];
        for (field, name) in switches {
            if let Some(on) = flag(name) {
                *field = on;
            }
        }
        if let Some(target) = value.get("target").and_then(genos_json::Value::as_array) {
            let point: Vec<f32> = target.iter().filter_map(genos_json::Value::as_f64).filter_map(|c| super::px(c).ok()).collect();
            let [x, y, z] = point[..] else { return Err("target is [x, y, z]".into()) };
            viewer.camera.target = super::Vec3::new(x, y, z);
        }
        if let Some(yaw) = number("yaw") {
            viewer.camera.yaw = super::px(yaw)?;
        }
        if let Some(pitch) = number("pitch") {
            viewer.camera.pitch = super::px(pitch)?.clamp(-1.5, 1.5);
        }
        if let Some(distance) = number("distance") {
            // A request may come closer than the wheel does: a close-up of one part of a large mesh.
            viewer.camera.distance = super::px(distance)?.clamp(viewer.radius * 0.01, viewer.radius * 40.0);
        }
        if let Some(metallic) = number("metallic") {
            viewer.material.metallic = super::px(metallic)?.clamp(0.0, 1.0);
        }
        if let Some(roughness) = number("roughness") {
            viewer.material.roughness = super::px(roughness)?.clamp(0.0, 1.0);
        }
        if let Some(channel) = value.get("channel") {
            let name = channel.as_str().ok_or("channel is lit, albedo, normal, ao or roughness")?;
            viewer.channel = ViewChannel::parse(name)?;
        }
        if let Some(colour) = value.get("base_color").and_then(genos_json::Value::as_array) {
            let channels: Vec<f32> = colour.iter().filter_map(genos_json::Value::as_f64).filter_map(|c| super::px(c).ok()).collect();
            let [red, green, blue] = channels[..] else { return Err("base_color is [red, green, blue]".into()) };
            viewer.material.base = [red.clamp(0.0, 1.0), green.clamp(0.0, 1.0), blue.clamp(0.0, 1.0)];
        }
        self.view_panels(value)?;
        let viewer = self.viewer.as_mut().ok_or("the viewer is not open")?;
        if let Some(name) = value.get("selected_bone").and_then(genos_json::Value::as_str) {
            if name.is_empty() {
                viewer.pending_selected = None;
                viewer.selected = None;
            } else {
                viewer.pending_selected = Some(name.to_owned());
                viewer.resolve_selected();
                if viewer.selected.is_none() && !viewer.snapshot.bones.is_empty() {
                    return Err(format!("no bone named {name}"));
                }
            }
        }
        Ok(())
    }
}
