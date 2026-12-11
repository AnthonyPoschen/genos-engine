//! MCP `get_scope_settings` and `set_scope_settings` (`docs/systems/scopes.md`).

use genos_mcp::json::Value;

use crate::value::{list, num, obj, text};

/// The scope settings and, while the eye looks through an optic, what the
/// renderer draws: the magnification, the camera's tangent, the reticle's
/// place and the lens push size (`docs/systems/scopes.md`).
pub(crate) fn scope_value(settings: &genos_scene::ScopeSettings, view: Option<&genos_render::scope::ScopeView>) -> Value {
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

pub(crate) fn apply_scope_update(settings: &mut genos_scene::ScopeSettings, args: &Value) -> Result<(), String> {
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
        settings.set_key(key, &crate::value::fps_value_text(value)?)?;
    }
    Ok(())
}


/// `get_scope_settings` (`args` unused) or `set_scope_settings` (a partial update).
pub(crate) fn run(name: &str, settings: &mut genos_scene::ScopeSettings, renderer: &genos_render::Renderer, args: &Value) -> Result<Value, String> {
    if name == "set_scope_settings" {
        apply_scope_update(settings, args)?;
    }
    Ok(scope_value(settings, renderer.scope()))
}
