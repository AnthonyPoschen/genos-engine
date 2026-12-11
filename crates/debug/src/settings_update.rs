//! Partial updates and replies for the event-loop and networking settings
//! commands (`get_event_loop`, `set_event_loop`, `get_net_settings`,
//! `set_net_settings`).

use genos_mcp::json::Value;
use genos_scene::EventLoopSettings;

use crate::value::{num, obj, text};

pub(crate) fn event_loop_value(settings: EventLoopSettings) -> Value {
    obj(vec![
        ("text", text(settings.to_text())),
        ("longest_stall_ms", num(settings.longest_stall_ms)),
    ])
}

pub(crate) fn apply_event_loop_update(settings: &mut EventLoopSettings, args: &Value) -> Result<(), String> {
    let Value::Object(pairs) = args else {
        return Err("event-loop settings are an object".into());
    };
    if let Some(body) = args.get("text").and_then(|v| v.as_str()) {
        for line in body.split(['\n', ';']) {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("event-loop line needs key=value, got {line}"));
            };
            settings.set_key(key, value)?;
        }
    }
    for (key, value) in pairs {
        if key == "text" {
            continue;
        }
        settings.set_key(key, &event_loop_value_text(value)?)?;
    }
    Ok(())
}

pub(crate) fn net_value(settings: &genos_net::NetSettings) -> Value {
    obj(vec![
        ("text", text(settings.to_text())),
        ("snapshot_hz", num(60.0 / f64::from(settings.snapshot_every.max(1)))),
        ("interp_ms", num(f64::from(settings.interp_ticks) * 1000.0 / 60.0)),
    ])
}

/// A partial `NetSettings` update: a `text` field of `key=value` lines, then
/// each other field as one key. A refused key leaves the value unchanged.
pub(crate) fn apply_net_update(settings: &mut genos_net::NetSettings, args: &Value) -> Result<(), String> {
    let Value::Object(pairs) = args else {
        return Err("net settings are an object".into());
    };
    let mut next = settings.clone();
    if let Some(body) = args.get("text").and_then(|v| v.as_str()) {
        for line in body.split(['\n', ';']) {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("net line needs key=value, got {line}"));
            };
            next.set_key(key, value)?;
        }
    }
    for (key, value) in pairs {
        if key == "text" {
            continue;
        }
        next.set_key(key, &event_loop_value_text(value)?)?;
    }
    *settings = next;
    Ok(())
}

fn event_loop_value_text(value: &Value) -> Result<String, String> {
    if let Some(text) = value.as_str() {
        return Ok(text.to_string());
    }
    if let Some(n) = value.as_f64() {
        if n.fract() == 0.0 && n.abs() < 1.0e15 {
            return Ok(format!("{n:.0}"));
        }
        return Ok(format!("{n:?}"));
    }
    Err("an event-loop value is a string or a number".into())
}
