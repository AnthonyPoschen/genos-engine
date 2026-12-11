//! The network commands' catalogue entries.

use super::{spec, CommandSpec};

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        spec(
            "get_net_settings",
            "The networking settings on the scene (text form): snapshot_every, interp_ticks, snapshot_bytes, input_redundancy, delta, interest_radius_m, sim_radius_m, relevancy_hold_ticks, link_latency_ms, link_jitter_ms, link_loss_pct, link_seed, max_players, max_relevant, relay, session_token. Also snapshot_hz and interp_ms. genos-net-view runs a session with the same keys and has net_metrics, net_dump, net_snapshot, and net_restore.",
        ),
        spec(
            "set_net_settings",
            "Partial networking update. Keys match the settings text, with or without the net. prefix. A text field overlays key=value lines. A refused key leaves every key unchanged.",
        ),
    ]
}
