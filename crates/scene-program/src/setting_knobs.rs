//! Engine settings as debug-menu rows: the weapon optic (`docs/systems/scopes.md`)
//! and the reflection settings.

use genos_debug::Knob;

use crate::{
    ID_REFL_CREST_FOAM, ID_REFL_ENABLED, ID_REFL_MIRROR, ID_REFL_RAYS, ID_REFL_ROUGH, ID_REFL_SHORE,
    ID_REFL_VIEWS, ID_REFL_WATER, ID_REFL_WATER_REFLECTIONS,
};

/// Scope and heat rows for one scene.
pub(crate) fn scene(s: &genos_scene::Scene) -> Vec<Knob> {
    let mut knobs = knobs(&s.scope);
    knobs.extend(heat_knobs(&s.heat));
    knobs
}

fn heat_knobs(s: &genos_scene::HeatSettings) -> Vec<Knob> {
    vec![
        Knob::switch("heat_enabled", "Heat haze", s.enabled),
        Knob::number("heat_strength", "Heat strength", f64::from(s.strength), (0.0, 4.0), 0.1, "x"),
        Knob::switch("heat_debug", "Heat coverage", s.debug),
    ]
}

/// A heat knob as the text `HeatSettings::set_key` reads.
pub(crate) fn heat_text(key: &str, value: f64) -> String {
    match key {
        "enabled" | "debug" => (if value >= 0.5 { "on" } else { "off" }).to_owned(),
        _ => format!("{value}"),
    }
}

/// Scope and heat debug-menu writes. None when `name` is another knob.
pub(crate) fn set_scene_knob(
    scene: &mut genos_scene::Scene,
    name: &str,
    value: f64,
) -> Option<Result<(), String>> {
    if let Some(key) = name.strip_prefix("scope_") {
        return Some(scene.scope.set_key(key, &value_text(key, value)));
    }
    if let Some(key) = name.strip_prefix("heat_") {
        return Some(scene.heat.set_key(key, &heat_text(key, value)));
    }
    None
}

/// The weapon optic settings as debug-menu rows (`docs/systems/scopes.md`):
/// each calls `ScopeSettings::set_key` through `set_knob`.
pub(crate) fn knobs(s: &genos_scene::ScopeSettings) -> Vec<Knob> {
    vec![
        Knob::switch("scope_enabled", "Scope lens", s.enabled),
        Knob::choice("scope_quality", "Scope quality", usize::from(s.quality == genos_scene::ScopeQuality::High), &["low", "high"]),
        Knob::switch("scope_temporal", "Scope lens history", s.temporal),
        Knob::switch("scope_parallax", "Scope parallax", s.parallax),
        Knob::number("scope_distortion", "Scope distortion", f64::from(s.distortion), (0.0, 2.0), 0.1, "x"),
        Knob::number("scope_fringe", "Scope colour fringe", f64::from(s.fringe), (0.0, 2.0), 0.1, "x"),
        Knob::switch("scope_exit_pupil", "Scope shadow", s.exit_pupil),
        Knob::number("scope_reticle_brightness", "Reticle brightness", f64::from(s.reticle_brightness), (0.0, 1.0), 0.05, ""),
        Knob::number("scope_periphery", "Scope periphery", f64::from(s.periphery), (0.0, 1.0), 0.05, ""),
        Knob::number("scope_dirt", "Scope glass dirt", f64::from(s.dirt), (0.0, 1.0), 0.05, ""),
        Knob::number("scope_coating", "Scope coating", f64::from(s.coating), (0.0, 1.0), 0.05, ""),
    ]
}

/// A knob's number as the text `ScopeSettings::set_key` reads.
pub(crate) fn value_text(key: &str, value: f64) -> String {
    match key {
        "enabled" | "exit_pupil" | "temporal" | "parallax" => (if value >= 0.5 { "on" } else { "off" }).to_owned(),
        "quality" => (if value >= 0.5 { "high" } else { "low" }).to_owned(),
        _ => format!("{value}"),
    }
}

pub(crate) fn reflection_check_key(id: u32) -> Option<&'static str> {
    match id {
        ID_REFL_ENABLED => Some("enabled"),
        ID_REFL_WATER => Some("water"),
        ID_REFL_WATER_REFLECTIONS => Some("water_reflections"),
        ID_REFL_CREST_FOAM => Some("crest_foam"),
        _ => None,
    }
}

/// The reflection setting a debug-menu slider edits.
pub(crate) fn reflection_slider_key(id: u32) -> Option<&'static str> {
    match id {
        ID_REFL_ROUGH => Some("rough_cutoff"),
        ID_REFL_MIRROR => Some("mirror_cutoff"),
        ID_REFL_VIEWS => Some("mirror_views"),
        ID_REFL_RAYS => Some("rays"),
        ID_REFL_SHORE => Some("shore_cap"),
        _ => None,
    }
}
