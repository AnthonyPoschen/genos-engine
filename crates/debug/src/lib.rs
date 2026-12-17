//! Live debugging and verification tools for any example.
//!
//! An example creates [`Tools`], calls [`Tools::scene_dt`] for its scene time,
//! [`Tools::before_draw`] before it draws and [`Tools::after_draw`] after. The same
//! commands then arrive from the MCP port (`tools/call`, `POST /cmd/<name>`) and
//! from rhai scripts ([`script`]), which the headless runner uses for regression
//! tests. See `docs/systems/debugging.md`.

pub mod commands;
pub mod foliage;
pub use genos_fog_ref as fog_ref;
pub mod gi_metrics;
pub mod image;
pub mod knobs;
mod material_stats;
pub mod noise_gate;
pub mod png;
pub mod reference;
pub mod script;
mod settings_update;
pub mod tools;
mod value;

pub use image::{Diff, Flicker, FlickerReport, Image, Luminance, Region};
pub use knobs::{CheckpointPose, Host, Knob, LoadPace, SavedLook};
pub use reference::{
    compare, compare_linear, render as render_reference, Compare, RefSetup, Reference,
};
pub use tools::{Ctx, FrameTiming, Look, Tools, DEFAULT_STEP};
