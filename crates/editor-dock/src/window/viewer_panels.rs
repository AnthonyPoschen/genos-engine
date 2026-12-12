//! The mesh viewer's drawers: Meshes (open a document, open or saved), Weapon
//! (a document a `.weapon` mechanism drives: its state, the actions, a slider
//! per moving part; the same commands as `viewer_view` `weapon`), Slots
//! (show or hide a clothing slot, pick the alternative it shows), Clips
//! (pose the picture by a clip, playing or held) and Versions (the open
//! document's checkpoints; a press takes the document back to one).
//!
//! Slots and clips change only what the picture shows; Versions changes the
//! document, as one undoable `checkpoint_revert`. The document keeps its
//! active parts and its rest pose; an agent changes those with
//! `mesh_doc_command` (`set_active`, `set_clip`).

use genos_json::{array, bool as flag, object, string, Value};
use genos_scene::MeshSnapshot;

use super::viewer::{Viewer, ViewerRestore};
use super::Editor;

/// Which drawer is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Drawer {
    Meshes,
    Slots,
    Clips,
    Weapon,
    Versions,
}

impl Drawer {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Meshes => "meshes",
            Self::Slots => "slots",
            Self::Clips => "clips",
            Self::Weapon => "weapon",
            Self::Versions => "versions",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "meshes" => Some(Self::Meshes),
            "slots" => Some(Self::Slots),
            "clips" => Some(Self::Clips),
            "weapon" => Some(Self::Weapon),
            "versions" => Some(Self::Versions),
            _ => None,
        }
    }
}

/// What a press on a drawer row does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RowAction {
    OpenDoc(String),
    OpenFile(String),
    ToggleSlot(String),
    Wear { slot: String, part: String },
    Clip(Option<String>),
    Checkpoint(String),
    /// An animator parameter's slider: its name, min and max.
    Param(String, u32, u32),
    /// A weapon action (`fire`, `empty`, `mag_out`, ...).
    Weapon(String),
    /// A weapon part's slider: its role, min and max.
    WeaponPart(String, u32, u32),
    /// The weapon's finish slider: `wear` or `dirt`, 0 to 1.
    Finish(String),
}

/// One drawer row: its text, whether it is the current choice, and its action
/// (`None` for a heading).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DrawerRow {
    pub label: String,
    pub on: bool,
    pub action: Option<RowAction>,
    /// A slider's share, 0 to 1, drawn along the row's right part.
    pub slider: Option<u32>,
}

/// Keep the original slider when the pointer leaves the row during a drag.
pub(super) struct SliderDrag {
    action: RowAction,
    track: genos_ui::Rect,
    last: Option<f64>,
}

fn row(label: String, on: bool, action: Option<RowAction>) -> DrawerRow {
    DrawerRow { label, on, action, slider: None }
}

/// A share 0 to 1 kept in a row as millionths, so the row stays `Eq`.
fn millionths(share: f32) -> u32 {
    format!("{:.0}", (share.clamp(0.0, 1.0) * 1_000_000.0).floor()).parse().unwrap_or(0)
}

/// The slider track inside a drawer row: its right part.
pub(super) fn slider_track(rect: genos_ui::Rect) -> genos_ui::Rect {
    genos_ui::Rect { x: rect.x + rect.w * 0.5, y: rect.y, w: rect.w * 0.5 - 6.0, h: rect.h }
}

/// The clip a weapon document plays its mechanism by.
const WEAPON_CLIP: &str = "weapon";

/// The Weapon drawer's rows from the weapon's state: the state, the actions,
/// and a slider per moving part.
fn weapon_rows(s: &Value, rows: &mut Vec<DrawerRow>) {
    let text = |k: &str| s.get(k).and_then(Value::as_str).unwrap_or("-").to_owned();
    let mag = s.get("mag").and_then(Value::as_i64).map_or_else(|| "out".to_owned(), |n| n.to_string());
    let capacity = s.get("capacity").and_then(Value::as_i64).unwrap_or(0);
    rows.push(row(format!("{}  mag {mag}/{capacity}", text("weapon")), false, None));
    rows.push(row(format!("chamber {}  bolt {}", text("chamber"), text("bolt")), false, None));
    rows.push(row(format!("selector {}  reload {}", text("selector"), text("reload")), false, None));
    if let Some(outcome) = s.get("outcome").and_then(Value::as_str) {
        rows.push(row(format!("last: {outcome}"), false, None));
    }
    if let Some(hand) = s.get("hand").filter(|h| !h.is_null()) {
        let kind = hand.get("kind").and_then(Value::as_str).unwrap_or("-");
        let clip = hand.get("clip").and_then(Value::as_str).unwrap_or("-");
        rows.push(row(format!("hand {kind} ({clip}) {:.2} s", hand.get("time").and_then(Value::as_f64).unwrap_or(0.0)), false, None));
    }
    // A held weapon (on a character) lists its own actions: the hands play reload, rack and release.
    let listed: Vec<String> = s.get("actions").and_then(Value::as_array).map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect());
    let defaults = ["fire", "empty", "mag_out", "mag_in", "rack", "bolt_catch", "selector", "reset"];
    let actions: Vec<String> = if listed.is_empty() { defaults.iter().map(|a| (*a).to_owned()).collect() } else { listed };
    for action in actions {
        let label = match action.as_str() {
            "mag_out" => "Mag out".to_owned(),
            "mag_in" => "Mag in".to_owned(),
            "bolt_catch" => "Bolt catch".to_owned(),
            other => {
                let mut c = other.chars();
                c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
            }
        };
        rows.push(row(format!("  > {label}"), false, Some(RowAction::Weapon(action))));
    }
    rows.push(row("Parts".into(), false, None));
    let bits = |v: f64| u32::from_ne_bytes(super::px(v).unwrap_or(0.0).to_ne_bytes());
    for r in s.get("roles").and_then(Value::as_array).unwrap_or(&[]) {
        let name = r.get("role").and_then(Value::as_str).unwrap_or("?").to_owned();
        let (v, lo, hi) = (r.get("value").and_then(Value::as_f64).unwrap_or(0.0), r.get("min").and_then(Value::as_f64).unwrap_or(0.0), r.get("max").and_then(Value::as_f64).unwrap_or(1.0));
        let unit = r.get("unit").and_then(Value::as_str).unwrap_or("");
        let held = if r.get("held").and_then(Value::as_bool) == Some(true) { " *" } else { "" };
        let shown = if unit == "m" { format!("{:.1} mm", v * 1000.0) } else { format!("{v:.1} deg") };
        let mut line = row(format!("  {name} {shown}{held}"), held == " *", Some(RowAction::WeaponPart(name, bits(lo), bits(hi))));
        let span = hi - lo;
        let share = if span.abs() > 1e-12 { (v - lo) / span } else { 0.0 };
        line.slider = Some(millionths(super::px(share).unwrap_or(0.0)));
        rows.push(line);
    }
    rows.push(row("  > Let parts go".into(), false, Some(RowAction::Weapon("clear_parts".into()))));
    // The finish: wear and dirt drive every part material of the weapon at once.
    let finish = s.get("finish");
    let source = finish.and_then(|f| f.get("source")).and_then(Value::as_str).unwrap_or("baked");
    rows.push(row(format!("Finish ({source})"), false, None));
    for key in ["wear", "dirt"] {
        let value = finish.and_then(|f| f.get(key)).and_then(Value::as_f64);
        let shown = value.map_or_else(|| "as baked".to_owned(), |v| format!("{v:.2}"));
        let mut line = row(format!("  {key} {shown}"), source == "set", Some(RowAction::Finish(key.to_owned())));
        line.slider = Some(millionths(super::px(value.unwrap_or(0.0)).unwrap_or(0.0)));
        rows.push(line);
    }
}

/// The longest step one frame of playback takes, seconds: a stall does not jump the clip.
const LONGEST_STEP: f32 = 0.1;

impl Viewer {
    /// Draw again from the snapshot: hide the faces of hidden slots and of
    /// options not shown, hide the regions the shown options hide, put their
    /// slot shapes on the rest pose, and pose by the clip.
    pub(super) fn reshow(&mut self) {
        let pose = self.clip.as_ref().and(self.pose.as_ref());
        (self.shown, self.worn_rest) = self.snapshot.outfit(&self.wearing, &self.hidden_slots, pose);
        self.edges = self.shown.edges();
        self.topology += 1;
        self.look += 1;
        self.cpu_skinned_look = if self.shown.bone_dual_quats.is_empty() { self.look } else { 0 };
    }

    /// Update only the posed bone palette (and optional CPU positions) on the
    /// already-filtered mesh, keeping topology (`faces`, `face_uvs`, `edges`)
    /// and GPU vertex buffers intact during clip playback.
    pub(super) fn apply_pose(&mut self) {
        let pose = self.clip.as_ref().and(self.pose.as_ref());
        if let Some(pose) = pose {
            if pose.bones.len() == self.shown.bones.len() {
                self.shown.bones.clone_from(&pose.bones);
            }
            self.shown.limit_lines.clone_from(&pose.limit_lines);
            if pose.bone_dual_quats.len() == self.shown.bones.len() && !pose.bone_dual_quats.is_empty() {
                self.shown.bone_dual_quats.clone_from(&pose.bone_dual_quats);
            } else {
                self.shown.bone_dual_quats.clear();
                if pose.positions.len() == self.shown.positions.len() {
                    self.shown.positions.clone_from(&pose.positions);
                }
            }
        } else {
            self.shown.bone_dual_quats.clear();
            self.shown.positions.clone_from(&self.worn_rest);
            self.shown.bones.clone_from(&self.snapshot.bones);
            self.shown.limit_lines.clone_from(&self.snapshot.limit_lines);
        }
        self.look += 1;
        if self.shown.bone_dual_quats.is_empty() {
            self.cpu_skinned_look = self.look;
        }
    }

    /// Lazily evaluate CPU DQS into `shown.positions` when a CPU overlay (`wire`,
    /// `weights`, `seams`) or software fallback needs posed vertices.
    pub(super) fn ensure_cpu_positions(&mut self) {
        if self.cpu_skinned_look == self.look || self.shown.bone_dual_quats.is_empty() {
            return;
        }
        MeshSnapshot::skin_positions_cpu(
            &self.worn_rest,
            &self.snapshot.skin_influences,
            &self.shown.bone_dual_quats,
            &mut self.shown.positions,
        );
        MeshSnapshot::apply_bone_correctives(&self.snapshot.bone_correctives, &self.shown.bone_dual_quats, &mut self.shown.positions);
        self.cpu_skinned_look = self.look;
    }

    /// The alternative slot `name` shows.
    fn wearing_of(&self, name: &str) -> Option<String> {
        let slot = self.snapshot.slots.iter().find(|slot| slot.name == name)?;
        self.wearing.get(name).filter(|option| slot.options.contains(option)).cloned().or_else(|| slot.active.clone())
    }
}

impl Editor {
    /// The open drawer's rows from the scroll position on.
    pub(super) fn drawer_rows(&self) -> Vec<DrawerRow> {
        let Some(viewer) = &self.viewer else { return Vec::new() };
        let mut rows = Vec::new();
        if self.mesh_load.busy() && viewer.drawer != Some(Drawer::Meshes) {
            return rows;
        }
        match viewer.drawer {
            None => return rows,
            Some(Drawer::Meshes) => {
                let names = self.mesh_names();
                if !names.is_empty() {
                    rows.push(row("Open".into(), false, None));
                }
                for name in names {
                    rows.push(row(format!("  {name}"), name == viewer.doc, Some(RowAction::OpenDoc(name))));
                }
                rows.push(row(if viewer.files.is_empty() { "Saved: none found".into() } else { "Saved".into() }, false, None));
                for path in &viewer.files {
                    let stem = std::path::Path::new(path).file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                    rows.push(row(format!("  {path}"), stem == viewer.doc, Some(RowAction::OpenFile(path.clone()))));
                }
            }
            Some(Drawer::Slots) => {
                if viewer.snapshot.slots.is_empty() {
                    rows.push(row("no clothing slots".into(), false, None));
                }
                for slot in &viewer.snapshot.slots {
                    let shown = !viewer.hidden_slots.contains(&slot.name);
                    let wearing = viewer.wearing_of(&slot.name).unwrap_or_else(|| "-".into());
                    let mark = if shown { "[x]" } else { "[ ]" };
                    rows.push(row(format!("{mark} {}: {wearing}", slot.name), shown, Some(RowAction::ToggleSlot(slot.name.clone()))));
                    if slot.options.len() > 1 {
                        for part in &slot.options {
                            let on = Some(part) == viewer.wearing_of(&slot.name).as_ref();
                            let action = RowAction::Wear { slot: slot.name.clone(), part: part.clone() };
                            rows.push(row(format!("      {} {part}", if on { "(o)" } else { "( )" }), on, Some(action)));
                            if !slot.note_of(part).is_empty() {
                                rows.push(row(format!("          ! {}", slot.note_of(part)), false, None));
                            }
                        }
                    } else if let Some(only) = slot.options.first().filter(|o| !slot.note_of(o).is_empty()) {
                        rows.push(row(format!("      ! {only}: {}", slot.note_of(only)), false, None));
                    }
                }
            }
            Some(Drawer::Clips) => {
                rows.push(row("Rest pose".into(), viewer.clip.is_none(), Some(RowAction::Clip(None))));
                for clip in &viewer.snapshot.clips {
                    let this = viewer.clip.as_ref() == Some(&clip.name);
                    let state = if this && viewer.playing { "||" } else { "> " };
                    let label = format!("{state} {}  {:.2} s", clip.name, clip.duration);
                    rows.push(row(label, this, Some(RowAction::Clip(Some(clip.name.clone())))));
                }
                if viewer.snapshot.clips.is_empty() {
                    rows.push(row("no clips".into(), false, None));
                }
                let params = self.mesh_source.map_or_else(Vec::new, |source| (source.anim)(&viewer.doc, None));
                if !params.is_empty() {
                    rows.push(row("Animator parameters".into(), false, None));
                }
                for (name, value, lo, hi) in params {
                    let bits = |v: f32| u32::from_ne_bytes(v.to_ne_bytes());
                    let mut line = row(format!("  {name} {value:.2}"), false, Some(RowAction::Param(name, bits(lo), bits(hi))));
                    line.slider = Some(millionths((value - lo) / (hi - lo)));
                    rows.push(line);
                }
            }
            Some(Drawer::Weapon) => {
                let state = self.mesh_source.map(|source| (source.weapon)(&viewer.doc, &genos_json::Value::Object(Vec::new())));
                match state {
                    Some(Ok(s)) => weapon_rows(&s, &mut rows),
                    Some(Err(err)) => rows.push(row(err, false, None)),
                    None => rows.push(row("no mesh documents".into(), false, None)),
                }
            }
            Some(Drawer::Versions) => {
                if viewer.snapshot.checkpoints.is_empty() {
                    rows.push(row(format!("{}: no checkpoints", viewer.doc), false, None));
                } else {
                    rows.push(row(format!("{}: newest last", viewer.doc), false, None));
                }
                for point in &viewer.snapshot.checkpoints {
                    let mark = if point.current { "(o)" } else { "( )" };
                    let pruned = if point.kept { "" } else { "  (pruned)" };
                    let action = point.kept.then(|| RowAction::Checkpoint(point.name.clone()));
                    rows.push(row(format!("{mark} {}{pruned}", point.name), point.current, action));
                }
            }
        }
        rows.into_iter().skip(viewer.scroll).collect()
    }

    /// The window pixel at the middle of the first drawer row whose text
    /// contains `label`, for a scripted press.
    #[must_use]
    pub fn viewer_row_pixel(&self, label: &str) -> Option<[f32; 2]> {
        let layout = self.viewer_layout(super::view_rect(self.viewport))?;
        let rows = self.drawer_rows();
        let at = rows.iter().position(|row| row.label.contains(label))?;
        layout.rows.get(at).map(|rect| [rect.x + rect.w * 0.5, rect.y + rect.h * 0.5])
    }

    /// Open or close a drawer; one is open at a time.
    pub(super) fn toggle_drawer(&mut self, id: &str) -> Result<(), String> {
        let drawer = Drawer::from_name(id).ok_or_else(|| format!("the viewer has no drawer {id}"))?;
        let files = self.mesh_source.map(|source| source.files);
        let viewer = self.viewer.as_mut().ok_or("the viewer is not open")?;
        viewer.drawer = if viewer.drawer == Some(drawer) { None } else { Some(drawer) };
        viewer.scroll = 0;
        if viewer.drawer == Some(Drawer::Meshes) {
            viewer.files = files.map_or_else(Vec::new, |files| files());
        }
        Ok(())
    }

    /// Move the drawer's first row by the wheel, keeping `visible` rows in it.
    pub(super) fn scroll_drawer(&mut self, wheel: f32, visible: usize) {
        let total = self.drawer_rows().len() + self.viewer.as_ref().map_or(0, |viewer| viewer.scroll);
        let Some(viewer) = self.viewer.as_mut() else { return };
        let most = total.saturating_sub(visible);
        viewer.scroll = if wheel > 0.0 { viewer.scroll.saturating_sub(3) } else { (viewer.scroll + 3).min(most) };
    }

    /// A press on a slider starts a drag and sets its first value immediately.
    pub(super) fn drawer_slide(&mut self, index: usize, rect: genos_ui::Rect, x: f32) -> bool {
        let Some(action) = self.drawer_rows().into_iter().nth(index).filter(|row| row.slider.is_some()).and_then(|row| row.action) else { return false };
        let Some(viewer) = self.viewer.as_mut() else { return false };
        viewer.slider = Some(SliderDrag { action, track: slider_track(rect), last: None });
        self.drag_slider(x, true)
    }

    /// Apply the final pointer position on release. A stationary pointer sends no edits.
    pub(super) fn drag_slider(&mut self, x: f32, held: bool) -> bool {
        let (Some(source), Some(viewer)) = (self.mesh_source, self.viewer.as_mut()) else { return false };
        let Some(mut drag) = viewer.slider.take() else { return false };
        let share = crate::widgets::share_at(drag.track, x);
        // Finish values are stored as bytes. Subpixel movement can map to the same step.
        let value = if matches!(drag.action, RowAction::Finish(_)) { (f64::from(share) * 255.0).round() } else { f64::from(share) };
        let changed = drag.last.replace(value) != Some(value);
        let action = changed.then(|| drag.action.clone());
        if held {
            viewer.slider = Some(drag);
        }
        let float = |bits: u32| f32::from_ne_bytes(bits.to_ne_bytes());
        match action {
            Some(RowAction::Param(name, lo, hi)) => {
                let _ = (source.anim)(&viewer.doc, Some((&name, float(lo) + share * (float(hi) - float(lo)))));
            }
            Some(RowAction::WeaponPart(role, lo, hi)) => {
                let value = f64::from(float(lo) + share * (float(hi) - float(lo)));
                let doc = viewer.doc.clone();
                let _ = (source.weapon)(&doc, &object([("part", string(role)), ("value", genos_json::float(value))]));
                let _ = self.weapon_playing();
            }
            Some(RowAction::Finish(key)) => {
                let doc = viewer.doc.clone();
                let _ = (source.weapon)(&doc, &genos_json::Value::Object(vec![(key, genos_json::float(f64::from(share)))]));
            }
            _ => {}
        }
        true
    }

    /// A press on drawer row `index` (counted from the first shown).
    pub(super) fn drawer_click(&mut self, index: usize) -> Result<(), String> {
        let Some(action) = self.drawer_rows().into_iter().nth(index).and_then(|row| row.action) else { return Ok(()) };
        match action {
            RowAction::OpenDoc(name) => self.request_mesh(super::viewer_load::Target::Document(name)),
            RowAction::OpenFile(path) => self.request_mesh(super::viewer_load::Target::File(path)),
            RowAction::ToggleSlot(name) => {
                let viewer = self.viewer.as_mut().ok_or("the viewer is not open")?;
                if !viewer.hidden_slots.remove(&name) {
                    viewer.hidden_slots.insert(name);
                }
                viewer.reshow();
                Ok(())
            }
            RowAction::Wear { slot, part } => self.wear(&slot, &part),
            RowAction::Checkpoint(name) => self.go_to_checkpoint(&name),
            RowAction::Param(..) | RowAction::WeaponPart(..) | RowAction::Finish(..) => Ok(()),
            RowAction::Weapon(action) => self.weapon_action(&object([("action", string(action))])).map(|_| ()),
            RowAction::Clip(None) => self.pose_by(None, 0.0, false),
            RowAction::Clip(Some(name)) => {
                let viewer = self.viewer.as_ref().ok_or("the viewer is not open")?;
                if viewer.clip.as_ref() == Some(&name) {
                    let (time, playing) = (viewer.time, viewer.playing);
                    self.pose_by(Some(&name), time, !playing)
                } else {
                    self.pose_by(Some(&name), 0.0, true)
                }
            }
        }
    }

    /// Take the shown document back to its checkpoint `name`. The picture
    /// follows the next frame, as after any edit.
    fn go_to_checkpoint(&mut self, name: &str) -> Result<(), String> {
        let source = self.mesh_source.ok_or("this program has no mesh documents")?;
        let doc = self.viewer.as_ref().ok_or("the viewer is not open")?.doc.clone();
        (source.checkpoint)(&doc, name)
    }

    /// Run a weapon action on the shown document and play the weapon clip,
    /// so the mechanism moves; replies with the weapon's state.
    pub(super) fn weapon_action(&mut self, args: &Value) -> Result<Value, String> {
        let source = self.mesh_source.ok_or("this program has no mesh documents")?;
        let doc = self.viewer.as_ref().ok_or("the viewer is not open")?.doc.clone();
        let state = (source.weapon)(&doc, args)?;
        // A held weapon plays on the character's animator, a weapon document on its weapon clip.
        let clip = state.get("clip").and_then(Value::as_str).unwrap_or(WEAPON_CLIP).to_owned();
        self.weapon_playing_clip(&clip)?;
        Ok(state)
    }

    /// Play the weapon clip unless it is already playing.
    fn weapon_playing(&mut self) -> Result<(), String> {
        self.weapon_playing_clip(WEAPON_CLIP)
    }

    /// Play `clip` (the weapon clip, or a character's animator) unless it is already playing.
    fn weapon_playing_clip(&mut self, clip: &str) -> Result<(), String> {
        let viewer = self.viewer.as_ref().ok_or("the viewer is not open")?;
        if viewer.clip.as_deref() == Some(clip) && viewer.playing {
            return Ok(());
        }
        let time = if viewer.clip.as_deref() == Some(clip) { viewer.time } else { 0.0 };
        self.pose_by(Some(clip), time, true)
    }

    /// Show `part` in slot `slot` in the picture.
    fn wear(&mut self, slot: &str, part: &str) -> Result<(), String> {
        let viewer = self.viewer.as_mut().ok_or("the viewer is not open")?;
        let known = viewer.snapshot.slots.iter().find(|s| s.name == slot).ok_or_else(|| format!("no slot named {slot}"))?;
        if !known.options.iter().any(|a| a == part) {
            return Err(format!("{part} is not one of slot {slot}'s options {:?}", known.options));
        }
        viewer.wearing.insert(slot.to_owned(), part.to_owned());
        viewer.hidden_slots.remove(slot);
        viewer.reshow();
        // A held weapon brings its own hand poses and IK targets: pose again with it.
        let doc = viewer.doc.clone();
        if let Some(source) = self.mesh_source {
            (source.wear)(&doc, slot, part)?;
            self.pose_now()?;
        }
        Ok(())
    }

    /// Pose the picture by `clip` at `time`, playing on from there or held;
    /// `None` is the rest pose.
    fn pose_by(&mut self, clip: Option<&str>, time: f32, playing: bool) -> Result<(), String> {
        let viewer = self.viewer.as_mut().ok_or("the viewer is not open")?;
        match clip {
            None => {
                viewer.clip = None;
                viewer.pose = None;
                viewer.playing = false;
            }
            Some(name) => {
                let found = viewer.snapshot.clips.iter().find(|c| c.name == name).ok_or_else(|| format!("{} has no clip {name}", viewer.doc))?;
                viewer.time = clip_time(name, found.duration, time);
                viewer.clip = Some(name.to_owned());
                viewer.playing = playing;
                viewer.last_tick = None;
            }
        }
        self.pose_now()
    }

    /// Ask the source for the pose at the viewer's clip and time, and show it.
    fn pose_now(&mut self) -> Result<(), String> {
        let source = self.mesh_source.ok_or("no mesh documents")?;
        let viewer = self.viewer.as_mut().ok_or("the viewer is not open")?;
        if let Some(clip) = viewer.clip.clone() {
            match (source.pose)(&viewer.doc, &clip, viewer.time) {
                Ok(pose) => viewer.pose = Some(pose),
                Err(err) => {
                    viewer.playing = false;
                    viewer.apply_pose();
                    return Err(err);
                }
            }
        }
        viewer.apply_pose();
        Ok(())
    }

    /// Move a playing clip on by the time since the last frame.
    pub(super) fn tick_clip(&mut self) {
        let Some(viewer) = self.viewer.as_mut().filter(|viewer| viewer.playing) else { return };
        let now = std::time::Instant::now();
        let step = viewer.last_tick.map_or(0.0, |then| now.duration_since(then).as_secs_f32().min(LONGEST_STEP));
        viewer.last_tick = Some(now);
        self.step_clip(step);
    }

    /// Move a playing clip on by `seconds` of simulated time: a scripted
    /// frame step that does not depend on how fast frames paint. The next
    /// painted frame counts real time from this call.
    pub fn advance_viewer(&mut self, seconds: f32) {
        let Some(viewer) = self.viewer.as_mut().filter(|viewer| viewer.playing) else { return };
        viewer.last_tick = Some(std::time::Instant::now());
        self.step_clip(seconds.max(0.0));
    }

    fn step_clip(&mut self, step: f32) {
        let Some(viewer) = self.viewer.as_mut() else { return };
        let Some(clip) = viewer.clip.clone() else { return };
        let duration = viewer.snapshot.clips.iter().find(|c| c.name == clip).map_or(0.0, |c| c.duration);
        viewer.time = clip_time(&clip, duration, viewer.time + step);
        if let Err(err) = self.pose_now() {
            if let Some(viewer) = self.viewer.as_mut() {
                viewer.error = Some(err);
            }
        }
    }

    /// Open the viewer on the Meshes drawer: on the open document when there
    /// is one, else empty until a mesh is picked.
    ///
    /// # Errors
    /// The program has no mesh documents.
    pub fn open_browser(&mut self) -> Result<(), String> {
        self.open_mesh_drawer(false)
    }

    pub(super) fn open_mesh_drawer(&mut self, interactive: bool) -> Result<(), String> {
        let source = self.mesh_source.ok_or("this program has no mesh documents to open")?;
        if self.viewer.is_none() {
            // A toolbar click can reopen the most recent large document.
            // Show the drawer immediately, even during an existing request.
            if self.mesh_load.pending().is_none() {
                if let Some(first) = self.mesh_names().into_iter().next() {
                    if interactive {
                        self.request_mesh(super::viewer_load::Target::Document(first))?;
                    } else {
                        self.open_viewer(&first)?;
                    }
                }
            }
            if self.viewer.is_none() {
                self.viewer_restore = Some(ViewerRestore { camera: self.live.camera, selection: self.selection, extra: self.extra.clone() });
                self.viewer = Some(Viewer::new(MeshSnapshot::default()));
            }
        }
        let viewer = self.viewer.as_mut().ok_or("the viewer is not open")?;
        viewer.drawer = Some(Drawer::Meshes);
        viewer.scroll = 0;
        viewer.files = (source.files)();
        Ok(())
    }

    /// Open the saved document at `path` and show it.
    ///
    /// # Errors
    /// The program has no mesh documents, or the file does not open.
    pub fn open_file(&mut self, path: &str) -> Result<(), String> {
        let source = self.mesh_source.ok_or("this program has no mesh documents to open")?;
        let name = (source.open_file)(path)?;
        self.open_viewer(&name)
    }

    /// The slots as the agent reads them, with what the picture shows.
    pub(super) fn slots_json(&self) -> Value {
        let Some(viewer) = &self.viewer else { return array(Vec::new()) };
        array(
            viewer
                .snapshot
                .slots
                .iter()
                .map(|slot| {
                    let wearing = viewer.wearing_of(&slot.name);
                    let worn = wearing.as_deref().filter(|_| !viewer.hidden_slots.contains(&slot.name));
                    object([
                        ("name", string(slot.name.clone())),
                        ("options", array(slot.options.iter().cloned().map(string).collect())),
                        ("optional", flag(slot.optional)),
                        ("active", slot.active.clone().map_or(Value::Null, string)),
                        ("wearing", viewer.wearing_of(&slot.name).map_or(Value::Null, string)),
                        ("shown", flag(!viewer.hidden_slots.contains(&slot.name))),
                        ("hides", array(worn.map_or(&[][..], |o| slot.hides_of(o)).iter().cloned().map(string).collect())),
                        ("shapes", Value::Object(worn.map_or(&[][..], |o| slot.shapes_of(o)).iter().map(|(s, w)| (s.clone(), genos_json::float(f64::from(*w)))).collect())),
                        ("notes", Value::Object(slot.options.iter().filter(|o| !slot.note_of(o).is_empty()).map(|o| (o.clone(), string(slot.note_of(o).to_owned()))).collect())),
                    ])
                })
                .collect(),
        )
    }

    /// The drawer, slot, clip and checkpoint keys of `viewer_view`: `drawer`
    /// (meshes, slots, clips, versions, or "" to close), `checkpoint` (a name
    /// to take the document back to), `hide_slots` and `show_slots` (names),
    /// `wear` ({slot: part}), `clip` (a name, or null for the rest pose),
    /// `time` (seconds) and `play` (true or false).
    pub(super) fn view_panels(&mut self, value: &Value) -> Result<(), String> {
        if let Some(name) = value.get("drawer").and_then(Value::as_str) {
            let current = self.viewer.as_ref().and_then(|viewer| viewer.drawer).map(Drawer::name);
            if name.is_empty() {
                if let Some(open) = current {
                    self.toggle_drawer(open)?;
                }
            } else if current != Some(name) {
                self.toggle_drawer(name)?;
            }
        }
        let names = |key: &str| value.get(key).and_then(Value::as_array).map(|list| list.iter().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>());
        if let Some(viewer) = self.viewer.as_mut() {
            let known = |name: &String| viewer.snapshot.slots.iter().any(|slot| &slot.name == name);
            let mut slot_changed = false;
            for (key, hide) in [("hide_slots", true), ("show_slots", false)] {
                for name in names(key).unwrap_or_default() {
                    if !known(&name) {
                        return Err(format!("no slot named {name}"));
                    }
                    if hide {
                        slot_changed |= viewer.hidden_slots.insert(name);
                    } else {
                        slot_changed |= viewer.hidden_slots.remove(&name);
                    }
                }
            }
            if slot_changed {
                viewer.reshow();
            }
        }
        if let Some(Value::Object(pairs)) = value.get("wear") {
            for (slot, part) in pairs {
                self.wear(slot, part.as_str().ok_or("wear is {slot: part}")?)?;
            }
        }
        if let Some(args) = value.get("weapon") {
            self.weapon_action(args)?;
        }
        if let Some(point) = value.get("checkpoint") {
            self.go_to_checkpoint(point.as_str().ok_or("checkpoint is a checkpoint name")?)?;
        }
        let play = value.get("play").and_then(Value::as_bool);
        let time = value.get("time").and_then(Value::as_f64).map(super::px).transpose()?;
        match value.get("clip") {
            Some(Value::Null) => self.pose_by(None, 0.0, false)?,
            Some(clip) => {
                let name = clip.as_str().ok_or("clip is a clip name, or null for the rest pose")?;
                self.pose_by(Some(name), time.unwrap_or(0.0), play.unwrap_or(time.is_none()))?;
            }
            None => {
                let current = self.viewer.as_ref().and_then(|viewer| viewer.clip.clone().map(|clip| (clip, viewer.time, viewer.playing)));
                if let Some((clip, at, playing)) = current.filter(|_| play.is_some() || time.is_some()) {
                    self.pose_by(Some(&clip), time.unwrap_or(at), play.unwrap_or(playing))?;
                }
            }
        }
        Ok(())
    }
}

/// A clip's time at `time` seconds: a clip with a length loops, a pose clip
/// stays at 0, and the animator plays on with no end.
fn clip_time(clip: &str, duration: f32, time: f32) -> f32 {
    if clip == genos_scene::ANIMATOR_CLIP {
        time.max(0.0)
    } else if duration > 0.0 {
        time.rem_euclid(duration)
    } else {
        0.0
    }
}
