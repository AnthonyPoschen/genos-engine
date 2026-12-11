//! Value and update helpers for the settings tools: each one turns an engine
//! settings struct into its MCP value, or applies an MCP update to it.

use genos_load::MaterialSettings;
use genos_mcp::json::Value;
use genos_render::Renderer;
use genos_scene::{
    DebugSettings, EventLoopSettings, FogSettings, FpsCounterSettings, HdrSettings, LightingSettings,
    MenuSettings, OutputMode, ParticleSettings, ReflectionSettings, Scene,
};

use crate::value::{list, num, obj, text};

pub(super) fn lighting_report(body: &str, renderer: &Renderer) -> Value {
    let ms = renderer.lighting_pass_ms();
    let counts = renderer.lighting_dispatches();
    let names = Renderer::lighting_bucket_names();
    let passes = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            obj(vec![
                ("name", text(*name)),
                ("ms", num(ms.get(i).copied().unwrap_or(0.0))),
                (
                    "dispatches",
                    num(counts.get(i).copied().unwrap_or(0) as f64),
                ),
            ])
        })
        .collect();
    obj(vec![
        ("text", text(body)),
        ("passes", list(passes)),
        ("post_ms_device", num(renderer.post_ms_device())),
        ("post_vram_device", num(renderer.post_vram_device())),
    ])
}

pub(super) fn lighting_value_text(value: &Value) -> Result<String, String> {
    if let Some(text) = value.as_str() {
        return Ok(text.to_string());
    }
    if let Some(on) = value.as_bool() {
        return Ok(if on { "on".into() } else { "off".into() });
    }
    if let Some(n) = value.as_f64() {
        if n.fract() == 0.0 && n.abs() < 1.0e15 {
            return Ok(format!("{n:.0}"));
        }
        return Ok(format!("{n:?}"));
    }
    if let Some(items) = value.as_array() {
        let parts = items
            .iter()
            .map(lighting_value_text)
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(parts.join(","));
    }
    Err("a lighting value is a string, number, bool, or list".into())
}

pub(super) fn event_loop_value(settings: &EventLoopSettings) -> Value {
    obj(vec![
        ("text", text(settings.to_text())),
        ("longest_stall_ms", num(settings.longest_stall_ms)),
    ])
}

pub(super) fn apply_event_loop_update(settings: &mut EventLoopSettings, args: &Value) -> Result<(), String> {
    let Value::Object(pairs) = args else {
        return Err("event-loop settings are an object".into());
    };
    if let Some(body) = args.get("text").and_then(|v| v.as_str()) {
        for line in body.split(|c| c == '\n' || c == ';') {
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

pub(super) fn event_loop_value_text(value: &Value) -> Result<String, String> {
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

pub(super) fn reflection_stats_value(grade: Option<&genos_render::ReflectionGrade>) -> Value {
    let ran = grade.is_some_and(|grade| grade.ran);
    let rays = grade.map_or(0, |grade| grade.rays);
    let views = grade.map_or(0, |grade| grade.views);
    let gpu_ns = grade.map_or(0, |grade| grade.gpu_ns);
    let vram_bytes = grade.map_or(0, |grade| grade.vram_bytes);
    obj(vec![
        ("ran", Value::Bool(ran)),
        ("rays", num(f64::from(rays))),
        ("views", num(f64::from(views))),
        ("gpu_ns", num(gpu_ns as f64)),
        ("vram_bytes", num(vram_bytes as f64)),
        ("ms_frac", text("NOT-IMPLEMENTED")),
        ("vram_frac", text("NOT-IMPLEMENTED")),
    ])
}

pub(super) fn reflection_value(settings: &ReflectionSettings) -> Value {
    obj(vec![
        ("text", text(settings.to_text())),
        ("enabled", Value::Bool(settings.enabled)),
        ("rough_cutoff", num(f64::from(settings.rough_cutoff))),
        ("mirror_cutoff", num(f64::from(settings.mirror_cutoff))),
        ("mirror_views", num(f64::from(settings.mirror_views))),
        ("rays", num(f64::from(settings.rays))),
        ("shore_cap", num(f64::from(settings.shore_cap))),
        ("caustics", text(settings.caustics.as_str())),
        ("tracer", text(settings.tracer.as_str())),
        ("water", Value::Bool(settings.water)),
    ])
}

pub(super) fn apply_reflection_update(settings: &mut ReflectionSettings, args: &Value) -> Result<(), String> {
    let Value::Object(pairs) = args else {
        return Err("reflection settings are an object".into());
    };
    if let Some(body) = args.get("text").and_then(|v| v.as_str()) {
        for line in body.split(|c| c == '\n' || c == ';') {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("reflection line needs key=value, got {line}"));
            };
            settings.set_key(key, value)?;
        }
    }
    for (key, value) in pairs {
        if key == "text" {
            continue;
        }
        settings.set_key(key, &reflection_value_text(value)?)?;
    }
    Ok(())
}

pub(super) fn reflection_value_text(value: &Value) -> Result<String, String> {
    if let Some(text) = value.as_str() {
        return Ok(text.to_string());
    }
    if let Some(on) = value.as_bool() {
        return Ok(if on { "on" } else { "off" }.to_string());
    }
    if let Some(number) = value.as_f64() {
        if number.fract() == 0.0 && number.abs() < 1.0e7 {
            return Ok(format!("{:.0}", number.round()));
        }
        return Ok(format!("{number:?}"));
    }
    Err("a reflection value is a string, number, or bool".into())
}

pub(super) fn hdr_value(settings: &HdrSettings, renderer: &Renderer) -> Value {
    let (format, color_space) = renderer.hdr_surface();
    let chosen = match settings.output {
        OutputMode::Auto => "auto",
        OutputMode::Sdr => "sdr",
        OutputMode::Hdr10 => "hdr10",
        OutputMode::Scrgb => "scrgb",
    };
    obj(vec![
        ("text", text(settings.to_text())),
        ("ev100", num(renderer.hdr_ev100())),
        ("exposure", num(renderer.hdr_exposure())),
        (
            "scales",
            list(renderer.hdr_scales().into_iter().map(num).collect()),
        ),
        ("grade", text("scene")),
        ("frame_dt", num(f64::from(renderer.frame_dt()))),
        ("still_pop", num(renderer.hdr_still_pop())),
        (
            "histogram",
            list(
                renderer
                    .hdr_histogram()
                    .into_iter()
                    .map(|count| num(count as f64))
                    .collect(),
            ),
        ),
        (
            "surfaces",
            list(vec![obj(vec![
                ("format", num(format as f64)),
                ("color_space", num(color_space as f64)),
            ])]),
        ),
        ("chosen", text(chosen)),
        ("resolved", text(renderer.hdr_resolved())),
        ("pq_white", num(renderer.hdr_pq_white())),
        ("scrgb_white", num(renderer.hdr_scrgb_white())),
        ("hdr_ms", num(renderer.hdr_ms())),
        ("hdr_vram_bytes", num(renderer.hdr_vram_bytes())),
        ("post_ms_device", num(renderer.post_ms_device())),
        ("post_vram_device", num(renderer.post_vram_device())),
    ])
}

pub(super) fn apply_hdr_update(settings: &mut HdrSettings, args: &Value) -> Result<(), String> {
    let Value::Object(pairs) = args else {
        return Err("hdr settings are an object".into());
    };
    if let Some(body) = args.get("text").and_then(|v| v.as_str()) {
        for line in body.split(|c| c == '\n' || c == ';') {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("hdr line needs key=value, got {line}"));
            };
            settings.set_key(key, value)?;
        }
    }
    for (key, value) in pairs {
        if key == "text" {
            continue;
        }
        settings.set_key(key, &lighting_value_text(value)?)?;
    }
    Ok(())
}

pub(super) fn fog_settings_value(settings: &FogSettings) -> Value {
    obj(vec![
        ("text", text(settings.to_text())),
        ("enabled", Value::Bool(settings.enabled)),
        ("density", num(f64::from(settings.density))),
        ("height", num(f64::from(settings.height))),
        ("thickness", num(f64::from(settings.thickness))),
        ("albedo", num(f64::from(settings.albedo))),
        ("phase_g", num(f64::from(settings.phase_g))),
        ("gi", Value::Bool(settings.gi)),
        ("history", Value::Bool(settings.history)),
        ("grid_width", num(f64::from(settings.grid_width))),
        ("grid_height", num(f64::from(settings.grid_height))),
        ("grid_slices", num(f64::from(settings.grid_slices))),
        ("samples", num(f64::from(settings.samples))),
        ("view", text(settings.inspect.name())),
        ("view_line", text(settings.inspect_line())),
    ])
}

pub(super) fn apply_fog_update(settings: &mut FogSettings, args: &Value) -> Result<(), String> {
    let Value::Object(pairs) = args else {
        return Err("fog settings are an object".into());
    };
    if let Some(body) = args.get("text").and_then(|v| v.as_str()) {
        for line in body.split(|c| c == '\n' || c == ';') {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("fog line needs key=value, got {line}"));
            };
            settings.set_key(key, value)?;
        }
    }
    for (key, value) in pairs {
        if key == "text" {
            continue;
        }
        settings.set_key(key, &fog_value_text(value)?)?;
    }
    Ok(())
}

pub(super) fn fog_value_text(value: &Value) -> Result<String, String> {
    if let Some(text) = value.as_str() {
        return Ok(text.to_string());
    }
    if let Some(on) = value.as_bool() {
        return Ok(if on { "on".into() } else { "off".into() });
    }
    if let Some(n) = value.as_f64() {
        if n.fract() == 0.0 && n.abs() < 1.0e15 {
            return Ok(format!("{n:.0}"));
        }
        return Ok(format!("{n:?}"));
    }
    Err("a fog value is a string, number, or bool".into())
}

pub(super) fn particle_settings_value(settings: &ParticleSettings) -> Value {
    obj(vec![("text", text(settings.to_text()))])
}

pub(super) fn apply_particle_update(settings: &mut ParticleSettings, args: &Value) -> Result<(), String> {
    let Value::Object(pairs) = args else {
        return Err("particle settings are an object".into());
    };
    if let Some(body) = args.get("text").and_then(|v| v.as_str()) {
        for line in body.split(['\n', ';']) {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("particle line needs key=value, got {line}"));
            };
            settings.set_key(key, value)?;
        }
    }
    for (key, value) in pairs {
        if key == "text" {
            continue;
        }
        settings.set_key(key, &fog_value_text(value)?)?;
    }
    Ok(())
}

pub(super) fn particle_stats_value(settings: &ParticleSettings, renderer: &Renderer) -> Value {
    let stats = renderer.particle_stats();
    obj(vec![
        ("text", text(settings.to_text())),
        ("line", text(stats.line())),
        ("fx.sim_ms", num(stats.sim_ms)),
        ("fx.sim_init_ms", num(stats.sim_init_ms)),
        ("fx.sim_death_ms", num(stats.sim_death_ms)),
        ("fx.sim_emit_ms", num(stats.sim_emit_ms)),
        ("fx.sim_compact_ms", num(stats.sim_compact_ms)),
        ("fx.sort_ms", num(stats.sort_ms)),
        ("fx.draw_ms", num(stats.draw_ms)),
        ("fx.alive", num(f64::from(stats.alive))),
        ("fx.spawned", num(f64::from(stats.spawned))),
        ("fx.overdraw_px", num(f64::from(stats.overdraw_px))),
        ("fx.vram_mb", num(stats.vram_mb)),
        ("max_particles", num(f64::from(stats.max_particles))),
        ("count", num(f64::from(stats.count))),
        ("draw_instances", num(f64::from(stats.draw_instances))),
        (
            "sim_ms_label",
            text("lavapipe timestamp of the last compute step, or 0 before a frame. Not a desktop-GPU score. sort_ms and overdraw_px stay 0."),
        ),
    ])
}

pub(super) fn fog_stats_value(scene: &Scene, renderer: &Renderer) -> Value {
    let probe = renderer.fog_frame_probe(&scene.fog, scene.lighting.preset);
    let bytes = u32::try_from(probe.vram_bytes).unwrap_or(u32::MAX);
    obj(vec![
        ("dispatches", num(f64::from(probe.dispatches))),
        ("samples_used", num(f64::from(probe.samples_used))),
        ("samples_capped", num(f64::from(probe.samples_capped))),
        ("grid_width", num(f64::from(probe.grid_width))),
        ("grid_height", num(f64::from(probe.grid_height))),
        ("grid_slices", num(f64::from(probe.grid_slices))),
        ("dispatched_width", num(f64::from(probe.dispatched_width))),
        ("dispatched_height", num(f64::from(probe.dispatched_height))),
        (
            "dispatched_slices",
            num(f64::from(probe.dispatched_slices)),
        ),
        ("history_accepts", num(f64::from(probe.history_accepts))),
        ("history_rejects", num(f64::from(probe.history_rejects))),
        ("vram_bytes", num(f64::from(bytes))),
        ("pass_ms", num(probe.pass_ms)),
        (
            "pass_ms_label",
            text("last frame lavapipe timestamp when fog dispatched; 0 before that frame. Not graded against an RTX 4070 ceiling. History stays off."),
        ),
        ("view", text(scene.fog.inspect.name())),
        ("view_line", text(scene.fog.inspect_line())),
        ("history_weight", num(0.0)),
    ])
}

pub(super) fn fps_counter_value(settings: &FpsCounterSettings) -> Value {
    obj(vec![
        ("text", text(settings.to_text())),
        ("enabled", Value::Bool(settings.enabled)),
        ("rate_hz", num(settings.rate_hz as f64)),
    ])
}

pub(super) fn menu_value(settings: &MenuSettings) -> Value {
    obj(vec![
        ("text", text(settings.to_text())),
        ("visible", Value::Bool(settings.visible)),
        ("tab", text(settings.tab.clone())),
        (
            "collapsed",
            list(settings.collapsed.iter().cloned().map(text).collect()),
        ),
        ("wheel", text(settings.wheel.as_str())),
        ("keys", text(settings.keys.as_str())),
        ("place", text(if settings.docked { "docked" } else { "floating" })),
    ])
}

pub(super) fn apply_menu_update(settings: &mut MenuSettings, args: &Value) -> Result<(), String> {
    let Value::Object(pairs) = args else {
        return Err("menu settings are an object".into());
    };
    if let Some(body) = args.get("text").and_then(|v| v.as_str()) {
        for line in body.split(|c| c == '\n' || c == ';') {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("menu line needs key=value, got {line}"));
            };
            settings.set_key(key, value)?;
        }
    }
    for (key, value) in pairs {
        if key == "text" {
            continue;
        }
        settings.set_key(key, &menu_value_text(value)?)?;
    }
    Ok(())
}

pub(super) fn menu_value_text(value: &Value) -> Result<String, String> {
    if let Some(text) = value.as_str() {
        return Ok(text.to_string());
    }
    if let Some(on) = value.as_bool() {
        return Ok(if on { "shown".into() } else { "hidden".into() });
    }
    if let Some(items) = value.as_array() {
        let parts = items
            .iter()
            .map(menu_value_text)
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(parts.join(","));
    }
    if let Some(n) = value.as_f64() {
        if n.fract() == 0.0 && n.abs() < 1.0e15 {
            // An integral value prints without a fraction; `+ 0.0` turns -0 into 0.
            return Ok(format!("{:.0}", n + 0.0));
        }
        return Ok(format!("{n:?}"));
    }
    Err("a menu value is a string, number, bool, or list".into())
}

/// `set_animation_settings`: `text` (key=value lines) and then each other key, through `set_key`.
pub(super) fn apply_animation_update(settings: &mut genos_scene::AnimationSettings, args: &Value) -> Result<(), String> {
    let Value::Object(pairs) = args else {
        return Err("animation settings are an object".into());
    };
    let mut next = *settings;
    if let Some(body) = args.get("text").and_then(|v| v.as_str()) {
        for line in body.split(|c| c == '\n' || c == ';').map(str::trim).filter(|l| !l.is_empty()) {
            let (key, value) = line.split_once('=').ok_or_else(|| format!("animation line needs key=value, got {line}"))?;
            next.set_key(key, value)?;
        }
    }
    for (key, value) in pairs.iter().filter(|(k, _)| k != "text") {
        let value = match value {
            Value::Bool(on) => if *on { "on".to_owned() } else { "off".to_owned() },
            Value::String(s) => s.clone(),
            other => other.as_f64().map(|n| n.to_string()).ok_or_else(|| format!("{key}: a number, a string or true/false"))?,
        };
        next.set_key(key, &value)?;
    }
    *settings = next;
    Ok(())
}

pub(super) fn apply_fps_update(settings: &mut FpsCounterSettings, args: &Value) -> Result<(), String> {
    let Value::Object(pairs) = args else {
        return Err("fps counter settings are an object".into());
    };
    if let Some(body) = args.get("text").and_then(|v| v.as_str()) {
        for line in body.split(|c| c == '\n' || c == ';') {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("fps counter line needs key=value, got {line}"));
            };
            settings.set_key(key, value)?;
        }
    }
    for (key, value) in pairs {
        if key == "text" {
            continue;
        }
        settings.set_key(key, &fps_value_text(value)?)?;
    }
    Ok(())
}

pub(super) fn fps_value_text(value: &Value) -> Result<String, String> {
    if let Some(text) = value.as_str() {
        return Ok(text.to_string());
    }
    if let Some(on) = value.as_bool() {
        return Ok(if on { "on".into() } else { "off".into() });
    }
    if let Some(n) = value.as_f64() {
        if n.fract() == 0.0 && n.abs() < 1.0e15 {
            // An integral value prints without a fraction; `+ 0.0` turns -0 into 0.
            return Ok(format!("{:.0}", n + 0.0));
        }
        return Ok(format!("{n:?}"));
    }
    Err("an fps counter value is a string, number, or bool".into())
}

pub(super) fn apply_debug_update(settings: &mut DebugSettings, args: &Value) -> Result<(), String> {
    let Value::Object(pairs) = args else {
        return Err("debug settings are an object".into());
    };
    if let Some(text) = args.get("text").and_then(|v| v.as_str()) {
        for line in text.split(|c| c == '\n' || c == ';') {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("debug line needs key=value, got {line}"));
            };
            settings.set_key(key, value)?;
        }
    }
    for (key, value) in pairs {
        if key == "text" {
            continue;
        }
        let text = if let Some(text) = value.as_str() {
            text.to_string()
        } else if let Some(on) = value.as_bool() {
            if on {
                "1".into()
            } else {
                "0".into()
            }
        } else {
            return Err(format!("debug setting {key} is a string or a bool"));
        };
        settings.set_key(key, &text)?;
    }
    Ok(())
}

pub(super) fn apply_material_update(settings: &mut MaterialSettings, args: &Value) -> Result<(), String> {
    let Value::Object(pairs) = args else {
        return Err("material settings are an object".into());
    };
    if let Some(text) = args.get("text").and_then(|v| v.as_str()) {
        for line in text.split(|c| c == '\n' || c == ';') {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("material line needs key=value, got {line}"));
            };
            settings.set_key(key.trim(), value.trim())?;
        }
    }
    for (key, value) in pairs {
        if key == "text" {
            continue;
        }
        settings.set_key(key, &lighting_value_text(value)?)?;
    }
    Ok(())
}

pub(super) fn apply_lighting_update(settings: &mut LightingSettings, args: &Value) -> Result<(), String> {
    let Value::Object(pairs) = args else {
        return Err("lighting settings are an object".into());
    };
    if let Some(text) = args.get("text").and_then(|v| v.as_str()) {
        for line in text.split(|c| c == '\n' || c == ';') {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("lighting line needs key=value, got {line}"));
            };
            settings.set_key(key, value)?;
        }
    }
    for (key, value) in pairs {
        if key == "text" {
            continue;
        }
        settings.set_key(key, &lighting_value_text(value)?)?;
    }
    Ok(())
}

// The weapon optic settings (`docs/systems/scopes.md`): MCP get_scope_settings, set_scope_settings.

/// The scope settings and, while the eye looks through an optic, what the
/// renderer draws: the magnification, the camera's tangent, the reticle's
/// place and the lens push size (`docs/systems/scopes.md`).
pub(super) fn scope_value(settings: &genos_scene::ScopeSettings, view: Option<&genos_render::scope::ScopeView>) -> Value {
    let view_value = view.map_or(Value::Null, |v| {
        let r = v.reticle_at();
        obj(vec![
            ("kind", text(format!("{:?}", v.optic.kind))),
            ("magnification", num(f64::from(v.magnification()))),
            ("base_tan", num(f64::from(v.base_tan))),
            ("render_tan", num(f64::from(v.render_tan()))),
            ("lens_eye_m", list(v.pose.lens.iter().map(|c| num(f64::from(*c))).collect())),
            ("reticle_tan", list(r.iter().map(|c| num(f64::from(*c))).collect())),
            ("lens_push_bytes", num(f64::from(genos_render::scope::LENS_BYTES + genos_render::scope::PORTAL_BYTES))),
            ("render_targets", num(0.0)),
        ])
    });
    obj(vec![
        ("text", text(settings.to_text())),
        ("enabled", Value::Bool(settings.enabled)),
        ("quality", text(settings.quality.name())),
        ("view", view_value),
    ])
}

pub(super) fn apply_scope_update(settings: &mut genos_scene::ScopeSettings, args: &Value) -> Result<(), String> {
    let Value::Object(pairs) = args else {
        return Err("scope settings are an object".into());
    };
    if let Some(body) = args.get("text").and_then(|v| v.as_str()) {
        for line in body.split(['\n', ';']) {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                return Err(format!("scope line needs key=value, got {line}"));
            };
            settings.set_key(key.trim(), value)?;
        }
    }
    for (key, value) in pairs {
        if key == "text" {
            continue;
        }
        settings.set_key(key, &fps_value_text(value)?)?;
    }
    Ok(())
}


/// `get_scope_settings` (`args` unused) or `set_scope_settings` (a partial update).
pub(super) fn run(name: &str, settings: &mut genos_scene::ScopeSettings, renderer: &genos_render::Renderer, args: &Value) -> Result<Value, String> {
    if name == "set_scope_settings" {
        apply_scope_update(settings, args)?;
    }
    Ok(scope_value(settings, renderer.scope()))
}
