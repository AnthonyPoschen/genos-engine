//! Panel rows built from one settings value: the numeric slider row and the
//! Net fold of the Perf page.

use genos_ui::{PanelRow, PanelSlider};

/// The Net fold of the Perf page: one slider per `NetSettings` key in `NET_ROWS`.
const NET_ROWS: [(&str, &str, u32, f64, f64, f64); 7] = [
    ("snapshot_every", "Snapshot every", 5400, 1.0, 6.0, 1.0),
    ("interp_ticks", "Interp ticks", 5401, 0.0, 30.0, 1.0),
    ("snapshot_bytes", "Snapshot bytes", 5402, 0.0, 12000.0, 100.0),
    ("input_redundancy", "Input frames", 5403, 1.0, 8.0, 1.0),
    ("link_latency_ms", "Link latency", 5404, 0.0, 500.0, 5.0),
    ("link_jitter_ms", "Link jitter", 5405, 0.0, 100.0, 1.0),
    ("link_loss_pct", "Link loss", 5406, 0.0, 50.0, 0.5),
];

pub(crate) fn number_row(label: &str, id: u32, value: f64, min: f64, max: f64, step: f64) -> PanelRow {
    PanelRow {
        label: label.into(),
        buttons: Vec::new(),
        slider: Some(PanelSlider::range(
            id,
            value,
            min,
            max,
            step,
            format!("{value:.3}"),
        )),
        dropdown: None,
        checks: Vec::new(),
    }
}

pub(crate) fn net_row(net: &genos_net::NetSettings, name: &str) -> Option<PanelRow> {
    let key = name.strip_prefix("net_")?;
    let (_, label, id, min, max, step) = NET_ROWS.iter().find(|row| row.0 == key)?;
    let value = match key {
        "snapshot_every" => f64::from(net.snapshot_every),
        "interp_ticks" => f64::from(net.interp_ticks),
        "snapshot_bytes" => f64::from(net.snapshot_bytes),
        "input_redundancy" => f64::from(net.input_redundancy),
        "link_latency_ms" => net.link_latency_ms,
        "link_jitter_ms" => net.link_jitter_ms,
        "link_loss_pct" => net.link_loss_pct,
        _ => return None,
    };
    Some(number_row(label, *id, value, *min, *max, *step))
}

/// The `NetSettings` key and its text for a Net slider, or `None`.
pub(crate) fn net_slider(id: u32, value: f64) -> Option<(&'static str, String)> {
    let row = NET_ROWS.iter().find(|row| row.2 == id)?;
    let text = if row.5 >= 1.0 { format!("{:.0}", value.round()) } else { format!("{value}") };
    Some((row.0, text))
}
