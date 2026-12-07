//! The editor dock: outliner, inspector, viewport, curve editor, and node graph.
//!
//! The viewport leaf paints [`ClearTarget`]. That colour is the stand-in for an
//! offscreen picture until the overlay can sample one. The shell does not call
//! Vulkan.
//!
//! An agent reads [`DockShell::inspect`] and writes [`DockShell::drive`]. Both
//! speak JSON. Pointer drags write the same [`Edit`] values as `drive`.

use genos_json::Value;

use crate::curve::{self, Curve};
use crate::dock::{self, DockNode, Leaf};
use crate::handles::{
    hit, near, snap, Edit, GrabKind, History, Ink, Interpolation, KeyChange, KeyState, Target,
};
use crate::layout::Rect;
use crate::nodes::{self, Graph};

const TEXT: [f32; 3] = [0.86, 0.86, 0.84];
const PANEL: [f32; 3] = [0.16, 0.16, 0.17];
const TITLE: [f32; 3] = [0.22, 0.22, 0.24];
const SELECT: [f32; 3] = [0.18, 0.36, 0.62];
const SPLIT: [f32; 3] = [0.08, 0.08, 0.09];
/// Placeholder clear. The viewport leaf fills with this until a sampled image exists.
pub const CLEAR_COLOR: [f32; 3] = [0.15, 0.42, 0.62];
const TAB_H: f32 = 22.0;

/// The offscreen picture a viewport leaf shows.
///
/// `width` and `height` are the target's texels. The leaf stretches that one
/// colour across its content box. A later renderer change samples an image of
/// this size; the leaf's rectangle stays the one `inspect` already reports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClearTarget {
    pub width: u32,
    pub height: u32,
    pub color: [f32; 3],
}

impl Default for ClearTarget {
    fn default() -> Self {
        Self {
            width: 64,
            height: 64,
            color: CLEAR_COLOR,
        }
    }
}

/// One pointer sample. `down` is the button. `wheel` positive zooms in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockPointer {
    pub x: f32,
    pub y: f32,
    pub down: bool,
    pub wheel: f32,
}

/// One outliner row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    id: u32,
    parent: u32,
    depth: u32,
    name: &'static str,
    channel: Option<u32>,
}

/// A key drag, so the pointer method stays under the argument limit.
#[derive(Clone, Copy)]
struct KeyDrag {
    id: u32,
    before: KeyState,
    press: [f32; 2],
    /// `Some(true)` is the outgoing tangent. `None` moves the key.
    outgoing: Option<bool>,
}

/// What a press started. A release turns it into one [`Edit`] when it changed.
#[derive(Clone, Copy, Debug)]
enum Pending {
    Ratio {
        id: u32,
        before: f32,
    },
    Key {
        id: u32,
        before: KeyState,
        press: [f32; 2],
        /// `Some(true)` is the outgoing tangent. `None` moves the key.
        outgoing: Option<bool>,
        /// Selection before the press. A click that does not move the key
        /// records this. A drag that does move the key is the only undo step.
        selected: u32,
    },
    Node {
        id: u32,
        before: [f32; 2],
        press: [f32; 2],
    },
    Wire {
        output: u32,
    },
    Pan {
        origin_time: f32,
        origin_value: f32,
        press: [f32; 2],
    },
    Playhead,
}

/// The editor shell. Build it with [`DockShell::editor`].
#[derive(Clone, Debug)]
pub struct DockShell {
    root: DockNode,
    rows: Vec<Row>,
    expanded: Vec<u32>,
    selection: u32,
    /// 0 is the curve editor. 1 is the node graph.
    bottom_tab: u32,
    curve: Curve,
    graph: Graph,
    target: ClearTarget,
    history: History,
    pending: Option<Pending>,
    held: bool,
}

impl DockShell {
    /// The prototype layout: outliner, viewport, inspector, and the curve editor.
    #[must_use]
    pub fn editor() -> Self {
        Self {
            root: dock::shell_tree(),
            rows: rows(),
            expanded: vec![1, 5, 6],
            selection: 7,
            bottom_tab: 0,
            curve: Curve::demo(),
            graph: Graph::demo(),
            target: ClearTarget::default(),
            history: History::default(),
            pending: None,
            held: false,
        }
    }

    /// Lay the shell out and paint it. `viewport` is width and height in pixels.
    #[must_use]
    pub fn frame(&self, viewport: [f32; 2]) -> DockFrame {
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            w: viewport[0],
            h: viewport[1],
        };
        let placed = dock::layout(&self.root, rect);
        let mut ink = Ink::default();
        ink.rect(rect, [0.10, 0.10, 0.11]);
        let mut leaves = Vec::new();
        let mut viewport_content = Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
        for leaf in &placed.leaves {
            ink.rect(leaf.rect, PANEL);
            ink.rect(leaf.title, TITLE);
            let title = if leaf.leaf == Leaf::Bottom && self.bottom_tab == 1 {
                "Nodes"
            } else {
                leaf.leaf.title()
            };
            ink.label(title, leaf.title.x + 8.0, leaf.title.y + 3.0, TEXT);
            self.paint_leaf(&mut ink, leaf.content, leaf.leaf);
            if leaf.leaf == Leaf::Viewport {
                viewport_content = leaf.content;
            }
            leaves.push(LeafBox {
                name: leaf.leaf.name(),
                content: leaf.content,
            });
        }
        for splitter in &placed.splitters {
            ink.rect(splitter.rect, SPLIT);
            ink.targets
                .push(Target::rect(GrabKind::Splitter, splitter.id, splitter.rect));
        }
        DockFrame {
            paints: ink.paints,
            segments: ink.segments,
            leaves,
            viewport_content,
            grabs: ink.targets,
        }
    }

    /// One pointer sample. A press, a drag, and a release are three calls.
    pub fn pointer(&mut self, viewport: [f32; 2], pointer: DockPointer) {
        if !pointer.x.is_finite() || !pointer.y.is_finite() {
            return;
        }
        if pointer.wheel.abs() > f32::EPSILON && !pointer.down {
            self.zoom(viewport, pointer.x, pointer.y, pointer.wheel);
        }
        let press = pointer.down && !self.held;
        let release = !pointer.down && self.held;
        let drag = pointer.down && self.held;
        if press {
            self.begin(viewport, pointer.x, pointer.y);
        } else if drag {
            self.drag_to(viewport, pointer.x, pointer.y);
        } else if release {
            self.end(viewport, pointer.x, pointer.y);
        }
        self.held = pointer.down;
    }

    /// Apply one JSON command.
    ///
    /// # Errors
    ///
    /// The text is not JSON, the op is unknown, a number is not finite, or the
    /// id is not a key, a split, a port, or a channel this shell holds.
    pub fn drive(&mut self, text: &str) -> Result<(), String> {
        let value = genos_json::parse(text)?;
        let op = value
            .get("op")
            .and_then(Value::as_str)
            .ok_or_else(|| "drive needs op".to_string())?;
        match op {
            "undo" => self.step_undo(),
            "redo" => self.step_redo(),
            "select" => {
                let id = required_u32(&value, "id")?;
                self.select(id);
                Ok(())
            }
            "key" => self.drive_key(&value),
            "tangent" => self.drive_tangent(&value),
            "insert_key" => self.drive_insert(&value),
            "ease" => self.drive_ease(&value),
            "interp" => self.drive_interp(&value),
            "wire" => self.drive_wire(&value),
            "ratio" => self.drive_ratio(&value),
            "playhead" | "snap" | "zoom" | "pan" | "loop" | "tab" | "expand" | "collapse"
            | "clear" => self.drive_view(op, &value),
            other => Err(format!("unknown op {other}")),
        }
    }

    /// JSON for the shell at `viewport` size. The same shell and the same size
    /// produce the same text.
    #[must_use]
    pub fn inspect(&self, viewport: [f32; 2]) -> String {
        genos_json::encode(&self.inspect_value(viewport))
    }

    /// The headless script `genos-ui-debug --check` runs.
    ///
    /// `skip_undo` is the planted bug: the key move is left in place, and this
    /// returns an error because a correct shell restores it.
    ///
    /// # Errors
    ///
    /// A panel collapsed, the viewport did not show the clear colour, a drag
    /// or a wire did not stick, or undo did not put the key back.
    pub fn prove(skip_undo: bool) -> Result<Proof, String> {
        let mut shell = Self::editor();
        let view = [1280.0, 720.0];
        leaves_fit(&shell.frame(view), view)?;
        shell.drive(r#"{"op":"key","id":11,"time":0.25,"value":0.4}"#)?;
        if !near(shell.key_time(11)?, 0.25) {
            return Err("the key did not move".into());
        }
        if !skip_undo {
            shell.drive(r#"{"op":"undo"}"#)?;
        }
        if !near(shell.key_time(11)?, 0.0) {
            return Err("undo did not restore the key".into());
        }
        shell.drive(r#"{"op":"wire","input":201,"output":102}"#)?;
        if shell.graph.wire_into(201) != Some(102) {
            return Err("the wire did not move".into());
        }
        shell.drive(r#"{"op":"undo"}"#)?;
        if shell.graph.wire_into(201) != Some(101) {
            return Err("undo did not restore the wire".into());
        }
        if shell
            .drive(r#"{"op":"wire","input":101,"output":102}"#)
            .is_ok()
        {
            return Err("an output accepted another output".into());
        }
        let frame = shell.frame(view);
        let grab = frame
            .grabs
            .iter()
            .find(|grab| grab.kind == GrabKind::Key && grab.id == 12)
            .ok_or_else(|| "key 12 has no grab".to_string())?;
        let x = grab.x;
        let y = grab.y;
        shell.pointer(
            view,
            DockPointer {
                x,
                y,
                down: true,
                wheel: 0.0,
            },
        );
        shell.pointer(
            view,
            DockPointer {
                x: x + 30.0,
                y,
                down: true,
                wheel: 0.0,
            },
        );
        shell.pointer(
            view,
            DockPointer {
                x: x + 30.0,
                y,
                down: false,
                wheel: 0.0,
            },
        );
        if shell.key_time(12)? <= 0.6 {
            return Err("a drag did not move the key along time".into());
        }
        shell.drive(r#"{"op":"undo"}"#)?;
        if !near(shell.key_time(12)?, 0.6) {
            return Err("undo did not restore the dragged key".into());
        }
        Ok(Proof {
            panels: count_u32(shell.frame(view).leaves.len()),
            clear: shell.target.color,
            key_time: shell.key_time(11)?,
            wires: count_u32(shell.graph.wires.len()),
            undo: count_u32(shell.history.undo_len()),
        })
    }

    fn key_time(&self, id: u32) -> Result<f32, String> {
        self.curve
            .key_state(id)
            .map(|state| state.time)
            .ok_or_else(|| format!("missing key {id}"))
    }

    fn paint_leaf(&self, ink: &mut Ink, content: Rect, leaf: Leaf) {
        match leaf {
            Leaf::Outliner => self.paint_outliner(ink, content),
            Leaf::Assets => {}
            Leaf::Inspector => self.paint_inspector(ink, content),
            Leaf::Viewport => ink.rect(content, self.target.color),
            Leaf::Bottom => self.paint_bottom(ink, content),
        }
    }

    fn paint_outliner(&self, ink: &mut Ink, content: Rect) {
        let mut y = content.y + 4.0;
        for row in &self.rows {
            if !self.row_visible(row) {
                continue;
            }
            let rect = Rect {
                x: content.x + 4.0,
                y,
                w: (content.w - 8.0).max(0.0),
                h: 18.0,
            };
            if self.selection == row.id {
                ink.rect(rect, SELECT);
            }
            let indent = depth_px(row.depth);
            ink.label(row.name, rect.x + indent + 16.0, rect.y + 1.0, TEXT);
            ink.targets.push(Target::rect(GrabKind::Row, row.id, rect));
            if self.has_children(row.id) {
                let mark = Rect {
                    x: rect.x + indent,
                    y: rect.y + 4.0,
                    w: 10.0,
                    h: 10.0,
                };
                let color = if self.expanded.contains(&row.id) {
                    [0.86, 0.82, 0.62]
                } else {
                    [0.45, 0.45, 0.42]
                };
                ink.rect(mark, color);
                ink.targets
                    .push(Target::rect(GrabKind::Disclosure, row.id, mark));
            }
            y += 20.0;
        }
    }

    fn paint_inspector(&self, ink: &mut Ink, content: Rect) {
        ink.label(
            &self.selection_name(),
            content.x + 8.0,
            content.y + 8.0,
            TEXT,
        );
        if let Some(channel) = self.channel_for_selection() {
            if let Some(value) = self.curve.value_at(channel, self.curve.view.playhead) {
                ink.label(
                    &format!("value {value:.3}"),
                    content.x + 8.0,
                    content.y + 28.0,
                    TEXT,
                );
            }
        }
        if let Some(state) = self.curve.key_state(self.selection) {
            ink.label(
                &format!("t {:.3}  v {:.3}", state.time, state.value),
                content.x + 8.0,
                content.y + 48.0,
                TEXT,
            );
        }
    }

    fn paint_bottom(&self, ink: &mut Ink, content: Rect) {
        for (index, title) in ["Curves", "Nodes"].into_iter().enumerate() {
            let id = tab_id(index);
            let rect = Rect {
                x: content.x + tab_x(index),
                y: content.y,
                w: 80.0,
                h: TAB_H,
            };
            let color = if self.bottom_tab == id {
                SELECT
            } else {
                [0.18, 0.18, 0.19]
            };
            ink.rect(rect, color);
            ink.label(title, rect.x + 8.0, rect.y + 3.0, TEXT);
            ink.targets.push(Target::rect(GrabKind::Tab, id, rect));
        }
        let body = curve_body(content);
        if self.bottom_tab == 0 {
            let mut drawn = curve::draw(&self.curve, body, |id| self.show_tangents(id));
            ink.take_from(&mut drawn);
        } else {
            let mut drawn = nodes::draw(&self.graph, body);
            ink.take_from(&mut drawn);
        }
    }

    fn show_tangents(&self, key_id: u32) -> bool {
        if self.selection == key_id {
            return true;
        }
        let Some((index, _)) = self.curve.locate(key_id) else {
            return false;
        };
        let channel = self.curve.channels[index].id;
        self.rows
            .iter()
            .any(|row| row.id == self.selection && row.channel == Some(channel))
    }

    fn row_visible(&self, row: &Row) -> bool {
        let mut parent = row.parent;
        while parent != 0 {
            if !self.expanded.contains(&parent) {
                return false;
            }
            parent = self
                .rows
                .iter()
                .find(|item| item.id == parent)
                .map_or(0, |item| item.parent);
        }
        true
    }

    fn has_children(&self, id: u32) -> bool {
        self.rows.iter().any(|row| row.parent == id)
    }

    fn selection_name(&self) -> String {
        if let Some(row) = self.rows.iter().find(|row| row.id == self.selection) {
            return row.name.to_string();
        }
        if self.curve.key_state(self.selection).is_some() {
            return format!("key {}", self.selection);
        }
        if let Some(node) = self
            .graph
            .nodes
            .iter()
            .find(|node| node.id == self.selection)
        {
            return node.title.to_string();
        }
        "none".to_string()
    }

    fn channel_for_selection(&self) -> Option<u32> {
        if let Some(row) = self.rows.iter().find(|row| row.id == self.selection) {
            if let Some(channel) = row.channel {
                return Some(channel);
            }
        }
        self.curve
            .locate(self.selection)
            .map(|(index, _)| self.curve.channels[index].id)
    }

    fn zoom(&mut self, viewport: [f32; 2], x: f32, y: f32, wheel: f32) {
        let Some(plot) = self.plot_of(viewport) else {
            return;
        };
        if plot.contains(x, y) {
            self.curve.zoom_at(plot, x, y, wheel);
        }
    }

    fn plot_of(&self, viewport: [f32; 2]) -> Option<Rect> {
        if self.bottom_tab != 0 {
            return None;
        }
        let frame = self.frame(viewport);
        let bottom = frame.leaves.iter().find(|leaf| leaf.name == "bottom")?;
        Some(curve::plot_rect(curve_body(bottom.content)))
    }

    fn begin(&mut self, viewport: [f32; 2], x: f32, y: f32) {
        let frame = self.frame(viewport);
        let Some(target) = hit(&frame.grabs, x, y) else {
            return;
        };
        match target.kind {
            GrabKind::Splitter => {
                if let Some(before) = dock::ratio_of(&self.root, target.id) {
                    self.pending = Some(Pending::Ratio {
                        id: target.id,
                        before,
                    });
                }
            }
            GrabKind::Key => self.begin_key(target.id, x, y, None),
            GrabKind::TangentOut => self.begin_key(target.id, x, y, Some(true)),
            GrabKind::TangentIn => self.begin_key(target.id, x, y, Some(false)),
            GrabKind::Port => {
                if self.graph.port(target.id).is_some_and(|port| port.output) {
                    self.pending = Some(Pending::Wire { output: target.id });
                }
            }
            GrabKind::Playhead => self.pending = Some(Pending::Playhead),
            GrabKind::Row | GrabKind::Node => {
                if target.kind == GrabKind::Node {
                    if let Some(before) = self.graph.node_pos(target.id) {
                        self.pending = Some(Pending::Node {
                            id: target.id,
                            before,
                            press: [x, y],
                        });
                    }
                }
                self.select(target.id);
            }
            GrabKind::Tab => self.bottom_tab = target.id,
            GrabKind::Plot => {
                self.pending = Some(Pending::Pan {
                    origin_time: self.curve.view.origin_time,
                    origin_value: self.curve.view.origin_value,
                    press: [x, y],
                });
            }
            GrabKind::Disclosure => self.toggle(target.id),
        }
    }

    fn begin_key(&mut self, id: u32, x: f32, y: f32, outgoing: Option<bool>) {
        let selected = self.selection;
        self.selection = id;
        if let Some(before) = self.curve.key_state(id) {
            self.pending = Some(Pending::Key {
                id,
                before,
                press: [x, y],
                outgoing,
                selected,
            });
        } else {
            self.selection = selected;
        }
    }

    fn drag_to(&mut self, viewport: [f32; 2], x: f32, y: f32) {
        match self.pending {
            Some(Pending::Ratio { id, .. }) => self.drag_ratio(viewport, id, x, y),
            Some(Pending::Key {
                id,
                before,
                press,
                outgoing,
                ..
            }) => self.drag_key(
                viewport,
                KeyDrag {
                    id,
                    before,
                    press,
                    outgoing,
                },
                x,
                y,
            ),
            Some(Pending::Node { id, before, press }) => {
                self.graph
                    .set_node_pos(id, [before[0] + x - press[0], before[1] + y - press[1]]);
            }
            Some(Pending::Playhead) => self.drag_playhead(viewport, x, y),
            Some(Pending::Pan {
                origin_time,
                origin_value,
                press,
            }) => {
                let dt = (x - press[0]) * self.curve.view.seconds_per_pixel;
                let dv = (y - press[1]) * self.curve.view.values_per_pixel;
                self.curve.view.origin_time = origin_time - dt;
                self.curve.view.origin_value = origin_value + dv;
            }
            Some(Pending::Wire { .. }) | None => {}
        }
    }

    fn drag_ratio(&mut self, viewport: [f32; 2], id: u32, x: f32, y: f32) {
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            w: viewport[0],
            h: viewport[1],
        };
        let placed = dock::layout(&self.root, rect);
        if let Some(splitter) = placed.splitters.iter().find(|splitter| splitter.id == id) {
            dock::set_ratio(&mut self.root, id, dock::ratio_at(splitter, x, y));
        }
    }

    fn drag_key(&mut self, viewport: [f32; 2], drag: KeyDrag, x: f32, y: f32) {
        let Some(plot) = self.plot_of(viewport) else {
            return;
        };
        let interpolation = self
            .curve
            .locate(drag.id)
            .map_or(Interpolation::Hermite, |(index, _)| {
                self.curve.channels[index].interpolation
            });
        let state = if let Some(outgoing) = drag.outgoing {
            let [key_x, key_y] = self
                .curve
                .to_screen(plot, drag.before.time, drag.before.value);
            let offset = [
                (x - key_x) * self.curve.view.seconds_per_pixel,
                (key_y - y) * self.curve.view.values_per_pixel,
            ];
            curve::dragged_tangent(drag.before, outgoing, offset, interpolation)
        } else {
            let time = snap(
                drag.before.time + (x - drag.press[0]) * self.curve.view.seconds_per_pixel,
                self.curve.view.snap,
            );
            let value = drag.before.value + (drag.press[1] - y) * self.curve.view.values_per_pixel;
            KeyState {
                time,
                value,
                ..drag.before
            }
        };
        self.curve.set_key_state(drag.id, state);
    }

    fn drag_playhead(&mut self, viewport: [f32; 2], x: f32, y: f32) {
        let Some(plot) = self.plot_of(viewport) else {
            return;
        };
        let [time, _] = self.curve.to_curve(plot, x, y);
        self.curve.view.playhead = snap(time, self.curve.view.snap);
    }

    fn end(&mut self, viewport: [f32; 2], x: f32, y: f32) {
        let pending = self.pending.take();
        match pending {
            Some(Pending::Key {
                id,
                before,
                selected,
                ..
            }) => {
                if let Some(after) = self.curve.key_state(id) {
                    let stacked = self.history.undo_len();
                    self.history
                        .push(Edit::Keys(vec![KeyChange { id, before, after }]));
                    if self.history.undo_len() == stacked && selected != id {
                        self.history.push(Edit::Select {
                            before: selected,
                            after: id,
                        });
                    }
                }
            }
            Some(Pending::Ratio { id, before }) => {
                if let Some(after) = dock::ratio_of(&self.root, id) {
                    self.history.push(Edit::Ratio { id, before, after });
                }
            }
            Some(Pending::Node { id, before, .. }) => {
                if let Some(after) = self.graph.node_pos(id) {
                    self.history.push(Edit::Node { id, before, after });
                }
            }
            Some(Pending::Wire { output }) => self.end_wire(viewport, x, y, output),
            Some(Pending::Pan { .. } | Pending::Playhead) | None => {}
        }
    }

    fn end_wire(&mut self, viewport: [f32; 2], x: f32, y: f32, output: u32) {
        let frame = self.frame(viewport);
        let Some(target) = hit(&frame.grabs, x, y) else {
            return;
        };
        if target.kind != GrabKind::Port {
            return;
        }
        let before = self.graph.wire_into(target.id);
        if self.graph.set_wire(target.id, Some(output)) {
            self.history.push(Edit::Wire {
                input: target.id,
                before,
                after: Some(output),
            });
        }
    }

    fn select(&mut self, id: u32) {
        let before = self.selection;
        self.selection = id;
        self.history.push(Edit::Select { before, after: id });
    }

    fn toggle(&mut self, id: u32) {
        if self.expanded.contains(&id) {
            self.expanded.retain(|item| *item != id);
        } else {
            self.expanded.push(id);
        }
    }

    fn step_undo(&mut self) -> Result<(), String> {
        let Some(edit) = self.history.undo() else {
            return Err("nothing to undo".into());
        };
        self.apply(&edit);
        Ok(())
    }

    fn step_redo(&mut self) -> Result<(), String> {
        let Some(edit) = self.history.redo() else {
            return Err("nothing to redo".into());
        };
        self.apply(&edit);
        Ok(())
    }

    fn commit(&mut self, edit: Edit) {
        self.apply(&edit);
        self.history.push(edit);
    }

    fn apply(&mut self, edit: &Edit) {
        match edit {
            Edit::Keys(items) => {
                for change in items {
                    self.curve.set_key_state(change.id, change.after);
                }
            }
            Edit::InsertKey { channel, id, state } => self.curve.restore(*channel, *id, *state),
            Edit::RemoveKey { id, .. } => {
                self.curve.remove(*id);
            }
            Edit::Node { id, after, .. } => {
                self.graph.set_node_pos(*id, *after);
            }
            Edit::Wire { input, after, .. } => {
                self.graph.set_wire(*input, *after);
            }
            Edit::Ratio { id, after, .. } => {
                dock::set_ratio(&mut self.root, *id, *after);
            }
            Edit::Select { after, .. } => self.selection = *after,
            Edit::Interp { channel, after, .. } => {
                if let Some(found) = self.curve.channel_mut(*channel) {
                    found.interpolation = *after;
                }
            }
        }
    }

    fn drive_key(&mut self, value: &Value) -> Result<(), String> {
        let id = required_u32(value, "id")?;
        let before = self
            .curve
            .key_state(id)
            .ok_or_else(|| format!("unknown key {id}"))?;
        let mut after = before;
        after.time = snap(required_f32(value, "time")?, self.curve.view.snap);
        after.value = required_f32(value, "value")?;
        self.commit(Edit::Keys(vec![KeyChange { id, before, after }]));
        Ok(())
    }

    fn drive_tangent(&mut self, value: &Value) -> Result<(), String> {
        let id = required_u32(value, "id")?;
        let side = value
            .get("side")
            .and_then(Value::as_str)
            .ok_or_else(|| "tangent needs side".to_string())?;
        let outgoing = match side {
            "out" => true,
            "in" => false,
            _ => return Err("side is in or out".into()),
        };
        let before = self
            .curve
            .key_state(id)
            .ok_or_else(|| format!("unknown key {id}"))?;
        let offset = [required_f32(value, "time")?, required_f32(value, "value")?];
        let interpolation = self
            .curve
            .locate(id)
            .map(|(index, _)| self.curve.channels[index].interpolation)
            .ok_or_else(|| format!("unknown key {id}"))?;
        let after = curve::dragged_tangent(before, outgoing, offset, interpolation);
        self.commit(Edit::Keys(vec![KeyChange { id, before, after }]));
        Ok(())
    }

    fn drive_insert(&mut self, value: &Value) -> Result<(), String> {
        let channel = required_u32(value, "channel")?;
        if self.curve.channel(channel).is_none() {
            return Err(format!("unknown channel {channel}"));
        }
        let state = KeyState {
            time: required_f32(value, "time")?,
            value: required_f32(value, "value")?,
            tan_in: [-0.05, 0.0],
            tan_out: [0.05, 0.0],
        };
        let Some(id) = self.curve.insert(channel, state) else {
            return Err("that channel cannot take another key".into());
        };
        let stored = self
            .curve
            .key_state(id)
            .ok_or_else(|| "insert lost the key".to_string())?;
        self.history.push(Edit::InsertKey {
            channel,
            id,
            state: stored,
        });
        Ok(())
    }

    fn drive_ease(&mut self, value: &Value) -> Result<(), String> {
        let channel_id = required_u32(value, "channel")?;
        let kind = value
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| "ease needs kind".to_string())?;
        let channel = self
            .curve
            .channel(channel_id)
            .ok_or_else(|| format!("unknown channel {channel_id}"))?;
        let pairs = curve::ease(channel, kind).ok_or_else(|| format!("unknown ease {kind}"))?;
        let items = pairs
            .into_iter()
            .map(|(id, before, after)| KeyChange { id, before, after })
            .collect();
        self.commit(Edit::Keys(items));
        Ok(())
    }

    fn drive_interp(&mut self, value: &Value) -> Result<(), String> {
        let channel_id = required_u32(value, "channel")?;
        let kind = value
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| "interp needs kind".to_string())?;
        let after = Interpolation::parse(kind)
            .ok_or_else(|| "interpolation is hermite or bezier".to_string())?;
        let before = self
            .curve
            .channel(channel_id)
            .ok_or_else(|| format!("unknown channel {channel_id}"))?
            .interpolation;
        self.commit(Edit::Interp {
            channel: channel_id,
            before,
            after,
        });
        Ok(())
    }

    fn drive_wire(&mut self, value: &Value) -> Result<(), String> {
        let input = required_u32(value, "input")?;
        let output = optional_port(value, "output")?;
        if self.graph.port(input).is_none_or(|port| port.output) {
            return Err("a wire joins an output port to an input port".into());
        }
        if let Some(output_id) = output {
            if self.graph.port(output_id).is_none_or(|port| !port.output) {
                return Err("a wire joins an output port to an input port".into());
            }
        }
        let before = self.graph.wire_into(input);
        self.commit(Edit::Wire {
            input,
            before,
            after: output,
        });
        Ok(())
    }

    fn drive_ratio(&mut self, value: &Value) -> Result<(), String> {
        let id = required_u32(value, "id")?;
        let after = required_f32(value, "value")?;
        let before = dock::ratio_of(&self.root, id).ok_or_else(|| format!("unknown split {id}"))?;
        self.commit(Edit::Ratio { id, before, after });
        Ok(())
    }

    fn drive_view(&mut self, op: &str, value: &Value) -> Result<(), String> {
        match op {
            "playhead" => {
                self.curve.view.playhead = snap(required_f32(value, "time")?, self.curve.view.snap);
            }
            "snap" => self.curve.view.snap = required_f32(value, "step")?.max(0.0),
            "zoom" => {
                self.curve.view.seconds_per_pixel =
                    required_f32(value, "seconds_per_pixel")?.clamp(1.0e-4, 0.05);
                self.curve.view.values_per_pixel =
                    required_f32(value, "values_per_pixel")?.clamp(1.0e-4, 0.05);
            }
            "pan" => {
                self.curve.view.origin_time += required_f32(value, "time")?;
                self.curve.view.origin_value += required_f32(value, "value")?;
            }
            "loop" => {
                self.curve.view.loop_on = value
                    .get("on")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "loop needs on".to_string())?;
                if let Some(start) = value.get("start") {
                    self.curve.view.loop_start = f32_of(start)?;
                }
                if let Some(end) = value.get("end") {
                    self.curve.view.loop_end = f32_of(end)?;
                }
            }
            "tab" => {
                let index = required_u32(value, "index")?;
                if index > 1 {
                    return Err("tab index is 0 or 1".into());
                }
                self.bottom_tab = index;
            }
            "expand" => {
                let id = required_u32(value, "id")?;
                if !self.expanded.contains(&id) {
                    self.expanded.push(id);
                }
            }
            "collapse" => {
                let id = required_u32(value, "id")?;
                self.expanded.retain(|item| *item != id);
            }
            "clear" => self.drive_clear(value)?,
            _ => return Err(format!("unknown op {op}")),
        }
        Ok(())
    }

    fn drive_clear(&mut self, value: &Value) -> Result<(), String> {
        let color = value
            .get("color")
            .and_then(Value::as_array)
            .ok_or_else(|| "clear needs color".to_string())?;
        if color.len() != 3 {
            return Err("color is three numbers".into());
        }
        self.target.color = [f32_of(&color[0])?, f32_of(&color[1])?, f32_of(&color[2])?];
        Ok(())
    }

    fn inspect_value(&self, viewport: [f32; 2]) -> Value {
        let frame = self.frame(viewport);
        genos_json::object([
            ("panels", panels_json(&frame)),
            ("ratios", ratios_json(&self.root)),
            ("selection", genos_json::int(i64::from(self.selection))),
            ("selection_name", genos_json::string(self.selection_name())),
            (
                "expanded",
                genos_json::array(self.expanded.iter().copied().map(ji).collect()),
            ),
            (
                "value_at_playhead",
                self.channel_for_selection()
                    .and_then(|id| self.curve.value_at(id, self.curve.view.playhead))
                    .map_or(Value::Null, jf),
            ),
            (
                "bottom_tab",
                genos_json::string(if self.bottom_tab == 0 {
                    "curves"
                } else {
                    "nodes"
                }),
            ),
            ("clear_target", clear_json(&self.target, &frame)),
            ("playhead", jf(self.curve.view.playhead)),
            ("snap", jf(self.curve.view.snap)),
            (
                "loop",
                genos_json::object([
                    ("on", genos_json::bool(self.curve.view.loop_on)),
                    ("start", jf(self.curve.view.loop_start)),
                    ("end", jf(self.curve.view.loop_end)),
                ]),
            ),
            (
                "zoom",
                genos_json::object([
                    ("seconds_per_pixel", jf(self.curve.view.seconds_per_pixel)),
                    ("values_per_pixel", jf(self.curve.view.values_per_pixel)),
                    ("origin_time", jf(self.curve.view.origin_time)),
                    ("origin_value", jf(self.curve.view.origin_value)),
                ]),
            ),
            ("channels", channels_json(&self.curve)),
            ("wires", wires_json(&self.graph)),
            ("nodes", nodes_json(&self.graph)),
            (
                "undo",
                genos_json::int(i64::from(count_u32(self.history.undo_len()))),
            ),
            (
                "redo",
                genos_json::int(i64::from(count_u32(self.history.redo_len()))),
            ),
            ("grabs", grabs_json(&frame)),
        ])
    }
}

/// A placed leaf's content box.
#[derive(Clone, Copy, Debug)]
pub struct LeafBox {
    pub name: &'static str,
    pub content: Rect,
}

/// One frame of the shell.
#[derive(Clone, Debug)]
pub struct DockFrame {
    pub paints: Vec<crate::Paint>,
    pub segments: Vec<crate::Segment>,
    pub leaves: Vec<LeafBox>,
    pub viewport_content: Rect,
    pub grabs: Vec<Target>,
}

impl DockFrame {
    /// True when a paint fills the viewport content with `color`.
    #[must_use]
    pub fn shows_clear(&self, color: [f32; 3]) -> bool {
        self.paints.iter().any(|paint| {
            near(paint.x, self.viewport_content.x)
                && near(paint.y, self.viewport_content.y)
                && near(paint.w, self.viewport_content.w)
                && near(paint.h, self.viewport_content.h)
                && near(paint.color[0], color[0])
                && near(paint.color[1], color[1])
                && near(paint.color[2], color[2])
                && paint.alpha > 0.9
        })
    }
}

/// What [`DockShell::prove`] measured after a passing script.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proof {
    pub panels: u32,
    pub clear: [f32; 3],
    pub key_time: f32,
    pub wires: u32,
    pub undo: u32,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            id: 1,
            parent: 0,
            depth: 0,
            name: "Scene",
            channel: None,
        },
        Row {
            id: 2,
            parent: 1,
            depth: 1,
            name: "Cube",
            channel: None,
        },
        Row {
            id: 3,
            parent: 1,
            depth: 1,
            name: "Lamp",
            channel: None,
        },
        Row {
            id: 4,
            parent: 1,
            depth: 1,
            name: "Camera",
            channel: None,
        },
        Row {
            id: 5,
            parent: 0,
            depth: 0,
            name: "Animation",
            channel: None,
        },
        Row {
            id: 6,
            parent: 5,
            depth: 1,
            name: "Scale",
            channel: None,
        },
        Row {
            id: 7,
            parent: 6,
            depth: 2,
            name: "X",
            channel: Some(1),
        },
        Row {
            id: 8,
            parent: 6,
            depth: 2,
            name: "Y",
            channel: Some(2),
        },
        Row {
            id: 9,
            parent: 6,
            depth: 2,
            name: "Z",
            channel: Some(3),
        },
    ]
}

fn depth_px(depth: u32) -> f32 {
    match depth {
        0 => 0.0,
        1 => 14.0,
        _ => 28.0,
    }
}

fn tab_id(index: usize) -> u32 {
    u32::from(index != 0)
}

fn tab_x(index: usize) -> f32 {
    if index == 0 {
        0.0
    } else {
        80.0
    }
}

fn curve_body(content: Rect) -> Rect {
    Rect {
        x: content.x,
        y: content.y + TAB_H,
        w: content.w,
        h: (content.h - TAB_H).max(0.0),
    }
}

fn leaves_fit(frame: &DockFrame, viewport: [f32; 2]) -> Result<(), String> {
    if frame.leaves.len() != 4 {
        return Err(format!("{} panels", frame.leaves.len()));
    }
    for leaf in &frame.leaves {
        if leaf.content.w <= 0.0 || leaf.content.h <= 0.0 {
            return Err(format!("{} has no area", leaf.name));
        }
        if leaf.content.x < -0.1
            || leaf.content.y < -0.1
            || leaf.content.x + leaf.content.w > viewport[0] + 0.1
            || leaf.content.y + leaf.content.h > viewport[1] + 0.1
        {
            return Err(format!("{} leaves the viewport", leaf.name));
        }
    }
    for (index, leaf) in frame.leaves.iter().enumerate() {
        for other in frame.leaves.iter().skip(index + 1) {
            if overlaps(leaf.content, other.content) {
                return Err(format!("{} overlaps {}", leaf.name, other.name));
            }
        }
    }
    if !frame.shows_clear(CLEAR_COLOR) {
        return Err("viewport did not show the clear target".into());
    }
    Ok(())
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

fn count_u32(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

fn jf(value: f32) -> Value {
    genos_json::float(f64::from(value))
}

fn ji(value: u32) -> Value {
    genos_json::int(i64::from(value))
}

fn f32_of(value: &Value) -> Result<f32, String> {
    let number = value
        .as_f64()
        .ok_or_else(|| "expected a number".to_string())?;
    if !number.is_finite() {
        return Err("expected a finite number".into());
    }
    let parsed = format!("{number}")
        .parse::<f32>()
        .map_err(|_| "expected a finite number".to_string())?;
    if !parsed.is_finite() {
        return Err("expected a finite number".into());
    }
    Ok(parsed)
}

fn required_f32(value: &Value, key: &str) -> Result<f32, String> {
    let Some(field) = value.get(key) else {
        return Err(format!("{key} is required"));
    };
    f32_of(field).map_err(|_| format!("{key} must be a finite number"))
}

fn required_u32(value: &Value, key: &str) -> Result<u32, String> {
    let Some(field) = value.get(key) else {
        return Err(format!("{key} is required"));
    };
    field
        .as_u64()
        .and_then(|number| u32::try_from(number).ok())
        .ok_or_else(|| format!("{key} must be an integer"))
}

fn optional_port(value: &Value, key: &str) -> Result<Option<u32>, String> {
    let Some(field) = value.get(key) else {
        return Err(format!("{key} is required"));
    };
    if field.is_null() {
        return Ok(None);
    }
    let id = field
        .as_u64()
        .and_then(|number| u32::try_from(number).ok())
        .ok_or_else(|| format!("{key} must be an integer"))?;
    if id == 0 {
        Ok(None)
    } else {
        Ok(Some(id))
    }
}

fn panels_json(frame: &DockFrame) -> Value {
    genos_json::array(
        frame
            .leaves
            .iter()
            .map(|leaf| {
                genos_json::object([
                    ("name", genos_json::string(leaf.name)),
                    ("x", jf(leaf.content.x)),
                    ("y", jf(leaf.content.y)),
                    ("w", jf(leaf.content.w)),
                    ("h", jf(leaf.content.h)),
                ])
            })
            .collect(),
    )
}

fn ratios_json(root: &DockNode) -> Value {
    let mut ratios = Vec::new();
    dock::collect_ratios(root, &mut ratios);
    genos_json::array(
        ratios
            .into_iter()
            .map(|(id, ratio)| genos_json::object([("id", ji(id)), ("value", jf(ratio))]))
            .collect(),
    )
}

fn clear_json(target: &ClearTarget, frame: &DockFrame) -> Value {
    genos_json::object([
        ("width", ji(target.width)),
        ("height", ji(target.height)),
        (
            "color",
            genos_json::array(vec![
                jf(target.color[0]),
                jf(target.color[1]),
                jf(target.color[2]),
            ]),
        ),
        ("shown", genos_json::string("clear")),
        ("x", jf(frame.viewport_content.x)),
        ("y", jf(frame.viewport_content.y)),
        ("w", jf(frame.viewport_content.w)),
        ("h", jf(frame.viewport_content.h)),
    ])
}

fn channels_json(curve: &Curve) -> Value {
    genos_json::array(
        curve
            .channels
            .iter()
            .map(|channel| {
                genos_json::object([
                    ("id", ji(channel.id)),
                    ("name", genos_json::string(channel.name)),
                    (
                        "interpolation",
                        genos_json::string(channel.interpolation.name()),
                    ),
                    (
                        "keys",
                        genos_json::array(
                            channel
                                .keys
                                .iter()
                                .map(|key| {
                                    genos_json::object([
                                        ("id", ji(key.id)),
                                        ("time", jf(key.state.time)),
                                        ("value", jf(key.state.value)),
                                        (
                                            "tan_in",
                                            genos_json::array(vec![
                                                jf(key.state.tan_in[0]),
                                                jf(key.state.tan_in[1]),
                                            ]),
                                        ),
                                        (
                                            "tan_out",
                                            genos_json::array(vec![
                                                jf(key.state.tan_out[0]),
                                                jf(key.state.tan_out[1]),
                                            ]),
                                        ),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                ])
            })
            .collect(),
    )
}

fn nodes_json(graph: &Graph) -> Value {
    genos_json::array(
        graph
            .nodes
            .iter()
            .map(|node| {
                genos_json::object([
                    ("id", ji(node.id)),
                    ("title", genos_json::string(node.title)),
                    ("x", jf(node.x)),
                    ("y", jf(node.y)),
                ])
            })
            .collect(),
    )
}

fn wires_json(graph: &Graph) -> Value {
    genos_json::array(
        graph
            .wires
            .iter()
            .map(|(output, input)| {
                genos_json::object([("output", ji(*output)), ("input", ji(*input))])
            })
            .collect(),
    )
}

fn grabs_json(frame: &DockFrame) -> Value {
    genos_json::array(
        frame
            .grabs
            .iter()
            .map(|grab| {
                genos_json::object([
                    ("kind", genos_json::string(grab.kind.name())),
                    ("id", ji(grab.id)),
                    ("x", jf(grab.x)),
                    ("y", jf(grab.y)),
                ])
            })
            .collect(),
    )
}
