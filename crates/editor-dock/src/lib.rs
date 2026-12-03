//! The editor window: hierarchy, viewport, inspector, and debug pages.
//!
//! Hierarchy lists the scene and selects. A viewport ray picks a wall, a
//! solid, or a light. The inspector writes one field through `Scene::set_field`.
//! Undo restores the bits stored on the editor step. Rename, duplicate,
//! delete, and reparent of an object that already has a parent are one undo
//! step each.
//! The bottom leaf is the lighting debug menu, drawn with the dock's own
//! controls. An agent uses
//! [`Editor::inspect`] and [`Editor::drive`].
//!
//! - Replicated state: none. The editor edits a scene on its machine.
//! - Authority: the editor process, for the scene it has open.
//! - Prediction / rollback: none. Undo is the editor's history.
//!   [`Editor::remember`] and [`Editor::restore`] snapshot the selection.
//! - Determinism: the same `drive` text on the same scene writes the same
//!   `inspect` text.
//! - Headless server: this crate opens no window. A server links no editor crate.

mod checks;
mod debug_panel;
mod pages;
mod pick;
mod widgets;
mod window;

pub use checks::{
    check_commands, check_key, check_label, f_key_only, fit_tab, tab_keeps_words, Command,
    COMMANDS, LABEL_LIMIT, LEAF_TITLES, MENUS,
};
pub use debug_panel::{DebugEvent, DebugWidget};
pub use pages::{parse_menu, setting_keys, DebugPage, DebugRow};
pub use pick::{pick_ray, Pick, LIGHT_RADIUS};
pub use window::{
    prove, AssetKind, Editor, EditorInput, EditorKey, EditorPaint, Open, OrbitCamera, HIERARCHY_ROW_H,
};
