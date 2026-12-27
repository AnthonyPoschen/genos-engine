#![expect(clippy::must_use_candidate, reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md")]

//! Loopback MCP session for the live scene.
//!
//! The camera process binds `127.0.0.1` and writes a discovery record for its
//! process id. A client that did not start the process reads that record,
//! skips a record whose process is gone, and speaks MCP on the URL.

pub mod audio;
pub mod command;
mod control;
mod discover;
mod http;
pub mod inspect;
pub mod json;
mod lighting;
mod live;
pub mod open_scenes;
#[cfg(target_os = "linux")]
pub mod terrain_view;
mod project;
mod rpc;

pub use control::{
    activity, note_activity, finish_shot, post_settings, publish_settings, requeue_shot, settings_text, shot_bytes, shot_path,
    take_settings, take_shot_request, wait_shot, LightingSettings,
};
pub use discover::{discovery_dir, endpoint_at, live_endpoints, Endpoint};
pub use http::Server;
pub use json::{encode, parse, Value};
pub use lighting::publish as publish_lighting;
pub use live::{camera_value, Host, SCENE_URI};
pub use project::{HistorySettings, ProjectPicture, ProjectScene, ProjectSession};
pub use rpc::{
    command_timeout as rpc_timeout, project_initialize, project_read_only, project_tools, tool_content, tool_image,
};

/// The loopback port the picture serves. `GENOS_MCP_PORT` overrides it.
pub const PORT: u16 = 8765;

/// Port for [`Server::start_on`]. The environment wins when it is a number.
#[allow(
    clippy::disallowed_methods,
    reason = "GENOS_MCP_PORT is the documented port override. docs/LINT_RULES.md"
)]
pub fn listen_port() -> u16 {
    std::env::var("GENOS_MCP_PORT")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(PORT)
}
