//! The editor window: viewport, selection panel, and debug pages.
//!
//! A viewport ray picks a wall, a solid, a light, or a model. The selection
//! panel is a read-only bill of materials for what was picked. There is no
//! hierarchy panel: parent and child links stay in the scene and move
//! together, and an agent can select by name. Undo restores the bits stored
//! on the editor step. Rename, duplicate, delete, and reparent of an object
//! that already has a parent are one undo step each.
//! Settings shows the debug menu over the viewport. An agent uses
//! [`Editor::inspect`] and [`Editor::drive`].
//!
//! - Replicated state: none. The editor edits a scene on its machine.
//! - Authority: the editor process, for the scene it has open.
//! - Prediction / rollback: none. Undo is the editor's history.
//!   [`Editor::remember`] and [`Editor::restore`] snapshot the selection.
//! - Determinism: the same `drive` text on the same scene writes the same
//!   `inspect` text.
//! - This crate opens no window. The project editor can host the dock headlessly.
//!   The project worker owns shared history and persists accepted scene changes.

mod checks;
mod debug_panel;
mod exposure;
pub mod input;
mod pages;
use genos_scene::pick;
mod ui_layers;
mod widgets;
mod window;

pub use checks::{
    check_commands, check_key, check_label, f_key_only, fit_tab, tab_keeps_words, Command,
    COMMANDS, LABEL_LIMIT, MENUS,
};
pub use debug_panel::{DebugEvent, DebugWidget};
pub use exposure::{ExposedObject, ObjectExposure};
pub use pages::{parse_menu, setting_keys, DebugPage, DebugRow};
pub use pick::{pick_ray, Pick, LIGHT_RADIUS};
pub use window::{
    prove, AskInbox, AssetKind, Editor, EditorInput, EditorKey, EditorPaint, MeshSource, Open, OrbitCamera,
    PlayMenu, PreviewMaterial, SuspensionReadout, ViewChannel, ViewerState, AdsView,
};
