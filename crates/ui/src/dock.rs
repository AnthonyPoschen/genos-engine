//! Dock layout. A split keeps a ratio. A leaf is one panel.
//!
//! The ratio is clamped so a drag cannot close a panel. Tabs inside a leaf are
//! not splits: the bottom leaf draws those itself.

use crate::layout::Rect;

const BAR: f32 = 6.0;
const TITLE: f32 = 22.0;
/// A ratio outside this range is pulled back in.
const MIN_RATIO: f32 = 0.15;
const MAX_RATIO: f32 = 0.85;

/// Pull a split ratio into the range a drag is allowed to set.
///
/// A finite value outside the range takes the near end. Positive infinity
/// takes the high end and negative infinity the low end, matching
/// [`f32::clamp`]. NaN has no end, so it takes the low end and the panel
/// stays open.
#[must_use]
pub fn clamp_ratio(ratio: f32) -> f32 {
    if ratio.is_nan() {
        MIN_RATIO
    } else {
        ratio.clamp(MIN_RATIO, MAX_RATIO)
    }
}

/// Which panel a leaf is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaf {
    Outliner,
    Assets,
    Viewport,
    Inspector,
    Bottom,
}

impl Leaf {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Outliner => "outliner",
            Self::Assets => "assets",
            Self::Viewport => "viewport",
            Self::Inspector => "inspector",
            Self::Bottom => "bottom",
        }
    }

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Outliner => "Outliner",
            Self::Assets => "Assets",
            Self::Viewport => "Viewport",
            Self::Inspector => "Inspector",
            Self::Bottom => "Curves",
        }
    }
}

/// A split or a leaf. The editor shell owns one of these at the root.
#[derive(Clone, Debug, PartialEq)]
pub enum DockNode {
    Split(Split),
    Leaf(Leaf),
}

/// One resizable division. `vertical` puts `first` on top. Otherwise `first`
/// is on the left. `ratio` is `first`'s share of the span after the bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    pub id: u32,
    pub vertical: bool,
    pub ratio: f32,
    pub first: Box<DockNode>,
    pub second: Box<DockNode>,
}

impl Split {
    fn clamped(&self) -> f32 {
        clamp_ratio(self.ratio)
    }
}

/// A leaf's outer rectangle, its title bar, and the box under the title.
#[derive(Clone, Copy, Debug)]
pub struct PlacedLeaf {
    pub leaf: Leaf,
    pub rect: Rect,
    pub title: Rect,
    pub content: Rect,
}

/// The bar the pointer drags. `span` is the rectangle that was divided, which
/// is what a ratio is measured against.
#[derive(Clone, Copy, Debug)]
pub struct SplitterGeom {
    pub id: u32,
    pub rect: Rect,
    pub vertical: bool,
    pub span: Rect,
}

/// Every leaf and every splitter for one viewport size.
#[derive(Clone, Debug)]
pub struct Layout {
    pub leaves: Vec<PlacedLeaf>,
    pub splitters: Vec<SplitterGeom>,
}

/// The editor's layout: assets, viewport, and selection panel side by side,
/// and a bottom leaf.
#[must_use]
pub fn editor_tree() -> DockNode {
    DockNode::Split(Split {
        id: 1,
        vertical: true,
        ratio: 0.62,
        first: Box::new(DockNode::Split(Split {
            id: 2,
            vertical: false,
            ratio: 0.21,
            first: Box::new(DockNode::Leaf(Leaf::Assets)),
            second: Box::new(DockNode::Split(Split {
                id: 3,
                vertical: false,
                ratio: 0.70,
                first: Box::new(DockNode::Leaf(Leaf::Viewport)),
                second: Box::new(DockNode::Leaf(Leaf::Inspector)),
            })),
        })),
        second: Box::new(DockNode::Leaf(Leaf::Bottom)),
    })
}

/// The curve-editor demo's layout: outliner | viewport | inspector, and a
/// bottom leaf.
#[must_use]
pub fn shell_tree() -> DockNode {
    DockNode::Split(Split {
        id: 1,
        vertical: true,
        ratio: 0.62,
        first: Box::new(DockNode::Split(Split {
            id: 2,
            vertical: false,
            ratio: 0.22,
            first: Box::new(DockNode::Leaf(Leaf::Outliner)),
            second: Box::new(DockNode::Split(Split {
                id: 3,
                vertical: false,
                ratio: 0.68,
                first: Box::new(DockNode::Leaf(Leaf::Viewport)),
                second: Box::new(DockNode::Leaf(Leaf::Inspector)),
            })),
        })),
        second: Box::new(DockNode::Leaf(Leaf::Bottom)),
    })
}

/// Place `root` into `viewport`.
#[must_use]
pub fn layout(root: &DockNode, viewport: Rect) -> Layout {
    let mut placed = Layout {
        leaves: Vec::new(),
        splitters: Vec::new(),
    };
    place(root, viewport, &mut placed);
    placed
}

fn place(node: &DockNode, rect: Rect, placed: &mut Layout) {
    match node {
        DockNode::Leaf(leaf) => {
            let title_h = TITLE.min(rect.h);
            placed.leaves.push(PlacedLeaf {
                leaf: *leaf,
                rect,
                title: Rect {
                    x: rect.x,
                    y: rect.y,
                    w: rect.w,
                    h: title_h,
                },
                content: Rect {
                    x: rect.x,
                    y: rect.y + title_h,
                    w: rect.w,
                    h: (rect.h - title_h).max(0.0),
                },
            });
        }
        DockNode::Split(split) => {
            let (first, bar, second) = divide(rect, split);
            place(&split.first, first, placed);
            place(&split.second, second, placed);
            placed.splitters.push(SplitterGeom {
                id: split.id,
                rect: bar,
                vertical: split.vertical,
                span: rect,
            });
        }
    }
}

fn divide(rect: Rect, split: &Split) -> (Rect, Rect, Rect) {
    let ratio = split.clamped();
    if split.vertical {
        let span = (rect.h - BAR).max(0.0);
        let first_h = span * ratio;
        let first = Rect {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: first_h,
        };
        let bar = Rect {
            x: rect.x,
            y: rect.y + first_h,
            w: rect.w,
            h: BAR.min(rect.h),
        };
        let second = Rect {
            x: rect.x,
            y: bar.y + bar.h,
            w: rect.w,
            h: (rect.y + rect.h - (bar.y + bar.h)).max(0.0),
        };
        (first, bar, second)
    } else {
        let span = (rect.w - BAR).max(0.0);
        let first_w = span * ratio;
        let first = Rect {
            x: rect.x,
            y: rect.y,
            w: first_w,
            h: rect.h,
        };
        let bar = Rect {
            x: rect.x + first_w,
            y: rect.y,
            w: BAR.min(rect.w),
            h: rect.h,
        };
        let second = Rect {
            x: bar.x + bar.w,
            y: rect.y,
            w: (rect.x + rect.w - (bar.x + bar.w)).max(0.0),
            h: rect.h,
        };
        (first, bar, second)
    }
}

/// Write `ratio` onto the split `id`. The value is clamped.
///
/// Returns false when no split has that id.
pub fn set_ratio(node: &mut DockNode, id: u32, ratio: f32) -> bool {
    match node {
        DockNode::Leaf(_) => false,
        DockNode::Split(split) => {
            if split.id == id {
                split.ratio = clamp_ratio(ratio);
                return true;
            }
            set_ratio(&mut split.first, id, ratio) || set_ratio(&mut split.second, id, ratio)
        }
    }
}

/// The stored ratio of split `id`, after clamping.
#[must_use]
pub fn ratio_of(node: &DockNode, id: u32) -> Option<f32> {
    match node {
        DockNode::Leaf(_) => None,
        DockNode::Split(split) => {
            if split.id == id {
                Some(split.clamped())
            } else {
                ratio_of(&split.first, id).or_else(|| ratio_of(&split.second, id))
            }
        }
    }
}

/// Every split id and its clamped ratio, parents before children.
pub fn collect_ratios(node: &DockNode, out: &mut Vec<(u32, f32)>) {
    if let DockNode::Split(split) = node {
        out.push((split.id, split.clamped()));
        collect_ratios(&split.first, out);
        collect_ratios(&split.second, out);
    }
}

/// The ratio a pointer at `(x, y)` would give this splitter.
#[must_use]
pub fn ratio_at(splitter: &SplitterGeom, x: f32, y: f32) -> f32 {
    let raw = if splitter.vertical {
        if splitter.span.h <= 1.0 {
            MIN_RATIO
        } else {
            (y - splitter.span.y) / splitter.span.h
        }
    } else if splitter.span.w <= 1.0 {
        MIN_RATIO
    } else {
        (x - splitter.span.x) / splitter.span.w
    };
    raw.clamp(MIN_RATIO, MAX_RATIO)
}
