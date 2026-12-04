//! The asset list over MCP: `editor_asset_list`, `editor_asset_thumbnail` and
//! `editor_asset_panel` (the window's state, so an agent can drive what a
//! person clicks).
//!
//! The list is every asset of the project (models, textures, materials, mesh
//! workspaces, source assets, scenes, sounds, scripts), by type, with a filter
//! for what a scene uses. It is read from disk on each call, so an asset an
//! agent has just written is in it. The record is `docs/systems/asset-browser.md`.

use genos_assets::{Kind, Library, Query};
use genos_mcp::json::{self, Value};

const LIST_ARGS: [&str; 5] = ["kind", "query", "scene", "offset", "limit"];
const THUMB_ARGS: [&str; 2] = ["path", "edge"];
const PANEL_ARGS: [&str; 5] = ["open", "kind", "search", "used_in_scene", "choose"];
const DEFAULT_LIMIT: usize = 100;
const MAX_LIMIT: usize = 1000;
const DEFAULT_EDGE: u32 = 64;
const MAX_EDGE: u32 = 256;

fn only(tool: &str, args: &Value, known: &[&str]) -> Result<(), String> {
    if let Value::Object(pairs) = args {
        if let Some((key, _)) = pairs.iter().find(|(key, _)| !known.contains(&key.as_str())) {
            return Err(format!("{tool} has no field {key}; it takes {}", known.join(", ")));
        }
    }
    Ok(())
}

fn text(args: &Value, key: &str) -> Result<Option<String>, String> {
    match args.get(key) {
        None => Ok(None),
        Some(value) => value.as_str().map(|s| Some(s.to_owned())).ok_or_else(|| format!("{key} is text")),
    }
}

fn count(args: &Value, key: &str) -> Result<Option<usize>, String> {
    match args.get(key) {
        None => Ok(None),
        Some(value) => value.as_u64().and_then(|n| usize::try_from(n).ok()).map(Some).ok_or_else(|| format!("{key} is a whole number")),
    }
}

fn number(n: usize) -> Value {
    json::int(i64::try_from(n).unwrap_or(i64::MAX))
}

/// Run an asset tool, or `None` when `tool` is not one. `current` is the open scene's name.
pub fn run(tool: &str, args: &Value, current: &str) -> Option<Result<Value, String>> {
    let root = genos_scene_lib::repo_root();
    match tool {
        "editor_asset_list" => Some(list(&Library::scan(&root), args, current)),
        "editor_asset_thumbnail" => Some(thumbnail(&Library::scan(&root), args)),
        "editor_asset_panel" => Some(panel(args)),
        _ => None,
    }
}

fn list(library: &Library, args: &Value, current: &str) -> Result<Value, String> {
    only("editor_asset_list", args, &LIST_ARGS)?;
    let kind = text(args, "kind")?.map(|name| Kind::parse(&name)).transpose()?;
    let scene = text(args, "scene")?.map(|name| if name == "current" { current.to_owned() } else { name });
    let only_used = scene.as_deref().map(|name| library.used_in(name)).transpose()?;
    let limit = count(args, "limit")?.unwrap_or(DEFAULT_LIMIT).min(MAX_LIMIT);
    let page = library.list(&Query { kind, text: text(args, "query")?, only: only_used.clone(), offset: count(args, "offset")?.unwrap_or(0), limit: Some(limit) });
    let counts = library.counts().into_iter().map(|(kind, n)| (kind.name().to_owned(), number(n))).collect();
    let assets = page
        .items
        .iter()
        .map(|asset| {
            json::object([
                ("path", json::string(asset.path.clone())),
                ("kind", json::string(asset.kind.name())),
                ("bytes", json::int(i64::try_from(asset.bytes).unwrap_or(i64::MAX))),
            ])
        })
        .collect();
    Ok(json::object([
        ("total", number(page.total)),
        ("returned", number(page.items.len())),
        ("scene", scene.map_or(Value::Null, json::string)),
        ("counts", Value::Object(counts)),
        ("assets", json::array(assets)),
    ]))
}

/// What a mesh asset's references can be checked against: the project's
/// mesh workspaces, materials and textures by path, with the open native
/// documents added as meshes. Animation clips live inside source assets and
/// models and are not listed, so a check leaves them as not checked.
pub fn known_lists(library: &Library, open_meshes: &[String]) -> Value {
    let paths = |kind: Kind| library.assets().iter().filter(move |asset| asset.kind == kind).map(|asset| json::string(asset.path.clone()));
    let meshes: Vec<Value> = open_meshes.iter().cloned().map(json::string).chain(paths(Kind::Mesh)).collect();
    Value::Object(vec![
        ("meshes".to_owned(), json::array(meshes)),
        ("materials".to_owned(), json::array(paths(Kind::Material).collect())),
        ("textures".to_owned(), json::array(paths(Kind::Texture).collect())),
    ])
}

fn panel(args: &Value) -> Result<Value, String> {
    only("editor_asset_panel", args, &PANEL_ARGS)?;
    let flag = |key: &str| match args.get(key) {
        None => Ok(None),
        Some(value) => value.as_bool().map(Some).ok_or_else(|| format!("{key} is true or false")),
    };
    let kind = match text(args, "kind")? {
        None => None,
        Some(name) if name == "all" => Some(crate::asset_panel::Pick::All),
        Some(name) => Some(crate::asset_panel::Pick::Only(Kind::parse(&name)?)),
    };
    let search = text(args, "search")?;
    let choose = text(args, "choose")?;
    Ok(crate::asset_panel::ask(&crate::asset_panel::Ask {
        open: flag("open")?,
        kind,
        search: search.as_deref(),
        used_in_scene: flag("used_in_scene")?,
        choose: choose.as_deref(),
    }))
}

fn thumbnail(library: &Library, args: &Value) -> Result<Value, String> {
    only("editor_asset_thumbnail", args, &THUMB_ARGS)?;
    let path = text(args, "path")?.ok_or("editor_asset_thumbnail needs path: an asset path from editor_asset_list")?;
    let edge = count(args, "edge")?.map_or(DEFAULT_EDGE, |n| u32::try_from(n).unwrap_or(MAX_EDGE)).clamp(1, MAX_EDGE);
    let thumb = library.thumbnail(&path, edge)?;
    let dir = genos_mcp::discovery_dir().join("asset-thumbs");
    std::fs::create_dir_all(&dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    let file = dir.join(format!("{}-{edge}.png", path.replace('/', "__")));
    std::fs::write(&file, genos_debug::png::encode_rgb(thumb.width, thumb.height, &thumb.rgb)).map_err(|err| format!("{}: {err}", file.display()))?;
    Ok(json::object([
        ("asset", json::string(path)),
        ("file", json::string(file.display().to_string())),
        ("width", json::int(i64::from(thumb.width))),
        ("height", json::int(i64::from(thumb.height))),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(tool: &str, args: &str) -> Result<Value, String> {
        run(tool, &json::parse(args)?, "mesh").expect("an asset tool")
    }

    #[test]
    fn the_list_filters_by_kind_and_by_a_scene_and_refuses_a_typo() {
        let all = call("editor_asset_list", r#"{"limit":3}"#).expect("list");
        assert_eq!(all.get("returned").and_then(Value::as_u64), Some(3));
        assert!(all.get("total").and_then(Value::as_u64) > Some(3));
        let scenes = call("editor_asset_list", r#"{"kind":"scene"}"#).expect("scenes");
        let listed = scenes.get("assets").and_then(Value::as_array).expect("assets");
        assert!(listed.iter().all(|a| a.get("kind").and_then(Value::as_str) == Some("scene")));
        let used = call("editor_asset_list", r#"{"scene":"sponza"}"#).expect("used");
        assert_eq!(used.get("scene").and_then(Value::as_str), Some("sponza"));
        let paths: Vec<&str> = used.get("assets").and_then(Value::as_array).expect("assets").iter().filter_map(|a| a.get("path").and_then(Value::as_str)).collect();
        assert!(paths.contains(&"assets/built/sponza/sponza.gltf"), "{paths:?}");
        assert!(call("editor_asset_list", r#"{"kind":"texturee"}"#).expect_err("kind").contains("the kinds are"));
        assert!(call("editor_asset_list", r#"{"sceen":"x"}"#).expect_err("field").contains("no field sceen"));
        assert!(call("editor_asset_list", r#"{"scene":"nowhere"}"#).expect_err("scene").contains("no scene named nowhere"));
        let current = call("editor_asset_list", r#"{"scene":"current"}"#).expect("current");
        assert_eq!(current.get("scene").and_then(Value::as_str), Some("mesh"));
    }

    #[test]
    fn the_thumbnail_needs_a_texture_and_names_the_refusal() {
        let refused = call("editor_asset_thumbnail", r#"{"path":"assets/built/sponza/sponza.gltf"}"#).expect_err("model");
        assert!(refused.contains("needs a png or jpg texture"), "{refused}");
        assert!(call("editor_asset_thumbnail", "{}").expect_err("path").contains("needs path"));
        assert!(run("mesh_view", &json::object([]), "mesh").is_none());
    }
}
