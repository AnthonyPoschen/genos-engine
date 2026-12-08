//! The JSON replies the MCP commands and `genos-assets --json` share, and the
//! text lines the CLI prints.

use genos_json::{array, float, int, object, string, Value};

use crate::anim::ResolvedAction;
use crate::index::{Finding, Index, Link, MeshActions, Resolution, SlotEffect};

fn count(n: usize) -> Value {
    int(i64::try_from(n).unwrap_or(i64::MAX))
}

fn opt(text: Option<&str>) -> Value {
    text.map_or(Value::Null, string)
}

/// One followed reference.
#[must_use]
pub fn link(index: &Index, link: &Link) -> Value {
    let moved_from = match &link.resolution {
        Resolution::KeyMismatch { key_at } => key_at.clone(),
        Resolution::Ambiguous(at) => Some(at.join(", ")),
        Resolution::Same | Resolution::NoKey | Resolution::Moved | Resolution::Missing => None,
    };
    object([
        ("from", string(link.from.clone())),
        ("field", string(link.field.clone())),
        ("path", string(link.target.path.clone())),
        ("key", opt(link.target.key.as_ref().map(crate::Key::as_str))),
        ("resolved", opt(link.resolved.as_deref())),
        ("kind", opt(link.resolved.as_deref().and_then(|p| index.kind(p)).map(crate::Kind::name))),
        ("resolution", string(link.resolution.code())),
        ("also", opt(moved_from.as_deref())),
        ("weak", Value::Bool(link.weak)),
        ("depth", count(link.depth)),
    ])
}

/// The links a walk found.
#[must_use]
pub fn links(index: &Index, path: &str, direction: &str, found: &[Link]) -> Value {
    object([
        ("asset", string(path)),
        ("kind", opt(index.kind(path).map(crate::Kind::name))),
        ("key", opt(index.key(path).map(crate::Key::as_str))),
        ("direction", string(direction)),
        ("count", count(found.len())),
        ("links", array(found.iter().map(|l| link(index, l)).collect())),
        ("slot_effects", array(index.slot_effects(path).iter().map(slot_effect).collect())),
    ])
}

/// One option's hides and shapes.
#[must_use]
pub fn slot_effect(e: &SlotEffect) -> Value {
    object([
        ("slot", string(e.slot.clone())),
        ("option", string(e.option.clone())),
        ("hides", array(e.hides.iter().cloned().map(string).collect())),
        ("shapes", Value::Object(e.shapes.iter().map(|(s, w)| (s.clone(), float(*w))).collect())),
    ])
}

/// One line per option: `slots[slot].options[option] hides a, b; shapes ear_tuck 1`.
#[must_use]
pub fn slot_effect_line(e: &SlotEffect) -> String {
    let mut parts = Vec::new();
    if !e.hides.is_empty() {
        parts.push(format!("hides {}", e.hides.join(", ")));
    }
    if !e.shapes.is_empty() {
        parts.push(format!("shapes {}", e.shapes.iter().map(|(s, w)| format!("{s} {w}")).collect::<Vec<_>>().join(", ")));
    }
    format!("slots[{}].options[{}] {}", e.slot, e.option, parts.join("; "))
}

/// One finding.
#[must_use]
pub fn finding(f: &Finding) -> Value {
    object([
        ("code", string(f.code)),
        ("severity", string(f.severity.name())),
        ("asset", string(f.asset.clone())),
        ("field", opt(f.field.as_deref())),
        ("message", string(f.message.clone())),
    ])
}

/// The findings, with counts per severity.
#[must_use]
pub fn findings(found: &[Finding]) -> Value {
    let of = |s: crate::Severity| count(found.iter().filter(|f| f.severity == s).count());
    object([
        ("errors", of(crate::Severity::Error)),
        ("warnings", of(crate::Severity::Warning)),
        ("notes", of(crate::Severity::Note)),
        ("findings", array(found.iter().map(finding).collect())),
    ])
}

fn action(a: &ResolvedAction) -> Value {
    let variants = a
        .variants
        .iter()
        .map(|v| {
            let clip = match &v.variant.clip {
                crate::anim::ClipSource::Local(name) => object([("clip", string(name.clone())), ("from", Value::Null)]),
                crate::anim::ClipSource::External { from, clip } => object([("clip", string(clip.clone())), ("from", from.to_json())]),
            };
            object([
                ("name", string(v.variant.name.clone())),
                ("source", string(v.source.label())),
                ("weight", float(v.variant.weight)),
                ("tags", array(v.variant.tags.iter().cloned().map(string).collect())),
                ("clip", clip),
            ])
        })
        .collect();
    object([
        ("name", string(a.name.clone())),
        ("variants", array(variants)),
        ("replaced", array(a.replaced.iter().map(|s| string(s.label())).collect())),
    ])
}

/// A mesh's resolved actions and the option active in each slot.
#[must_use]
pub fn actions(path: &str, resolved: &MeshActions) -> Value {
    object([
        ("asset", string(path)),
        ("slots", array(resolved.active.iter().map(|(slot, option)| object([("slot", string(slot.clone())), ("option", opt(option.as_deref()))])).collect())),
        ("actions", array(resolved.actions.iter().map(action).collect())),
    ])
}

/// One line per link: `depth field -> target (resolution)`.
#[must_use]
pub fn link_line(link: &Link, used_by: bool) -> String {
    let indent = "  ".repeat(link.depth.saturating_sub(1));
    let other = if used_by { link.from.clone() } else { link.resolved.clone().unwrap_or_else(|| link.target.path.clone()) };
    let state = match &link.resolution {
        Resolution::Same => String::new(),
        Resolution::Moved => format!(" (moved from {})", link.target.path),
        Resolution::NoKey | Resolution::KeyMismatch { .. } | Resolution::Ambiguous(_) | Resolution::Missing => format!(" ({})", link.resolution.code()),
    };
    let weak = if link.weak { " weak" } else { "" };
    if used_by {
        format!("{indent}{other} [{}]{weak}{state}", link.field)
    } else {
        format!("{indent}[{}] {other}{weak}{state}", link.field)
    }
}

/// One line per finding: `severity code asset field: message`.
#[must_use]
pub fn finding_line(f: &Finding) -> String {
    let field = f.field.as_deref().map_or_else(String::new, |x| format!(" [{x}]"));
    format!("{} {} {}{field}: {}", f.severity.name(), f.code, f.asset, f.message)
}
