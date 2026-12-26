//! Heat-haze settings, sources, and last-dispatch stats.

#![expect(
    clippy::as_conversions,
    reason = "JSON numbers arrive as f64 and heat sources store f32"
)]

use genos_mcp::json::Value;
use genos_render::HeatSource;
use genos_scene::HeatSettings;

use super::{Ctx, Step};
use crate::value::{list, num, obj, text, vec3, Args};

pub(super) fn dispatch(name: &str, args: &Args, ctx: &mut Ctx) -> Result<Option<Step>, String> {
    let reply = |v: Value| Ok(Some(Step::Reply(v)));
    match name {
        "get_heat_settings" => reply(settings_value(&ctx.host.scene().heat)),
        "set_heat_settings" => {
            apply_update(&mut ctx.host.scene().heat, args.0)?;
            reply(settings_value(&ctx.host.scene().heat))
        }
        "get_heat_stats" => reply(stats_value(ctx)),
        "get_heat_sources" => reply(sources_value(&ctx.host.heat_sources())),
        "set_heat_sources" => {
            let sources = parse_sources(args)?;
            ctx.host.set_heat_sources(sources)?;
            reply(sources_value(&ctx.host.heat_sources()))
        }
        _ => Ok(None),
    }
}

fn settings_value(settings: &HeatSettings) -> Value {
    obj(vec![("text", text(settings.to_text()))])
}

fn stats_value(ctx: &mut Ctx) -> Value {
    let stats = ctx.renderer.heat_stats();
    let sources = ctx.renderer.heat_sources();
    obj(vec![
        ("text", text(ctx.host.scene().heat.to_text())),
        ("sources", num(f64::from(stats.sources))),
        ("dispatches", num(f64::from(stats.dispatches))),
        ("live", sources_value(sources)),
    ])
}

fn sources_value(sources: &[HeatSource]) -> Value {
    list(
        sources
            .iter()
            .map(|source| {
                obj(vec![
                    ("origin", vec3(source.origin)),
                    ("direction", vec3(source.direction)),
                    ("radius", num(f64::from(source.radius))),
                    ("length", num(f64::from(source.length))),
                    ("strength", num(f64::from(source.strength))),
                ])
            })
            .collect(),
    )
}

fn apply_update(settings: &mut HeatSettings, args: &Value) -> Result<(), String> {
    let Value::Object(pairs) = args else {
        return Err("heat settings are an object".into());
    };
    if let Some(body) = args.get("text").and_then(Value::as_str) {
        for line in body.split(['\n', ';']) {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("heat line needs key=value, got {line}"));
            };
            settings.set_key(key, value)?;
        }
    }
    for (key, value) in pairs {
        if key == "text" {
            continue;
        }
        settings.set_key(key, &value_text(value)?)?;
    }
    Ok(())
}

fn value_text(value: &Value) -> Result<String, String> {
    if let Some(text) = value.as_str() {
        return Ok(text.to_string());
    }
    if let Some(flag) = value.as_bool() {
        return Ok(if flag { "on" } else { "off" }.into());
    }
    if let Some(number) = value.as_f64() {
        return Ok(number.to_string());
    }
    Err("heat value is text, a switch, or a number".into())
}

fn parse_sources(args: &Args) -> Result<Vec<HeatSource>, String> {
    args.only("set_heat_sources", &["sources"])?;
    let Some(Value::Array(items)) = args.0.get("sources") else {
        return Err("set_heat_sources needs sources".into());
    };
    let mut sources = Vec::new();
    for item in items {
        sources.push(parse_source(item)?);
    }
    Ok(sources)
}

fn parse_source(item: &Value) -> Result<HeatSource, String> {
    Ok(HeatSource {
        origin: triple(item, "origin")?,
        direction: triple(item, "direction")?,
        radius: number(item, "radius")?,
        length: number(item, "length")?,
        strength: number(item, "strength")?,
    })
}

fn triple(item: &Value, key: &str) -> Result<[f32; 3], String> {
    let Some(Value::Array(values)) = item.get(key) else {
        return Err(format!("{key} is [x, y, z]"));
    };
    if values.len() != 3 {
        return Err(format!("{key} is [x, y, z]"));
    }
    let mut out = [0.0; 3];
    for (slot, value) in out.iter_mut().zip(values) {
        *slot = value
            .as_f64()
            .ok_or_else(|| format!("{key} is [x, y, z]"))? as f32;
    }
    Ok(out)
}

fn number(item: &Value, key: &str) -> Result<f32, String> {
    item.get(key)
        .and_then(Value::as_f64)
        .map(|value| value as f32)
        .ok_or_else(|| format!("{key} is a number"))
}
