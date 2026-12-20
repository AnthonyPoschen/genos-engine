#![expect(clippy::as_conversions, reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md")]
#![expect(clippy::must_use_candidate, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]

//! UI layout and pointer behavior.
//!
//! A tree resolves to rectangles with no window and no Vulkan. A screen root
//! stays on the viewport. A world root follows a world point through the camera.
//! Children in the flow use Clay sizing. A child with a [`Place`] stays out of
//! that flow. The lighting frame draws a sun on the first lamp and moves that
//! lamp with notched sliders. On Omarchy, the lighting panel uses the current
//! theme colors. The editor dock, the curve editor, and the node wires are
//! [`DockShell`].

mod arc;
mod controls;
mod dropdown;
mod edit;
mod focus;
mod fps;
mod interact;
mod kind;
mod layers;
mod nav;
mod layout;
pub mod omarchy;
mod outline;
mod workspace_font;
pub use workspace_font::{desktop_face, desktop_face_at, WorkspaceFont};
mod panel;
mod profile;
mod slider;
mod snapshot;
mod text;
mod theme;
mod curve;
pub mod dock;
mod handles;
mod nodes;
mod shell;

/// Idle, hover, and pressed colors. Pointer state picks one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub background: [f32; 3],
    pub border: [f32; 3],
}

/// A line in window pixels, `width` pixels across. The renderer draws it as a thin
/// quad in the same draw as the panel rectangles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub width: f32,
    pub color: [f32; 3],
}

/// Picture filter the lighting panel can select. `Off` is the unfiltered picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureMode {
    Off = 0,
    Fxaa = 1,
}

impl PictureMode {
    /// Code the renderer reads. `0` is off and `1` is FXAA.
    pub fn code(self) -> u8 {
        self as u8
    }
}

/// A control the lighting panel can fire.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// Set the first lamp on axis 0, 1, or 2 (`x`, `y`, `z`) to `position`.
    SetLamp { axis: u8, position: f32 },
    /// Multiply `Light.color`. Brightness is the mean of that color.
    ScaleIntensity(f32),
    /// Select the picture filter for the next presented frame.
    SetAntialias(PictureMode),
    /// Start or hold the red box path. The caller keeps the on/off state.
    ToggleBoxRun,
    /// A press on a game button in a [`button_panel`]. The game reads the id.
    Press(u32),
    /// A [`PanelSlider`] held or clicked to `value` (already snapped to its step).
    Slide { id: u32, value: f64 },
    /// A choice picked from an open [`crate::PanelDropdown`].
    Select { id: u32, value: f64 },
    /// A press on a [`crate::PanelCheck`]. `on` is the state after the press.
    Toggle { id: u32, on: bool },
}

pub use arc::arc_segments;
pub use focus::{Consumed, FocusManager, InputKind, InputPolicy};
pub use edit::{typed_char, Caret};
pub use interact::frame;
pub use kind::{Event, Kind};
pub use layers::LayerRole;
pub use nav::ui_actions;
pub use omarchy::user_config_dir;
pub use fps::FpsOverlay;
pub use layout::{layout, Align, Direction, Node, Pad, Place, Rect, Sizing, Space};
pub use outline::{
    paint_node_text, raster_outline, shape_ltr, shape_outline, AtlasGlyph, OutlineFont, PlacedGlyph,
    ShapedText,
};
pub use snapshot::paint_snapshot;
pub use text::TextFace;

/// Small text as rectangles to paint, its top left at `(x, y)` in pixels,
/// and the width it takes. For a label on the picture (the mesh viewer's
/// vertex and face IDs).
pub fn small_text(label: &str, x: f32, y: f32, color: [f32; 3]) -> (Vec<Paint>, f32) {
    let paints = text::blots_small(label, x, y)
        .into_iter()
        .map(|blot| Paint { x: blot.x, y: blot.y, w: blot.w, h: blot.h, color, alpha: 1.0 })
        .collect();
    #[expect(clippy::cast_precision_loss, reason = "a label's length")]
    let width = label.chars().count() as f32 * text::SMALL_ADVANCE;
    (paints, width)
}
pub use theme::{
    apply_looks, looks, theme_dark, theme_from_palette, theme_light, Looks, Theme,
};
pub use panel::{
    apply_frame_action, apply_lamp, button_panel, button_panel_blocks, button_panel_sections,
    lighting_frame, show_menu_tab, Frame, Paint, PanelBlock, PanelButton, PanelCheck,
    PanelDropdown, PanelRow, PanelSection, PanelSlider, PanelTab, PanelTabs, Pointer, Shown, State,
    MENU_DOCK, MENU_HIDE, MENU_SHOW, PANEL_ID, TOP_BAR_HEIGHT, top_bar,
};
pub use profile::{
    inspect_region, profile_overlay, remember_frame, FrameSample, OpenFrame, PlotScale,
    ProfileGraph, ProfileLine, ProfilePoint, ProfileStream, ProfileView, RegionHit, StageSample,
    DRAW_STAGE, GRAPH_BUCKET, GRAPH_WINDOW, OVERLAY_PERIOD, STAGE_COUNT, STAGE_LABELS,
};
pub use slider::{SliderStep, LABEL_DIM, LABEL_HOT};
pub use handles::{Edit, GrabKind, Interpolation, KeyChange, KeyState, Target};
pub use shell::{ClearTarget, DockFrame, DockPointer, DockShell, LeafBox, Proof, CLEAR_COLOR};

/// Ids for the lighting panel the camera frame submits.
pub mod id {
    pub const PANEL: u32 = 1;
    pub const TITLE: u32 = 2;
    /// Notched slider for the lamp X position.
    pub const X: u32 = 3;
    /// Notched slider for the lamp Y position.
    pub const Y: u32 = 4;
    /// Notched slider for the lamp Z position.
    pub const Z: u32 = 5;
    pub const DIM: u32 = 9;
    pub const BRIGHT: u32 = 10;
    /// World-space sun on the first lamp. It is not a control.
    pub const SUN: u32 = 11;
    /// Unfiltered picture.
    pub const AA_OFF: u32 = 12;
    /// Luminance-edge picture filter.
    pub const AA_FXAA: u32 = 13;
    /// Double-resolution picture, then a tent downsample.
    /// Starts or holds the red box path.
    pub const BOX_RUN: u32 = 15;
}
