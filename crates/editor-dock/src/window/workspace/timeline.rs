//! Walkthroughs attach an ordered, bounded record of editor interactions to a voice request.
//! Only the physical window input path samples changes. Nothing leaves the draft until Send.
use super::super::{EditorInput, SceneHandle};
use super::audio::Recording;
use super::controls::Act;
use super::{index, Editor, OrbitCamera, Workspace};
use genos_json::{array, float, int, object, string, Value};

const MAX_EVENTS: usize = 512;
const PAGE: usize = 24;
const CAMERA_INTERVAL_MS: i64 = 250;

#[derive(Default)]
pub(super) struct Timeline {
    events: Vec<Value>,
    omitted: usize,
    action: Option<String>,
    target: Option<SceneHandle>,
    last_camera_ms: i64,
    sealed: bool,
}

impl Timeline {
    fn push(&mut self, event: Value) {
        // Always reserve the last entry for the state at the end of the actual WAV.
        if self.events.len() < MAX_EVENTS - 1 {
            self.events.push(event);
        } else {
            self.omitted += 1;
        }
    }

    pub(super) fn summary(&self, id: i64) -> Value {
        object([
            ("count", index(self.events.len())),
            ("omitted", index(self.omitted)),
            ("read", object([("events", int(id))])),
        ])
    }

    pub(super) fn page(&self, id: i64, offset: usize) -> Result<Value, String> {
        if offset >= self.events.len() {
            return Err("event offset is past the last event".into());
        }
        let end = (offset + PAGE).min(self.events.len());
        Ok(object([
            ("id", int(id)),
            ("offset", index(offset)),
            ("count", index(self.events.len())),
            ("omitted", index(self.omitted)),
            ("events", array(self.events[offset..end].to_vec())),
            (
                "next_offset",
                if end == self.events.len() {
                    Value::Null
                } else {
                    index(end)
                },
            ),
        ]))
    }
}

pub(super) struct Before {
    at_ms: i64,
    selection: Option<SceneHandle>,
    extra: Vec<SceneHandle>,
    pin_count: usize,
    dragged: Option<SceneHandle>,
    adjusted: Option<SceneHandle>,
    asset: Option<String>,
    panel: &'static str,
    camera: OrbitCamera,
    pressed: bool,
    released: bool,
}

impl Workspace {
    pub(super) fn recording_status(&self) -> Value {
        let mut status = self.recording.json();
        if let Value::Object(fields) = &mut status {
            let scope = if self.scene_ask {
                "walkthrough"
            } else {
                "subject"
            };
            fields.push(("scope".into(), string(scope)));
        }
        status
    }

    fn timeline_mut(&mut self) -> Option<&mut Timeline> {
        self.recorded.as_mut()?.timeline.as_mut()
    }
}

fn pair([x, y]: [f32; 2]) -> Value {
    array(vec![float(f64::from(x)), float(f64::from(y))])
}

impl Editor {
    fn walk_panel(&self) -> &'static str {
        if self.tools.active() {
            "preview"
        } else {
            self.workspace.surface.name()
        }
    }

    fn walk_event(&self, kind: &str, ms: i64) -> Value {
        let count = usize::from(self.selection.is_some()) + self.extra.len();
        object([
            ("at_ms", int(ms)),
            ("type", string(kind)),
            ("panel", string(self.walk_panel())),
            ("selection", self.selection_snapshot(32)),
            ("selection_count", index(count)),
            ("pinned_panels", self.pinned_json()),
            (
                "asset",
                self.assets.selected_path().map_or(Value::Null, string),
            ),
            ("camera", self.camera_json()),
        ])
    }

    pub(super) fn begin_recorded_request(&mut self) {
        let mut subject = self.request_subject(self.workspace.scene_ask);
        subject.recorded_pins = self.pinned_json();
        if self.workspace.scene_ask {
            let mut timeline = Timeline::default();
            timeline.push(self.walk_event("start", 0));
            subject.timeline = Some(timeline);
        }
        self.workspace.recorded = Some(subject);
    }

    pub(super) fn discard_audio(&mut self) {
        if self.viewer.is_some() {
            self.workspace.clear_draft();
            return;
        }
        self.workspace.remove_clip();
    }

    pub(super) fn ask_title(&self, mic_hover: bool) -> String {
        if self.workspace.scene_ask {
            if let Recording::Active(capture) = &self.workspace.recording {
                return format!(
                    "Recording   /   {}",
                    super::audio::timer(capture.duration_ms())
                );
            }
            if let Some(t) = self
                .workspace
                .recorded
                .as_ref()
                .and_then(|s| s.timeline.as_ref())
            {
                if let Recording::Ready(clip) = &self.workspace.recording {
                    return format!(
                        "Walkthrough   /   {}   /   {} events",
                        super::audio::timer(clip.duration_ms()),
                        t.events.len()
                    );
                }
            }
            if mic_hover {
                return format!("Record walkthrough   /   {}", self.scene_label());
            }
        }
        let name = self
            .workspace
            .recorded
            .as_ref()
            .map_or_else(|| self.target_name(), |s| s.label.clone());
        format!("Ask   /   {name}")
    }

    pub(super) fn walkthrough_input(&self, input: &EditorInput) -> Option<Before> {
        if !self.workspace.walking() {
            return None;
        }
        let Recording::Active(capture) = &self.workspace.recording else {
            return None;
        };
        Some(Before {
            at_ms: capture.duration_ms(),
            selection: self.selection,
            extra: self.extra.clone(),
            pin_count: self.tools.panels.len(),
            dragged: self.workspace.pin_drag.as_ref().and_then(super::pins::Drag::pinned_handle),
            adjusted: self.workspace.inline,
            asset: self.assets.selected_path().map(str::to_owned),
            panel: self.walk_panel(),
            camera: self.camera(),
            pressed: input.buttons[0] && !self.live.prev[0],
            released: !input.buttons[0] && self.live.prev[0],
        })
    }

    /// Describe the intent of a control, never its text input or the raw key.
    pub(super) fn walkthrough_action(&mut self, act: &Act) {
        if self.workspace.microphone.is_none() || !self.workspace.walking() {
            return;
        }
        let action = match act {
            Act::Show(name) | Act::Command(name) | Act::Gizmo(name) => Some((*name).to_owned()),
            Act::Rename(_) => Some("rename".to_owned()),
            Act::Panel(h, super::pins::Action::Bill(row)) => self
                .bill_for(Some(*h), 1)
                .get(*row)
                .map(|line| line.label.trim().to_owned()),
            Act::Panel(_, action) => Some(action.label().to_owned()),
            Act::Close => Some("close".to_owned()),
            Act::Back => Some("back".to_owned()),
            Act::Start(choice) => Some(choice.label().to_owned()),
            Act::Adjust(track) => Some(track.field.clone()),
            Act::Component(id, _) => Some(id.clone()),
            Act::Drag(drag) => Some(drag.binding.clone()),
            Act::Choose(_) => Some("select result".to_owned()),
            Act::Scope(assets) => Some(if *assets { "assets" } else { "objects" }.to_owned()),
            Act::Bill(row) => self
                .bill()
                .get(*row)
                .map(|line| line.label.trim().to_owned()),
            Act::Finish(keep) => Some(if *keep { "keep" } else { "discard" }.to_owned()),
            Act::Before(before) => Some(if *before { "before" } else { "after" }.to_owned()),
            Act::ApplyAll(all) => Some(
                if *all {
                    "apply to all"
                } else {
                    "apply to selection"
                }
                .to_owned(),
            ),
            Act::Pin(pin) => Some(if *pin { "pin" } else { "unpin" }.to_owned()),
            Act::Refresh => Some("refresh".to_owned()),
            Act::Clear => Some("clear".to_owned()),
            Act::Sort => Some("sort".to_owned()),
            Act::Range => Some("distance filter".to_owned()),
            Act::Meshes => Some("meshes".to_owned()),
            Act::Setting(_) => Some("settings".to_owned()),
            Act::Page(forward) => Some(
                if *forward {
                    "next page"
                } else {
                    "previous page"
                }
                .to_owned(),
            ),
            Act::Block
            | Act::Record
            | Act::StopRecording
            | Act::RemoveRecording
            | Act::Send
            | Act::AgentPage(_)
            | Act::Cancel(_)
            | Act::AskScene => None,
        };
        if let Some(t) = self.workspace.timeline_mut() {
            t.action = action;
            if let Act::Panel(h, _) | Act::Rename(h) = act {
                t.target = Some(*h);
            }
        }
    }

    pub(super) fn log_walkthrough_input(&mut self, before: &Before, input: &EditorInput) {
        if !matches!(self.workspace.recording, Recording::Active(_)) {
            return;
        }
        let selected = before.selection != self.selection
            || before.extra != self.extra
            || before.asset.as_deref() != self.assets.selected_path();
        let changed_panel = before.panel != self.walk_panel();
        let moved = before.camera != self.camera();
        let Some(t) = self.workspace.timeline_mut() else {
            return;
        };
        let action = t.action.take();
        let target = t.target.take().or(before.adjusted).or(before.dragged);
        let changed_pins = before.pin_count != self.tools.panels.len()
            || (before.dragged.is_some() && before.released);
        let edited = !self.live.edits.is_empty()
            && (before.released || before.pressed || !input.keys.is_empty());
        let kind = if selected {
            "selection"
        } else if edited {
            "edit"
        } else if changed_pins {
            "pins"
        } else if changed_panel {
            "panel"
        } else if before.pressed || action.is_some() {
            "click"
        } else if moved && before.at_ms - t.last_camera_ms >= CAMERA_INTERVAL_MS {
            "camera"
        } else {
            return;
        };
        if moved {
            t.last_camera_ms = before.at_ms;
        }
        let mut event = self.walk_event(kind, before.at_ms);
        if let Value::Object(fields) = &mut event {
            if before.pressed || before.released {
                fields.push(("pointer".into(), pair([input.x, input.y])));
                fields.push(("viewport".into(), pair(self.viewport)));
            }
            if let Some(h) = target {
                fields.push((
                    "target_id".into(),
                    string(format!("{}:{}", h.index(), h.generation())),
                ));
            }
            if let Some(action) = action {
                fields.push(("action".into(), string(action)));
            }
            if edited {
                fields.push((
                    "changes".into(),
                    array(
                        self.live
                            .edits
                            .lines()
                            .into_iter()
                            .take(32)
                            .map(string)
                            .collect(),
                    ),
                ));
            }
        }
        if let Some(t) = self.workspace.timeline_mut() {
            t.push(event);
        }
    }

    pub(super) fn review_walkthrough(&mut self) {
        let ms = match &self.workspace.recording {
            Recording::Active(_) => return,
            Recording::Ready(clip) => clip.duration_ms(),
            Recording::Idle | Recording::Error(_) => {
                self.workspace.recorded = None;
                return;
            }
        };
        if self.workspace.timeline_mut().is_some_and(|t| !t.sealed) {
            let last = self.walk_event("stop", ms);
            if let Some(t) = self.workspace.timeline_mut() {
                t.events.push(last);
                t.sealed = true;
            }
        }
    }
}
