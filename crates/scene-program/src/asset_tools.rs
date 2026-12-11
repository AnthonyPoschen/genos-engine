//! The asset list over MCP: `editor_asset_list`, `editor_asset_thumbnail` and
//! `editor_asset_panel` (the window's state, so an agent can drive what a
//! person clicks).
//!
//! The list is every asset of the project (models, textures, materials, mesh
//! workspaces, source assets, scenes, sounds, scripts), by type, with a filter
//! for what a scene uses. It is read from disk on each call, so an asset an
//! agent has just written is in it. The record is `docs/systems/asset-browser.md`.
//!
//! `editor_assets_catalogue`, `editor_assets_search` and `editor_assets_related`
//! are the logical assets of `docs/systems/asset-organization.md`: the same
//! catalogue as `genos-assets catalogue`, `search`, `related` and `fits`.

use genos_assets::catalogue::Filter;
use genos_assets::{report, Catalogue, Index, Kind, Library, Query, Severity};
use genos_mcp::json::{self, Value};

const SEARCH_ARGS: [&str; 7] = ["query", "role", "family", "mount", "slot", "offset", "limit"];
const RELATED_ARGS: [&str; 2] = ["target", "slot"];
const DEFAULT_SEARCH_LIMIT: usize = 20;

const LIST_ARGS: [&str; 5] = ["kind", "query", "scene", "offset", "limit"];
const THUMB_ARGS: [&str; 2] = ["path", "edge"];
const REFS_ARGS: [&str; 4] = ["path", "direction", "depth", "weak"];
const CHECK_ARGS: [&str; 2] = ["path", "notes"];
const ACTIONS_ARGS: [&str; 2] = ["path", "slots"];
const MAX_DEPTH: usize = 16;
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
        "editor_asset_refs" => Some(refs(&Index::build(&root), args)),
        "editor_asset_check" => Some(check(&Index::build(&root), args)),
        "editor_asset_actions" => Some(actions(&Index::build(&root), args)),
        "editor_assets_catalogue" => Some(only(tool, args, &[]).map(|()| Catalogue::build(&Index::build(&root)).summary_json())),
        "editor_assets_search" => Some(search(&Catalogue::build(&Index::build(&root)), args)),
        "editor_assets_related" => Some(related(&Index::build(&root), args)),
        "editor_anim_params" | "editor_anim_state" => Some(anim(tool, args)),
        "editor_anim_limits" => Some(limits(args)),
        "editor_anim_limit_edit" => Some(limit_edit(args)),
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

fn flag(args: &Value, key: &str) -> Result<bool, String> {
    match args.get(key) {
        None => Ok(false),
        Some(value) => value.as_bool().ok_or_else(|| format!("{key} is true or false")),
    }
}

fn refs(index: &Index, args: &Value) -> Result<Value, String> {
    only("editor_asset_refs", args, &REFS_ARGS)?;
    let path = text(args, "path")?.ok_or("editor_asset_refs needs path: an asset path from editor_asset_list")?;
    let depth = count(args, "depth")?.unwrap_or(1).clamp(1, MAX_DEPTH);
    let weak = flag(args, "weak")?;
    let direction = text(args, "direction")?.unwrap_or_else(|| "uses".to_owned());
    let found = match direction.as_str() {
        "uses" => index.uses(&path, depth, weak)?,
        "used_by" => index.used_by(&path, depth, weak)?,
        other => return Err(format!("direction is uses or used_by, not {other}")),
    };
    Ok(report::links(index, &path, &direction, &found))
}

fn check(index: &Index, args: &Value) -> Result<Value, String> {
    only("editor_asset_check", args, &CHECK_ARGS)?;
    let path = text(args, "path")?;
    let notes = flag(args, "notes")?;
    let found: Vec<_> = index.check(path.as_deref())?.into_iter().filter(|f| notes || f.severity != Severity::Note).collect();
    Ok(report::findings(&found))
}

/// `editor_assets_search`: ranked logical assets, with close words on a miss.
fn search(cat: &Catalogue, args: &Value) -> Result<Value, String> {
    only("editor_assets_search", args, &SEARCH_ARGS)?;
    let filter = Filter { role: text(args, "role")?, family: text(args, "family")?, mount: text(args, "mount")?, slot: text(args, "slot")? };
    let query = text(args, "query")?.unwrap_or_default();
    let hits = cat.search(&query, &filter);
    let limit = count(args, "limit")?.unwrap_or(DEFAULT_SEARCH_LIMIT).min(MAX_LIMIT);
    let results = hits.iter().skip(count(args, "offset")?.unwrap_or(0)).take(limit).map(|h| cat.brief_json(h.at)).collect();
    let suggestions = if hits.is_empty() { cat.suggest(&query) } else { Vec::new() };
    Ok(json::object([
        ("query", json::string(query)),
        ("total", number(hits.len())),
        ("results", json::array(results)),
        ("suggestions", json::array(suggestions.into_iter().map(json::string).collect())),
    ]))
}

/// `editor_assets_related`: one logical asset, its graph neighbours, its
/// family and its fits; with `slot`, every item judged against that slot.
fn related(index: &Index, args: &Value) -> Result<Value, String> {
    only("editor_assets_related", args, &RELATED_ARGS)?;
    let cat = Catalogue::build(index);
    let target = text(args, "target")?.ok_or("editor_assets_related needs target: a path, a key or a name from editor_assets_search")?;
    let at = cat.find(&target)?;
    let mut reply = cat.related_json(&cat.related(index, at));
    if let Some(slot) = text(args, "slot")? {
        let fits = cat.fits_slot(at, &slot)?;
        if let Value::Object(pairs) = &mut reply {
            pairs.retain(|(k, _)| k != "fits");
            pairs.push(("fits".to_owned(), json::array(fits.iter().map(|f| cat.fit_json(f)).collect())));
        }
    }
    Ok(reply)
}

fn actions(index: &Index, args: &Value) -> Result<Value, String> {
    only("editor_asset_actions", args, &ACTIONS_ARGS)?;
    let path = text(args, "path")?.ok_or("editor_asset_actions needs path: a saved mesh document")?;
    let mut slots = std::collections::BTreeMap::new();
    match args.get("slots") {
        None => {}
        Some(Value::Object(pairs)) => {
            for (slot, option) in pairs {
                slots.insert(slot.clone(), option.as_str().ok_or_else(|| format!("slots.{slot} names an option"))?.to_owned());
            }
        }
        Some(_) => return Err("slots is an object: slot name to option name".into()),
    }
    Ok(report::actions(&path, &index.actions(&path, &slots)?))
}

fn anim(tool: &str, args: &Value) -> Result<Value, String> {
    let known: &[&str] = if tool == "editor_anim_params" { &["document", "params", "ground"] } else { &["document"] };
    only(tool, args, known)?;
    let document = text(args, "document")?.ok_or_else(|| format!("{tool} needs document: an open mesh document"))?;
    let mut set = std::collections::BTreeMap::new();
    match args.get("params") {
        None => {}
        Some(Value::Object(pairs)) => {
            for (k, v) in pairs {
                let value = v.as_f64().map(genos_math::f32_from_f64).ok_or_else(|| format!("params.{k} is a number"))?;
                set.insert(k.clone(), value);
            }
        }
        Some(_) => return Err("params is an object: parameter name to number".into()),
    }
    if let Some(ground) = args.get("ground") {
        let kind = ground.get("kind").and_then(Value::as_str).ok_or("ground needs kind: flat, slope, step or stairs")?;
        let num = |k: &str, d: f64| ground.get(k).and_then(Value::as_f64).unwrap_or(d).clamp(-89.0, 89.0);
        let (a, b) = match kind {
            "slope" => (num("degrees", 15.0), 0.0),
            "step" => (num("height", 0.15), 0.0),
            "stairs" => (num("height", 0.17), num("run", 0.28)),
            _ => (0.0, 0.0),
        };
        crate::mesh_snapshot::anim_ground(&document, kind, genos_math::f32_from_f64(a), genos_math::f32_from_f64(b))?;
    }
    crate::mesh_snapshot::anim_params(&document, &set)
}

fn limits(args: &Value) -> Result<Value, String> {
    only("editor_anim_limits", args, &["document", "bones"])?;
    let document = text(args, "document")?.ok_or("editor_anim_limits needs document: an open mesh document")?;
    let bones = match args.get("bones") {
        None => None,
        Some(Value::String(one)) => Some(vec![one.clone()]),
        Some(Value::Array(list)) => Some(list.iter().map(|v| v.as_str().map(str::to_owned).ok_or("bones is a list of bone names, or all")).collect::<Result<_, _>>()?),
        Some(_) => return Err("bones is a list of bone names, or all".into()),
    };
    crate::limit_view::choose(&document, bones, crate::mesh_snapshot::animation_settings().limits)
}

fn range(args: &Value, key: &str) -> Result<Option<[f32; 2]>, String> {
    match args.get(key) {
        None => Ok(None),
        Some(Value::Array(pair)) => match pair.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>().as_deref() {
            Some([lo, hi]) => Ok(Some([genos_math::f32_from_f64(*lo), genos_math::f32_from_f64(*hi)])),
            _ => Err(format!("{key} is [least, most], degrees")),
        },
        Some(_) => Err(format!("{key} is [least, most], degrees")),
    }
}

fn limit_edit(args: &Value) -> Result<Value, String> {
    only("editor_anim_limit_edit", args, &["document", "skeleton", "bone", "shape", "roll", "flex", "side", "twist", "remove"])?;
    let bone = text(args, "bone")?.ok_or("editor_anim_limit_edit needs bone")?;
    let shape = text(args, "shape")?.map(|s| genos_assets::anim::LimitShape::parse(&s)).transpose()?;
    let roll = match args.get("roll") {
        None => None,
        Some(v) => Some(v.as_f64().map(genos_math::f32_from_f64).ok_or("roll is a number of degrees")?),
    };
    let remove = match args.get("remove") {
        None => false,
        Some(v) => v.as_bool().ok_or("remove is true or false")?,
    };
    let edit = crate::limit_view::Edit { shape, roll, flex: range(args, "flex")?, side: range(args, "side")?, twist: range(args, "twist")?, remove };
    crate::limit_view::edit(text(args, "document")?.as_deref(), text(args, "skeleton")?.as_deref(), &bone, &edit)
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
    fn the_reference_tools_walk_both_ways_check_and_resolve_actions() {
        let users = call("editor_asset_refs", r#"{"path":"assets/built/sponza/sponza.gltf","direction":"used_by"}"#).expect("used by");
        let from: Vec<&str> = users.get("links").and_then(Value::as_array).expect("links").iter().filter_map(|l| l.get("from").and_then(Value::as_str)).collect();
        assert!(from.contains(&"debug/scenes/sponza.scene"), "{from:?}");
        let model_refs = call("editor_asset_refs", r#"{"path":"assets/built/sponza/sponza.gltf"}"#).expect("uses");
        let links = model_refs.get("links").and_then(Value::as_array).expect("links");
        // A clone without the Git LFS bytes has a pointer where the glTF is, with no images to name.
        let pulled = std::fs::read_to_string(genos_scene_lib::repo_root().join("assets/built/sponza/sponza.gltf")).is_ok_and(|t| !t.starts_with("version https://git-lfs"));
        assert!(!pulled || links.iter().any(|l| l.get("field").and_then(Value::as_str) == Some("images[0].uri") && l.get("kind").and_then(Value::as_str) == Some("texture")), "a glTF names its images");
        assert!(call("editor_asset_refs", r#"{"path":"assets/nowhere.png"}"#).expect_err("unknown").contains("no asset assets/nowhere.png"));
        assert!(call("editor_asset_refs", r#"{"path":"assets/built/sponza/sponza.gltf","direction":"sideways"}"#).expect_err("direction").contains("uses or used_by"));
        let checked = call("editor_asset_check", "{}").expect("check");
        assert_eq!(checked.get("errors").and_then(Value::as_u64), Some(0), "the project has no reference errors: {checked:?}");
        // Without the Git LFS bytes the rifle document is a pointer, not a listed mesh.
        let rifle_pulled = std::fs::read_to_string(genos_scene_lib::repo_root().join("assets/test/meshes/test_rifle.json")).is_ok_and(|t| !t.starts_with("version https://git-lfs"));
        if rifle_pulled {
            let actions = call("editor_asset_actions", r#"{"path":"assets/test/meshes/test_rifle.json"}"#).expect("actions");
            assert!(actions.get("actions").and_then(Value::as_array).is_some());
        }
        assert!(call("editor_asset_actions", r#"{"path":"assets/built/sponza/sponza.gltf"}"#).expect_err("model").contains("actions belong to a mesh document"));
    }

    #[test]
    fn the_logical_asset_tools_describe_search_and_match_mounts() {
        let summary = call("editor_assets_catalogue", "{}").expect("catalogue");
        let roles = summary.get("roles").and_then(Value::as_array).expect("roles");
        let weapons = roles.iter().find(|r| r.get("role").and_then(Value::as_str) == Some("weapon")).expect("weapons");
        assert!(weapons.get("described").and_then(Value::as_u64) >= Some(1), "{weapons:?}");
        assert!(summary.get("mounts").and_then(Value::as_array).is_some_and(|m| m.iter().any(|s| s.get("mount").and_then(Value::as_str) == Some("picatinny"))));
        let found = call("editor_assets_search", r#"{"query":"scope","role":"attachment"}"#).expect("search");
        let first = found.get("results").and_then(Value::as_array).and_then(|r| r.first()).expect("a hit");
        assert_eq!(first.get("name").and_then(Value::as_str), Some("acog"), "{found:?}");
        let missed = call("editor_assets_search", r#"{"query":"scoep"}"#).expect("miss");
        assert_eq!(missed.get("total").and_then(Value::as_u64), Some(0));
        assert!(missed.get("suggestions").and_then(Value::as_array).is_some_and(|s| s.iter().any(|w| w.as_str() == Some("scope"))), "{missed:?}");
        let rail = call("editor_assets_related", r#"{"target":"m4","slot":"rail_top"}"#).expect("related");
        let fits = rail.get("fits").and_then(Value::as_array).expect("fits");
        let laser = fits.iter().find(|f| f.get("item").and_then(Value::as_str) == Some("laser_box")).expect("laser box judged");
        assert_eq!(laser.get("fits").and_then(Value::as_bool), Some(false), "{laser:?}");
        assert!(call("editor_assets_related", r#"{"target":"m4","slot":"barrel"}"#).expect_err("slot").contains("no described slot barrel"));
        assert!(call("editor_assets_search", r#"{"qeury":"x"}"#).expect_err("field").contains("no field qeury"));
    }

    #[test]
    fn the_thumbnail_needs_a_texture_and_names_the_refusal() {
        let refused = call("editor_asset_thumbnail", r#"{"path":"assets/built/sponza/sponza.gltf"}"#).expect_err("model");
        assert!(refused.contains("needs a png or jpg texture"), "{refused}");
        assert!(call("editor_asset_thumbnail", "{}").expect_err("path").contains("needs path"));
        assert!(run("mesh_view", &json::object([]), "mesh").is_none());
    }
}
