//! Stage 1 of the editor: one dock window on the engine's scene.
//!
//! Hierarchy lists the scene and selects. The inspector shows that handle.
//! The viewport frame is the selection's world position. The bottom leaf is
//! the lighting debug menu, one page per tab of `menu.txt`. An agent uses
//! [`Editor::inspect`] and [`Editor::drive`].
//!
//! - Replicated state: none. The editor edits a scene on its machine.
//! - Authority: the editor process, for the scene it has open.
//! - Prediction / rollback: none. [`Editor::remember`] and [`Editor::restore`]
//!   are a local snapshot of the selection, not a network rollback.
//! - Determinism: the same `drive` text on the same scene writes the same
//!   `inspect` text.
//! - Headless server: this crate opens no window. A server links no editor crate.

mod checks;
mod pages;
mod window;

pub use checks::{
    check_commands, check_key, check_label, f_key_only, fit_tab, tab_keeps_words, Command,
    COMMANDS, LABEL_LIMIT, LEAF_TITLES, MENUS,
};
pub use pages::{parse_menu, setting_keys, DebugPage, DebugRow};
pub use window::{prove, Editor, HIERARCHY_ROW_H};
