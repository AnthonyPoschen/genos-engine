use genos_debug::commands;
use genos_mcp::json::{self, array, object, string, Value};
use genos_scene_program::ProjectMeshes;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

const TOOLS: &[(&str, &str, &str)] = &[
    ("mesh.docs", "mesh_docs", "List private mesh documents and revisions in this checkout."),
    ("mesh.doc_open", "mesh_doc_open", "Open a private mesh. Use native: {} for empty, native.primitive for a shape, native.import for a .gmesh or workbench project, or asset: {} for a bundle. For native JSON use load after opening. Save before closing or disconnecting."),
    ("mesh.doc_command", "mesh_doc_command", "Edit or inspect a named mesh. Send one command or a batch of up to 1024. Pass expect_revision from the mesh. Start with describe, then select and edit. Use render_view with png to inspect, save with path <name>.gmesh or <name>.json to persist native edits. For bundles use read to get JSON. Use mesh.native_help to find commands. File paths are relative to the selected checkout."),
    ("mesh.doc_journal", "mesh_doc_journal", "Read recorded edits, arguments, authors, replies and revisions for a mesh."),
    ("mesh.doc_undo", "mesh_doc_undo", "Undo a mesh batch or pass redo:true to restore it. Use steps for multiple edits. Save again to update the file."),
    ("mesh.doc_close", "mesh_doc_close", "Discard this private mesh and its journal. Save kept changes first."),
    ("mesh.native_help", "native_help", "Start here for mesh editing. Omit query to list every native command by task and see examples. Search by name or keyword, e.g. bevel, rig, UV, sculpt, render_view. Run commands via mesh.doc_command."),
];

pub(super) fn resolve(name: &str) -> Option<&'static str> {
    TOOLS.iter().find(|t| t.0 == name).map(|t| t.1)
}

pub(super) fn catalog() -> impl Iterator<Item = Value> {
    TOOLS.iter().map(|&(name, tool, description)| {
        let mut schema = commands::tool_schema(tool).unwrap_or_else(|| {
            object([
                ("type", string("object")),
                (
                    "properties",
                    object([("query", object([("type", string("string"))]))]),
                ),
                ("additionalProperties", json::bool(false)),
            ])
        });
        if let Value::Object(fields) = &mut schema {
            fields.retain(|(k, _)| k != "required");
            if let Some((_, Value::Object(props))) =
                fields.iter_mut().find(|(k, _)| k == "properties")
            {
                props.retain(|(k, _)| !matches!(k.as_str(), "workspace" | "timeout_s"));
                props.push(("selection_id".into(), object([("type", string("string"))])));
                if let Some((_, Value::Object(command))) =
                    props.iter_mut().find(|(k, _)| k == "command")
                {
                    command.retain(|(k, _)| k != "description");
                }
                let required = props
                    .iter()
                    .filter(|(k, _)| matches!(k.as_str(), "selection_id" | "name" | "command"))
                    .map(|(k, _)| string(k))
                    .collect();
                fields.push(("required".into(), array(required)));
            }
        }
        object([
            ("name", string(name)),
            ("description", string(description)),
            ("inputSchema", schema),
        ])
    })
}

fn help(args: &Value) -> Result<Value, String> {
    let query = args
        .get("query")
        .map(|q| q.as_str().ok_or("query must be text"))
        .transpose()?
        .unwrap_or("")
        .to_lowercase();
    let query = query.trim();
    let mut groups = std::collections::BTreeMap::<&str, Vec<Value>>::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut section = "";
    let mut matches = Vec::new();
    let guide = include_str!("../../../../skills/mesh-editing/TOOLS.md");
    for line in guide
        .lines()
        .skip_while(|line| !line.starts_with("### Native document I/O"))
    {
        if line.starts_with("## Cross-check") {
            break;
        }
        if line.starts_with("##") {
            section = line.trim_start_matches('#').trim();
            continue;
        }
        if !line.starts_with("- **") {
            continue;
        }
        let heading = line.split(" — ").next().unwrap_or_default();
        let relevant = query.is_empty()
            || section.to_lowercase().contains(query)
            || line.to_lowercase().contains(query);
        if !relevant {
            continue;
        }
        let mut exact = false;
        let mut named = false;
        for name in heading
            .split("**`")
            .skip(1)
            .filter_map(|v| v.split_once("`**").map(|(name, _)| name))
        {
            if name.contains(' ') || name.contains('`') {
                continue;
            }
            exact |= name == query;
            named |= name.contains(query);
            if seen.insert(name) {
                groups.entry(section).or_default().push(string(name));
            }
        }
        if !query.is_empty() {
            matches.push(((!exact, !named), line));
        }
    }
    matches.sort_by_key(|(secondary, _)| *secondary);
    let mut result = vec![
        (
            "count".into(),
            json::int(i64::try_from(seen.len()).map_err(|e| e.to_string())?),
        ),
        (
            "groups".into(),
            Value::Object(
                groups
                    .into_iter()
                    .map(|(name, items)| (name.to_owned(), array(items)))
                    .collect(),
            ),
        ),
    ];
    if query.is_empty() {
        result.push(("workflow".into(),string("Pass selection_id on each call. Use mesh.doc_open with name and native: {}. Send the example batch as command to mesh.doc_command with name and expect_revision from open. Inspect the PNG, then mesh.doc_undo or save in a separate command.")));
        result.push(("example".into(),json::parse(r#"[{"command":"add_primitive","primitive":{"kind":"cuboid","size":[2,1,1]}},{"command":"select","by":"all"},{"command":"select_move","delta":[0,0.1,0]},{"command":"describe"},{"command":"render_view","png":"mesh-review.png","size":384,"yaw":35,"pitch":20}]"#)?));
    } else {
        result.push((
            "matches".into(),
            array(
                matches
                    .iter()
                    .take(12)
                    .map(|(_, line)| string(*line))
                    .collect(),
            ),
        ));
        result.push(("more".into(), json::bool(matches.len() > 12)));
    }
    Ok(Value::Object(result))
}

#[derive(Default)]
pub(super) struct Sessions(HashMap<PathBuf, ProjectMeshes>);

impl Sessions {
    pub(super) fn call(&mut self, root: &Path, tool: &str, args: &Value) -> Result<Value, String> {
        if tool == "native_help" {
            return help(args);
        }
        if args.get("timeout_s").is_some() {
            return Err("project mesh commands run synchronously".into());
        }
        validate_paths(root, args)?;
        let previous = std::env::current_dir().map_err(|e| e.to_string())?;
        std::env::set_current_dir(root).map_err(|e| e.to_string())?;
        let reply = self
            .0
            .entry(root.to_owned())
            .or_default()
            .execute(root, tool, args);
        if let Err(error) = std::env::set_current_dir(previous) {
            eprintln!("could not restore bridge working directory: {error}");
        }
        reply
    }
}

fn validate_paths(root: &Path, value: &Value) -> Result<(), String> {
    match value {
        Value::Array(items) => {
            for item in items {
                validate_paths(root, item)?;
            }
        }
        Value::Object(fields) => {
            let build = matches!(
                value.get("command").and_then(Value::as_str),
                Some("build_game_mesh" | "bake_maps")
            );
            if build && value.get("out_dir").is_none() {
                check_path(root, "genos-debug/bake")?;
                check_path(root, "genos-debug/mesh-build")?;
            }
            for (key, item) in fields {
                if let Value::String(text) = item {
                    if matches!(
                        key.as_str(),
                        "path"
                            | "import"
                            | "save"
                            | "png"
                            | "out_dir"
                            | "source_dir"
                            | "materials"
                            | "cage"
                            | "skeleton"
                            | "target_path"
                            | "high_path"
                    ) || key.ends_with("_png")
                    {
                        check_path(root, text)?;
                        if key == "path" {
                            check_path(root, &format!("{text}.history.json"))?;
                            check_path(root, &format!("{text}.part"))?;
                        }
                    }
                    if matches!(key.as_str(), "prefix" | "name")
                        && build
                        && (text.contains('/') || matches!(text.as_str(), "." | ".." | ".git"))
                    {
                        return Err("use a file name without directories".into());
                    }
                } else {
                    validate_paths(root, item)?;
                }
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => (),
    }
    Ok(())
}

fn check_path(root: &Path, text: &str) -> Result<(), String> {
    let mut path = root.to_owned();
    for part in Path::new(text).components() {
        match part {
            Component::CurDir => continue,
            Component::Normal(name) if name != ".git" => path.push(name),
            Component::Prefix(_)
            | Component::RootDir
            | Component::ParentDir
            | Component::Normal(_) => {
                return Err(format!(
                    "use a relative mesh path inside the selected checkout: {text}"
                ))
            }
        }
        if path.is_symlink() {
            return Err(format!("mesh path crosses a symbolic link: {text}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{help, json, object, string, ProjectMeshes, Value};

    #[test]
    fn indexed_commands_reach_the_native_dispatcher() -> Result<(), String> {
        let index = help(&object([]))?;
        let Some(Value::Object(groups)) = index.get("groups") else {
            return Err("missing mesh index".into());
        };
        let root = std::path::Path::new(".");
        let mut meshes = ProjectMeshes::default();
        meshes.execute(
            root,
            "mesh_doc_open",
            &object([("name", string("test")), ("native", object([]))]),
        )?;
        let mut names = std::collections::BTreeSet::new();
        for (_, group) in groups {
            for name in group.as_array().ok_or("missing names")? {
                let command = object([("command", name.clone()), ("invalid_field", Value::Null)]);
                let args = object([("name", string("test")), ("command", command)]);
                if let Err(error) = meshes.execute(root, "mesh_doc_command", &args) {
                    assert!(!error.contains("not a native command"), "{error}");
                }
                names.insert(name.as_str().ok_or("invalid command")?);
            }
        }
        assert!(names.len() >= 180, "only {} commands", names.len());
        assert!(names.contains("select_bevel") && names.contains("build_game_mesh"));
        assert_eq!(
            index.get("count"),
            Some(&json::int(
                i64::try_from(names.len()).map_err(|e| e.to_string())?
            ))
        );
        Ok(())
    }
}
