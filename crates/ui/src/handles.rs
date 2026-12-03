#![expect(
    unreachable_pub,
    reason = "sibling modules call these; lib.rs re-exports the agent-facing types"
)]

//! Grab points, selection, and the one undo stack shared by the dock, the curve
//! editor, and the node graph.
//!
//! A tangent and a port are the same kind of grab: a point the pointer or an
//! agent can hit. A drag writes one [`Edit`]. Undo applies that edit's inverse.

use crate::layout::Rect;
use crate::{Paint, Segment};

/// Which grab the pointer landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrabKind {
    /// The bar between two dock leaves.
    Splitter,
    /// A keyframe on a curve.
    Key,
    /// The incoming tangent of a keyframe.
    TangentIn,
    /// The outgoing tangent of a keyframe.
    TangentOut,
    /// A node-graph port.
    Port,
    /// The curve playhead.
    Playhead,
    /// An outliner or channel row.
    Row,
    /// A tab in the bottom leaf.
    Tab,
    /// A node header. A drag moves the node.
    Node,
    /// Empty curve plot. A drag pans the view.
    Plot,
    /// The mark that opens or closes a row's children.
    Disclosure,
}

impl GrabKind {
    /// Stable name in `DockShell::inspect`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Splitter => "splitter",
            Self::Key => "key",
            Self::TangentIn => "tangent_in",
            Self::TangentOut => "tangent_out",
            Self::Port => "port",
            Self::Playhead => "playhead",
            Self::Row => "row",
            Self::Tab => "tab",
            Self::Node => "node",
            Self::Plot => "plot",
            Self::Disclosure => "disclosure",
        }
    }
}

/// A point grab (`w` and `h` are zero) or a rectangle grab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub kind: GrabKind,
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
}

impl Target {
    /// A disc the pointer can grab.
    #[must_use]
    pub const fn point(kind: GrabKind, id: u32, x: f32, y: f32, radius: f32) -> Self {
        Self {
            kind,
            id,
            x,
            y,
            w: 0.0,
            h: 0.0,
            radius,
        }
    }

    /// A rectangle the pointer can grab. `x` and `y` are the top-left corner.
    #[must_use]
    pub const fn rect(kind: GrabKind, id: u32, rect: Rect) -> Self {
        Self {
            kind,
            id,
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            radius: 0.0,
        }
    }

    fn is_point(self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }
}

/// The closest point grab that contains `(x, y)`, or else the front rectangle.
///
/// Point grabs win over rectangles so a key on top of the plot is the key.
/// Rectangles are tested from last to first.
#[must_use]
pub fn hit(targets: &[Target], x: f32, y: f32) -> Option<Target> {
    let mut best: Option<(Target, f32)> = None;
    for target in targets {
        if !target.is_point() {
            continue;
        }
        let dx = x - target.x;
        let dy = y - target.y;
        let dist2 = dx * dx + dy * dy;
        let reach = target.radius * target.radius;
        if dist2 > reach {
            continue;
        }
        let closer = best.is_none_or(|(_, best_d)| dist2 < best_d);
        if closer {
            best = Some((*target, dist2));
        }
    }
    if let Some((target, _)) = best {
        return Some(target);
    }
    targets.iter().rev().copied().find(|target| {
        !target.is_point()
            && x >= target.x
            && y >= target.y
            && x < target.x + target.w
            && y < target.y + target.h
    })
}

/// Two coordinates close enough to count as the same edit.
#[must_use]
pub fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.0e-4
}

/// Snap `time` to `step`. A step of zero leaves `time` alone.
#[must_use]
pub fn snap(time: f32, step: f32) -> f32 {
    if step <= 1.0e-6 {
        return time;
    }
    (time / step).round() * step
}

/// One keyframe's time, value, and tangent offsets in curve units.
///
/// A tangent is the grab's offset from the key. Incoming offsets have a
/// negative time when the handle sits to the left of the key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyState {
    pub time: f32,
    pub value: f32,
    pub tan_in: [f32; 2],
    pub tan_out: [f32; 2],
}

impl KeyState {
    fn same(self, other: Self) -> bool {
        near(self.time, other.time)
            && near(self.value, other.value)
            && pair_near(self.tan_in, other.tan_in)
            && pair_near(self.tan_out, other.tan_out)
    }
}

fn pair_near(a: [f32; 2], b: [f32; 2]) -> bool {
    near(a[0], b[0]) && near(a[1], b[1])
}

/// How a span reads its tangent offsets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolation {
    /// Cubic Hermite. Dragging one tangent mirrors the other through the key.
    Hermite,
    /// Cubic Bezier. The two tangents move independently.
    Bezier,
}

impl Interpolation {
    /// Stable name in inspect and in `drive`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Hermite => "hermite",
            Self::Bezier => "bezier",
        }
    }

    /// `drive` `interp` values.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "hermite" => Some(Self::Hermite),
            "bezier" => Some(Self::Bezier),
            _ => None,
        }
    }
}

/// One key inside an [`Edit::Keys`] step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyChange {
    pub id: u32,
    pub before: KeyState,
    pub after: KeyState,
}

/// One undo step. Curves, wires, splits, and selection share this enum.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Move keys or their tangents. One drag is one step even when Hermite
    /// rewrites both tangents.
    Keys(Vec<KeyChange>),
    /// Insert a key. Undo removes it.
    InsertKey {
        channel: u32,
        id: u32,
        state: KeyState,
    },
    /// Remove a key. Undo inserts it again.
    RemoveKey {
        channel: u32,
        id: u32,
        state: KeyState,
    },
    /// Move a graph node in panel pixels.
    Node {
        id: u32,
        before: [f32; 2],
        after: [f32; 2],
    },
    /// The wire into `input`. `None` means the input is free.
    Wire {
        input: u32,
        before: Option<u32>,
        after: Option<u32>,
    },
    /// A dock split ratio.
    Ratio { id: u32, before: f32, after: f32 },
    /// The selected row, key, or node.
    Select { before: u32, after: u32 },
    /// Hermite or Bezier for one channel.
    Interp {
        channel: u32,
        before: Interpolation,
        after: Interpolation,
    },
}

impl Edit {
    /// The edit that puts the shell back where it was.
    #[must_use]
    pub fn inverse(self) -> Self {
        match self {
            Self::Keys(items) => Self::Keys(
                items
                    .into_iter()
                    .map(|item| KeyChange {
                        id: item.id,
                        before: item.after,
                        after: item.before,
                    })
                    .collect(),
            ),
            Self::InsertKey { channel, id, state } => Self::RemoveKey { channel, id, state },
            Self::RemoveKey { channel, id, state } => Self::InsertKey { channel, id, state },
            Self::Node { id, before, after } => Self::Node {
                id,
                before: after,
                after: before,
            },
            Self::Wire {
                input,
                before,
                after,
            } => Self::Wire {
                input,
                before: after,
                after: before,
            },
            Self::Ratio { id, before, after } => Self::Ratio {
                id,
                before: after,
                after: before,
            },
            Self::Select { before, after } => Self::Select {
                before: after,
                after: before,
            },
            Self::Interp {
                channel,
                before,
                after,
            } => Self::Interp {
                channel,
                before: after,
                after: before,
            },
        }
    }

    fn is_noop(&self) -> bool {
        match self {
            Self::Keys(items) => items.iter().all(|item| item.before.same(item.after)),
            Self::Node { before, after, .. } => {
                near(before[0], after[0]) && near(before[1], after[1])
            }
            Self::Wire { before, after, .. } => before == after,
            Self::Ratio { before, after, .. } => near(*before, *after),
            Self::Select { before, after } => before == after,
            Self::Interp { before, after, .. } => before == after,
            Self::InsertKey { .. } | Self::RemoveKey { .. } => false,
        }
    }
}

/// Undo and redo stacks. A new edit clears redo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    undo: Vec<Edit>,
    redo: Vec<Edit>,
}

impl History {
    /// Push `edit` unless it changes nothing.
    pub fn push(&mut self, edit: Edit) {
        if edit.is_noop() {
            return;
        }
        self.undo.push(edit);
        self.redo.clear();
    }

    /// The inverse of the latest edit, or `None` when the stack is empty.
    #[must_use]
    pub fn undo(&mut self) -> Option<Edit> {
        let forward = self.undo.pop()?;
        let inverse = forward.clone().inverse();
        self.redo.push(forward);
        Some(inverse)
    }

    /// The edit [`Self::undo`] just reversed.
    #[must_use]
    pub fn redo(&mut self) -> Option<Edit> {
        let forward = self.redo.pop()?;
        self.undo.push(forward.clone());
        Some(forward)
    }

    #[must_use]
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    #[must_use]
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }
}

/// Paint and grab lists a leaf appends into the frame.
#[derive(Clone, Debug, Default)]
pub struct Ink {
    pub paints: Vec<Paint>,
    pub segments: Vec<Segment>,
    pub targets: Vec<Target>,
}

impl Ink {
    pub fn rect(&mut self, rect: Rect, color: [f32; 3]) {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        self.paints.push(Paint {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            color,
            alpha: 1.0,
        });
    }

    pub fn label(&mut self, text: &str, x: f32, y: f32, color: [f32; 3]) {
        let (glyphs, _) = crate::small_text(text, x, y, color);
        self.paints.extend(glyphs);
    }

    pub fn take_from(&mut self, other: &mut Ink) {
        self.paints.append(&mut other.paints);
        self.segments.append(&mut other.segments);
        self.targets.append(&mut other.targets);
    }
}

/// Cubic Bezier on one axis. `u` is 0 at `p0` and 1 at `p3`.
#[must_use]
pub fn bezier(u: f32, p0: f32, p1: f32, p2: f32, p3: f32) -> f32 {
    let o = 1.0 - u;
    o * o * o * p0 + 3.0 * o * o * u * p1 + 3.0 * o * u * u * p2 + u * u * u * p3
}

/// Mirror a tangent through its key. Hermite drags use this.
#[must_use]
pub fn mirror(offset: [f32; 2]) -> [f32; 2] {
    [-offset[0], -offset[1]]
}
