//! Several open mesh documents over MCP: `mesh_docs`, `mesh_doc_open`,
//! `mesh_doc_close`, `mesh_doc_journal`, `mesh_doc_command` and
//! `mesh_doc_undo`.
//!
//! A document is a mesh-workbench workspace an agent holds open under a name,
//! or a native mesh (`native` in `mesh_doc_open`, edited by `genos-meshkernel`),
//! with its own revision, journal and undo. A command goes to one named
//! document and never reaches another, whatever the viewer shows. The binary
//! supplies the documents (it links mesh-workbench, ADR 0042); this module is
//! the tool surface. The record is `docs/systems/mesh-workbench.md`.

use std::path::Path;

use genos_mcp::json::Value;

/// One recorded change to a document.
pub struct JournalEntry {
    pub author: String,
    pub commands: Vec<String>,
    pub before: u64,
    pub after: u64,
    /// Each command as sent, with its arguments (JSON text); empty for a
    /// kind that does not keep them.
    pub requests: Vec<String>,
    /// Each command's reply (JSON text, possibly cut).
    pub replies: Vec<String>,
}

/// The open documents the binary keeps.
pub trait MeshDocuments: Send {
    /// # Errors
    /// The name is empty or taken, the directory is open already, or it does not load.
    fn open(&mut self, name: &str, dir: &Path) -> Result<u64, String>;
    /// # Errors
    /// The document is not open.
    fn close(&mut self, name: &str) -> Result<(), String>;
    fn names(&self) -> Vec<String>;
    /// # Errors
    /// The document is not open.
    fn revision(&self, name: &str) -> Result<u64, String>;
    /// # Errors
    /// The document is not open.
    fn journal(&self, name: &str) -> Result<Vec<JournalEntry>, String>;
    /// # Errors
    /// The document is not open, the revision is stale, or the request is not a command.
    fn execute(&mut self, name: &str, author: &str, request: &Value, expect_revision: Option<u64>) -> Result<Value, String>;
    /// # Errors
    /// The document is not open.
    fn undo(&mut self, name: &str, author: &str) -> Result<Value, String>;
    /// Step `steps` edits back, or forward with `redo`.
    ///
    /// # Errors
    /// The document is not open, or this kind only undoes one edit at a time.
    fn step(&mut self, name: &str, author: &str, steps: usize, redo: bool) -> Result<Value, String> {
        if steps == 1 && !redo {
            return self.undo(name, author);
        }
        Err("these documents only undo one edit at a time".into())
    }
    /// The workspace directory of an open document, so a viewer can read its
    /// `project.json`. A program that cannot say gives `None`.
    fn directory(&self, _name: &str) -> Option<std::path::PathBuf> {
        None
    }
}

/// Makes the program's [`MeshDocuments`], once, on the first document tool.
pub type OpenMeshDocuments = fn() -> Box<dyn MeshDocuments>;

/// The tools themselves, in the programs that have a mesh viewer.
#[cfg(feature = "mesh")]
pub use tools::{revision, run, soup};

#[cfg(feature = "mesh")]
pub(crate) mod tools {
    use std::path::Path;
    use std::sync::Mutex;

    use genos_mcp::json::{self, Value};

    use genos_docstore::{Editable, Store};
    use genos_meshasset::{Documents as Assets, MeshAsset};
    use genos_meshkernel::document::{starting_mesh, Documents};

    use super::{JournalEntry, MeshDocuments, OpenMeshDocuments};

    pub(crate) static OPEN: Mutex<Option<Box<dyn MeshDocuments>>> = Mutex::new(None);
    pub(crate) static NATIVE: Mutex<Option<Documents>> = Mutex::new(None);
    pub(crate) static ASSETS: Mutex<Option<Assets>> = Mutex::new(None);

    const AUTHOR: &str = "agent";
    const OPEN_ARGS: [&str; 4] = ["name", "workspace", "native", "asset"];
    const NAME_ARGS: [&str; 1] = ["name"];
    const COMMAND_ARGS: [&str; 5] = ["name", "command", "author", "expect_revision", "timeout_s"];
    const UNDO_ARGS: [&str; 4] = ["name", "author", "steps", "redo"];

    /// The tools this module answers.
    pub const TOOLS: [&str; 6] = ["mesh_docs", "mesh_doc_open", "mesh_doc_close", "mesh_doc_journal", "mesh_doc_command", "mesh_doc_undo"];

    /// `steps` (default 1) and `redo` (default false) from `mesh_doc_undo`.
    fn undo_steps(args: &Value) -> Result<(usize, bool), String> {
        let steps = match args.get("steps") {
            None => 1,
            Some(v) => v.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or("steps is a count of edits")?,
        };
        let redo = match args.get("redo") {
            None => false,
            Some(v) => v.as_bool().ok_or("redo is true or false")?,
        };
        Ok((steps, redo))
    }

    fn number(value: u64) -> Value {
        json::int(i64::try_from(value).unwrap_or(i64::MAX))
    }

    fn object<const N: usize>(pairs: [(&str, Value); N]) -> Value {
        json::object(pairs)
    }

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

    fn required(tool: &str, args: &Value, key: &str) -> Result<String, String> {
        text(args, key)?.ok_or_else(|| format!("{tool} needs {key}"))
    }

    /// Which store a call is for.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Workbench,
        Native,
        Asset,
    }

    /// The revision of the open native mesh or asset `name`, or `None` when
    /// neither holds it (a workbench workspace has no native mesh to draw).
    pub fn revision(name: &str) -> Option<u64> {
        let native = NATIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(store) = (*native).as_ref().filter(|store| store.holds(name)) {
            return store.revision(name).ok();
        }
        let assets = ASSETS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (*assets).as_ref().filter(|store| store.holds(name)).and_then(|store| store.revision(name).ok())
    }

    /// The triangles of the open document `name`: a native mesh's own, or an
    /// asset's parts, each part the native document it names. The normals are
    /// flat, one per triangle.
    pub fn soup(name: &str) -> Result<crate::placed::Soup, String> {
        let mut native = NATIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let native = native.get_or_insert_with(Documents::new);
        let mut assets = ASSETS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let assets = assets.get_or_insert_with(Assets::new);
        if native.holds(name) {
            let mut soup = crate::placed::Soup::new(native.revision(name)?);
            soup.add_mesh(native.value(name)?);
            return Ok(soup);
        }
        if assets.holds(name) {
            let mut soup = crate::placed::Soup::new(assets.revision(name)?);
            for part in &assets.value(name)?.parts {
                let mesh = native.holds(&part.mesh).then(|| native.value(&part.mesh)).transpose()?;
                let mesh = mesh.ok_or_else(|| format!("{name}'s part {} draws {}, which is not an open native mesh", part.name, part.mesh))?;
                soup.add_mesh(mesh);
            }
            if soup.positions.is_empty() {
                return Err(format!("{name} has no part with a face to draw"));
            }
            return Ok(soup);
        }
        Err(format!("{name} is not an open native mesh or mesh asset; mesh-workbench workspaces cannot be placed"))
    }

    /// Run a document tool, or `None` when `tool` is not one.
    pub fn run(opener: Option<OpenMeshDocuments>, tool: &str, args: &Value) -> Option<Result<Value, String>> {
        if !TOOLS.contains(&tool) {
            return None;
        }
        let mut native = NATIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let native = native.get_or_insert_with(Documents::new);
        let mut assets = ASSETS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let assets = assets.get_or_insert_with(Assets::new);
        run_in(native, assets, opener, tool, args, &genos_scene_lib::repo_root())
    }

    #[derive(Default)]
    pub struct ProjectMeshes {
        native: Documents,
        assets: Assets,
    }

    impl ProjectMeshes {
        /// # Errors
        /// The document, command or revision is invalid.
        pub fn execute(&mut self, root: &Path, tool: &str, args: &Value) -> Result<Value, String> {
            if tool == "mesh_doc_open" {
                if args.get("workspace").is_some() || (args.get("native").is_none() && args.get("asset").is_none()) {
                    return Err("open with native or asset; use the standalone editor for workbench workspaces".into());
                }
            } else if tool != "mesh_docs" {
                let name = required(tool, args, "name")?;
                if !self.native.holds(&name) && !self.assets.holds(&name) {
                    return Err(format!("{name} is not open here; check mesh.docs"));
                }
            }
            run_in(&mut self.native, &mut self.assets, None, tool, args, root).ok_or_else(|| format!("unknown mesh tool {tool}"))?
        }
    }

    fn run_in(native: &mut Documents, assets: &mut Assets, opener: Option<OpenMeshDocuments>, tool: &str, args: &Value, root: &Path) -> Option<Result<Value, String>> {
        if !TOOLS.contains(&tool) {
            return None;
        }
        let name = args.get("name").and_then(Value::as_str);
        let kind = match (tool, name) {
            ("mesh_doc_open", _) if args.get("native").is_some() => Kind::Native,
            ("mesh_doc_open", _) if args.get("asset").is_some() => Kind::Asset,
            ("mesh_doc_open" | "mesh_docs", _) => Kind::Workbench,
            (_, Some(name)) if native.holds(name) => Kind::Native,
            (_, Some(name)) if assets.holds(name) => Kind::Asset,
            _ => Kind::Workbench,
        };
        if tool == "mesh_doc_open" {
            let other = match kind {
                Kind::Native => assets.holds(name.unwrap_or_default()).then_some("mesh asset"),
                Kind::Asset => native.holds(name.unwrap_or_default()).then_some("native"),
                Kind::Workbench => native.holds(name.unwrap_or_default()).then_some("native").or_else(|| assets.holds(name.unwrap_or_default()).then_some("mesh asset")),
            };
            if let Some(other) = other {
                return Some(Err(format!("{} is open as a {other} document", name.unwrap_or_default())));
            }
        }
        match kind {
            Kind::Native if tool == "mesh_doc_command" => {
                if let Some(reply) = try_bake_with_high_doc(native, args) {
                    return Some(reply);
                }
                return Some(dispatch_store(native, "native", tool, args, starting_mesh));
            }
            Kind::Native => return Some(dispatch_store(native, "native", tool, args, starting_mesh)),
            Kind::Asset if tool == "mesh_doc_command" => {
                let args = with_known(args, &native.names(), root);
                return Some(dispatch_store(assets, "asset", tool, &args, |_| Ok(MeshAsset::default())));
            }
            Kind::Asset => return Some(dispatch_store(assets, "asset", tool, args, |_| Ok(MeshAsset::default()))),
            Kind::Workbench => {}
        }
        let workbench = opener.map(|opener| {
            let mut held = OPEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            dispatch(held.get_or_insert_with(opener).as_mut(), tool, args)
        });
        if tool == "mesh_docs" {
            return Some(list_all(workbench, native, assets));
        }
        Some(workbench.unwrap_or_else(|| Err(format!("{tool}: this program does not link mesh-workbench; use genos-mesh"))))
    }

    fn try_bake_with_high_doc(native: &Documents, args: &Value) -> Option<Result<Value, String>> {
        let command = args.get("command")?;
        if command.get("command").and_then(Value::as_str) != Some("bake_maps") {
            return None;
        }
        let high_doc = command.get("high_doc").and_then(Value::as_str)?;
        if !native.holds(high_doc) {
            return None;
        }
        Some((|| {
            only("mesh_doc_command", args, &COMMAND_ARGS)?;
            let name = required("mesh_doc_command", args, "name")?;
            let rev = native.revision(&name)?;
            if let Some(value) = args.get("expect_revision") {
                let want = value.as_u64().ok_or("expect_revision is a revision number")?;
                if want != rev {
                    return Err(format!("{name} is at revision {rev}, not {want}; read it again"));
                }
            }
            let reply = genos_meshkernel::document::bake_maps_in_store(native, &name, command)?;
            Ok(object([
                ("document", json::string(name)),
                ("revision", number(rev)),
                ("reply", reply),
            ]))
        })())
    }

    /// A `check` command with `known` set to a word is answered with lists.
    /// `"open"` lists the open native documents as the meshes that exist and
    /// nothing else. `"project"` adds the project's mesh workspaces, materials
    /// and textures by path, from the asset list. Whatever is not listed (all
    /// clips, and every kind under `"open"`) stays unlisted, so the check
    /// reports it as not checked.
    fn with_known(args: &Value, native: &[String], root: &Path) -> Value {
        let lists = |word: &str| match word {
            "open" => Some(Value::Object(vec![("meshes".to_owned(), Value::Array(native.iter().cloned().map(Value::String).collect()))])),
            "project" => Some(crate::asset_tools::known_lists(&genos_assets::Library::scan(root), native)),
            _ => None,
        };
        let fill = |command: &Value| -> Value {
            let Value::Object(pairs) = command else { return command.clone() };
            let is_check = pairs.iter().any(|(k, v)| k == "command" && v.as_str() == Some("check"));
            let word = pairs.iter().find(|(k, _)| k == "known").and_then(|(_, v)| v.as_str());
            let Some(known) = word.filter(|_| is_check).and_then(lists) else { return command.clone() };
            Value::Object(pairs.iter().map(|(k, v)| if k == "known" { (k.clone(), known.clone()) } else { (k.clone(), v.clone()) }).collect())
        };
        let Value::Object(pairs) = args else { return args.clone() };
        Value::Object(
            pairs
                .iter()
                .map(|(k, v)| match (k.as_str(), v) {
                    ("command", Value::Array(list)) => (k.clone(), Value::Array(list.iter().map(fill).collect())),
                    ("command", one) => (k.clone(), fill(one)),
                    _ => (k.clone(), v.clone()),
                })
                .collect(),
        )
    }

    /// Every open document: mesh-workbench workspaces, native meshes and mesh assets.
    fn list_all(workbench: Option<Result<Value, String>>, native: &Documents, assets: &Assets) -> Result<Value, String> {
        let mut listed = match workbench.transpose()? {
            Some(reply) => reply.get("documents").and_then(Value::as_array).map(<[Value]>::to_vec).unwrap_or_default(),
            None => Vec::new(),
        };
        listed.extend(list_store(native, "native")?);
        listed.extend(list_store(assets, "asset")?);
        Ok(object([("documents", json::array(listed))]))
    }

    fn list_store<T: Editable>(store: &Store<T>, label: &str) -> Result<Vec<Value>, String> {
        store
            .names()
            .into_iter()
            .map(|name| store.revision(&name).map(|revision| object([("name", json::string(name)), ("revision", number(revision)), ("kind", json::string(label))])))
            .collect()
    }

    /// Recorded JSON texts as values; a reply cut short stays as its text.
    fn recorded(texts: Vec<String>) -> Value {
        json::array(texts.into_iter().map(|t| json::parse(&t).unwrap_or_else(|_| json::string(t))).collect())
    }

    fn journal_value(name: String, revision: u64, entries: Vec<JournalEntry>) -> Value {
        let entries = entries
            .into_iter()
            .map(|entry| {
                object([
                    ("author", json::string(entry.author)),
                    ("commands", json::array(entry.commands.into_iter().map(json::string).collect())),
                    ("before", number(entry.before)),
                    ("after", number(entry.after)),
                    ("requests", recorded(entry.requests)),
                    ("replies", recorded(entry.replies)),
                ])
            })
            .collect();
        object([("name", json::string(name)), ("revision", number(revision)), ("entries", json::array(entries))])
    }

    /// The tools on one kind of in-process document. `open` builds a new one
    /// from the `label` field of `mesh_doc_open`.
    fn dispatch_store<T: Editable>(store: &mut Store<T>, label: &str, tool: &str, args: &Value, open: fn(&Value) -> Result<T, String>) -> Result<Value, String> {
        match tool {
            "mesh_doc_open" => {
                only(tool, args, &OPEN_ARGS)?;
                if args.get("workspace").is_some() || (args.get("native").is_some() && args.get("asset").is_some()) {
                    return Err("mesh_doc_open takes workspace, native or asset, not more than one".into());
                }
                let name = required(tool, args, "name")?;
                let value = open(args.get(label).unwrap_or(&Value::Null))?;
                let revision = store.open(&name, value)?;
                Ok(object([("name", json::string(name)), ("revision", number(revision)), ("kind", json::string(label))]))
            }
            "mesh_doc_close" => {
                only(tool, args, &NAME_ARGS)?;
                let name = required(tool, args, "name")?;
                store.close(&name)?;
                Ok(object([("closed", json::string(name))]))
            }
            "mesh_doc_journal" => {
                only(tool, args, &NAME_ARGS)?;
                let name = required(tool, args, "name")?;
                let entries = store
                    .journal(&name)?
                    .into_iter()
                    .map(|e| JournalEntry { author: e.author, commands: e.commands, before: e.before, after: e.after, requests: e.requests, replies: e.replies })
                    .collect();
                Ok(journal_value(name.clone(), store.revision(&name)?, entries))
            }
            "mesh_doc_command" => {
                only(tool, args, &COMMAND_ARGS)?;
                let name = required(tool, args, "name")?;
                let command = args.get("command").ok_or("mesh_doc_command needs command: one command object, or a list of them")?;
                let author = text(args, "author")?.unwrap_or_else(|| AUTHOR.to_owned());
                let expect = match args.get("expect_revision") {
                    None => None,
                    Some(value) => Some(value.as_u64().ok_or("expect_revision is a revision number")?),
                };
                let reply = store.execute(&name, &author, command, expect)?;
                Ok(object([("document", json::string(name.clone())), ("revision", number(store.revision(&name)?)), ("reply", reply)]))
            }
            _ => {
                only(tool, args, &UNDO_ARGS)?;
                let name = required(tool, args, "name")?;
                let author = text(args, "author")?.unwrap_or_else(|| AUTHOR.to_owned());
                let (steps, redo) = undo_steps(args)?;
                let reply = store.step(&name, &author, steps, redo)?;
                Ok(object([("document", json::string(name.clone())), ("revision", number(store.revision(&name)?)), ("reply", reply)]))
            }
        }
    }

    fn dispatch(documents: &mut dyn MeshDocuments, tool: &str, args: &Value) -> Result<Value, String> {
        match tool {
            "mesh_docs" => {
                only(tool, args, &[])?;
                let mut listed = Vec::new();
                for name in documents.names() {
                    let revision = documents.revision(&name)?;
                    listed.push(object([("name", json::string(name)), ("revision", number(revision))]));
                }
                Ok(object([("documents", json::array(listed))]))
            }
            "mesh_doc_open" => {
                only(tool, args, &OPEN_ARGS)?;
                let name = required(tool, args, "name")?;
                let revision = documents.open(&name, Path::new(&required(tool, args, "workspace")?))?;
                Ok(object([("name", json::string(name)), ("revision", number(revision))]))
            }
            "mesh_doc_close" => {
                only(tool, args, &NAME_ARGS)?;
                let name = required(tool, args, "name")?;
                documents.close(&name)?;
                Ok(object([("closed", json::string(name))]))
            }
            "mesh_doc_journal" => {
                only(tool, args, &NAME_ARGS)?;
                let name = required(tool, args, "name")?;
                let entries = documents.journal(&name)?;
                let revision = documents.revision(&name)?;
                Ok(journal_value(name, revision, entries))
            }
            "mesh_doc_command" => {
                only(tool, args, &COMMAND_ARGS)?;
                let name = required(tool, args, "name")?;
                let command = args.get("command").ok_or("mesh_doc_command needs command: one mesh-workbench command object, or a list of them")?;
                let author = text(args, "author")?.unwrap_or_else(|| AUTHOR.to_owned());
                let expect = match args.get("expect_revision") {
                    None => None,
                    Some(value) => Some(value.as_u64().ok_or("expect_revision is a revision number")?),
                };
                let reply = documents.execute(&name, &author, command, expect)?;
                Ok(object([("document", json::string(name.clone())), ("revision", number(documents.revision(&name)?)), ("reply", reply)]))
            }
            _ => {
                only(tool, args, &UNDO_ARGS)?;
                let name = required(tool, args, "name")?;
                let author = text(args, "author")?.unwrap_or_else(|| AUTHOR.to_owned());
                let (steps, redo) = undo_steps(args)?;
                let reply = documents.step(&name, &author, steps, redo)?;
                Ok(object([("document", json::string(name.clone())), ("revision", number(documents.revision(&name)?)), ("reply", reply)]))
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
    use super::super::JournalEntry;

        /// Documents that record what they were asked, with no mesh-workbench.
        #[derive(Default)]
        struct Fake {
            open: Vec<(String, u64, Vec<JournalEntry>)>,
        }

        impl MeshDocuments for Fake {
            fn open(&mut self, name: &str, _dir: &Path) -> Result<u64, String> {
                if self.open.iter().any(|d| d.0 == name) {
                    return Err(format!("{name} is open"));
                }
                self.open.push((name.into(), 1, Vec::new()));
                Ok(1)
            }
            fn close(&mut self, name: &str) -> Result<(), String> {
                let at = self.open.iter().position(|d| d.0 == name).ok_or("not open")?;
                self.open.remove(at);
                Ok(())
            }
            fn names(&self) -> Vec<String> {
                self.open.iter().map(|d| d.0.clone()).collect()
            }
            fn revision(&self, name: &str) -> Result<u64, String> {
                self.open.iter().find(|d| d.0 == name).map(|d| d.1).ok_or_else(|| "not open".into())
            }
            fn journal(&self, name: &str) -> Result<Vec<JournalEntry>, String> {
                let doc = self.open.iter().find(|d| d.0 == name).ok_or("not open")?;
                Ok(doc.2.iter().map(|e| JournalEntry { author: e.author.clone(), commands: e.commands.clone(), before: e.before, after: e.after, requests: Vec::new(), replies: Vec::new() }).collect())
            }
            fn execute(&mut self, name: &str, author: &str, request: &Value, expect: Option<u64>) -> Result<Value, String> {
                let doc = self.open.iter_mut().find(|d| d.0 == name).ok_or("not open")?;
                if expect.is_some_and(|want| want != doc.1) {
                    return Err("stale".into());
                }
                let command = request.get("command").and_then(Value::as_str).unwrap_or("").to_owned();
                doc.2.push(JournalEntry { author: author.into(), commands: vec![command], before: doc.1, after: doc.1 + 1, requests: Vec::new(), replies: Vec::new() });
                doc.1 += 1;
                Ok(json::object([("ok", json::bool(true))]))
            }
            fn undo(&mut self, name: &str, _author: &str) -> Result<Value, String> {
                let doc = self.open.iter_mut().find(|d| d.0 == name).ok_or("not open")?;
                doc.1 += 1;
                Ok(json::object([("ok", json::bool(true))]))
            }
        }

        fn call(fake: &mut Fake, tool: &str, args: &str) -> Result<Value, String> {
            dispatch(fake, tool, &json::parse(args)?)
        }

        #[test]
        fn a_command_goes_to_the_named_document_and_is_journaled_there() {
            let mut fake = Fake::default();
            call(&mut fake, "mesh_doc_open", r#"{"name":"a","workspace":"/tmp/a"}"#).expect("a");
            call(&mut fake, "mesh_doc_open", r#"{"name":"b","workspace":"/tmp/b"}"#).expect("b");
            let reply = call(&mut fake, "mesh_doc_command", r#"{"name":"a","author":"rigger","command":{"command":"cube"}}"#).expect("edit");
            assert_eq!(reply.get("revision").and_then(Value::as_u64), Some(2));
            let a = call(&mut fake, "mesh_doc_journal", r#"{"name":"a"}"#).expect("journal a");
            let b = call(&mut fake, "mesh_doc_journal", r#"{"name":"b"}"#).expect("journal b");
            assert_eq!(a.get("entries").and_then(Value::as_array).map(<[Value]>::len), Some(1));
            assert_eq!(b.get("entries").and_then(Value::as_array).map(<[Value]>::len), Some(0));
            let listed = call(&mut fake, "mesh_docs", "{}").expect("list");
            assert_eq!(listed.get("documents").and_then(Value::as_array).map(<[Value]>::len), Some(2));
        }

        #[test]
        fn a_stale_edit_a_misspelt_field_and_a_missing_name_are_refused() {
            let mut fake = Fake::default();
            call(&mut fake, "mesh_doc_open", r#"{"name":"a","workspace":"/tmp/a"}"#).expect("a");
            let stale = call(&mut fake, "mesh_doc_command", r#"{"name":"a","expect_revision":9,"command":{"command":"cube"}}"#);
            assert_eq!(stale, Err("stale".into()));
            let typo = call(&mut fake, "mesh_doc_close", r#"{"nmae":"a"}"#).expect_err("typo");
            assert!(typo.contains("no field nmae"), "{typo}");
            let missing = call(&mut fake, "mesh_doc_undo", "{}").expect_err("name");
            assert!(missing.contains("needs name"), "{missing}");
            call(&mut fake, "mesh_doc_close", r#"{"name":"a"}"#).expect("close");
            assert!(call(&mut fake, "mesh_doc_journal", r#"{"name":"a"}"#).is_err());
        }

        #[test]
        fn another_tool_is_not_ours_and_a_program_without_mesh_workbench_says_so() {
            assert!(run(None, "mesh_view", &json::object([])).is_none());
            let refused = run(None, "mesh_doc_open", &json::parse(r#"{"name":"w","workspace":"/tmp/w"}"#).expect("json")).expect("ours").expect_err("no opener");
            assert!(refused.contains("genos-mesh"), "{refused}");
        }

        fn ask(opener: Option<OpenMeshDocuments>, tool: &str, args: &str) -> Result<Value, String> {
            run(opener, tool, &json::parse(args).expect("json")).expect("ours")
        }

        #[test]
        fn a_native_document_opens_edits_journals_and_undoes_without_mesh_workbench() {
            let opened = ask(None, "mesh_doc_open", r#"{"name":"n1","native":{"primitive":{"kind":"cuboid","size":[2,2,2]}}}"#).expect("open");
            assert_eq!(opened.get("kind").and_then(Value::as_str), Some("native"));
            let edit = ask(None, "mesh_doc_command", r#"{"name":"n1","author":"claude","command":[{"command":"select","by":"ids","mode":"face","faces":[6]},{"command":"select_extrude","distance":1}]}"#).expect("edit");
            assert_eq!(edit.get("revision").and_then(Value::as_u64), Some(2));
            let described = ask(None, "mesh_doc_command", r#"{"name":"n1","command":{"command":"describe"}}"#).expect("describe");
            let reply = described.get("reply").expect("reply");
            assert_eq!(reply.get("faces").and_then(Value::as_u64), Some(10));
            let journal = ask(None, "mesh_doc_journal", r#"{"name":"n1"}"#).expect("journal");
            assert_eq!(journal.get("entries").and_then(Value::as_array).map(<[Value]>::len), Some(1));
            let first = journal.get("entries").and_then(Value::as_array).and_then(|e| e.first().cloned()).expect("entry");
            let sent = first.get("requests").and_then(Value::as_array).and_then(|r| r.get(1).cloned()).expect("request");
            assert_eq!(sent.get("distance").and_then(Value::as_f64), Some(1.0), "the journal keeps the arguments: {first:?}");
            assert!(first.get("replies").and_then(Value::as_array).is_some_and(|r| r.len() == 2), "and the replies: {first:?}");
            let undone = ask(None, "mesh_doc_undo", r#"{"name":"n1"}"#).expect("undo");
            assert_eq!(undone.get("revision").and_then(Value::as_u64), Some(3));
            let listed = ask(None, "mesh_docs", "{}").expect("list");
            assert!(listed.get("documents").and_then(Value::as_array).is_some_and(|d| d.iter().any(|e| e.get("name").and_then(Value::as_str) == Some("n1"))));
            let both = ask(None, "mesh_doc_open", r#"{"name":"n2","workspace":"/tmp/x","native":{}}"#).expect_err("both");
            assert!(both.contains("not more than one"), "{both}");
            let typo = ask(None, "mesh_doc_command", r#"{"name":"n1","command":{"command":"select_extrude","face":[6]}}"#).expect_err("typo");
            assert!(typo.contains("no field face"), "{typo}");
            ask(None, "mesh_doc_close", r#"{"name":"n1"}"#).expect("close");
        }

        #[test]
        fn a_mesh_asset_document_opens_edits_checks_journals_and_undoes_beside_the_other_kinds() {
            let opened = ask(None, "mesh_doc_open", r#"{"name":"a1","asset":{}}"#).expect("open");
            assert_eq!(opened.get("kind").and_then(Value::as_str), Some("asset"));
            let edit = ask(None, "mesh_doc_command", r#"{"name":"a1","command":[{"command":"set_slot","name":"skin"},{"command":"set_part","name":"body","mesh":"m/body","slot":"skin"}]}"#).expect("edit");
            assert_eq!(edit.get("revision").and_then(Value::as_u64), Some(2));
            let checked = ask(None, "mesh_doc_command", r#"{"name":"a1","command":{"command":"check"}}"#).expect("check");
            let findings = checked.get("reply").and_then(|r| r.get("findings")).and_then(Value::as_array).expect("findings");
            let codes: Vec<&str> = findings.iter().filter_map(|f| f.get("code").and_then(Value::as_str)).collect();
            assert!(codes.contains(&"slot_empty") && codes.contains(&"lod_missing_base"), "{codes:?}");
            let journal = ask(None, "mesh_doc_journal", r#"{"name":"a1"}"#).expect("journal");
            assert_eq!(journal.get("entries").and_then(Value::as_array).map(<[Value]>::len), Some(1));
            ask(None, "mesh_doc_undo", r#"{"name":"a1"}"#).expect("undo");
            let described = ask(None, "mesh_doc_command", r#"{"name":"a1","command":{"command":"describe"}}"#).expect("describe");
            assert_eq!(described.get("reply").and_then(|r| r.get("parts")).and_then(Value::as_u64), Some(0));
            let listed = ask(None, "mesh_docs", "{}").expect("list");
            let kinds: Vec<&str> = listed.get("documents").and_then(Value::as_array).unwrap_or(&[]).iter().filter(|d| d.get("name").and_then(Value::as_str) == Some("a1")).filter_map(|d| d.get("kind").and_then(Value::as_str)).collect();
            assert_eq!(kinds, vec!["asset"]);
            ask(None, "mesh_doc_open", r#"{"name":"n3","native":{}}"#).expect("native");
            let clash = ask(None, "mesh_doc_open", r#"{"name":"n3","asset":{}}"#).expect_err("clash");
            assert!(clash.contains("open as a native document"), "{clash}");
            let clash = ask(None, "mesh_doc_open", r#"{"name":"a1","native":{}}"#).expect_err("clash");
            assert!(clash.contains("open as a mesh asset document"), "{clash}");
            let typo = ask(None, "mesh_doc_command", r#"{"name":"a1","command":{"command":"set_part","nmae":"x"}}"#).expect_err("typo");
            assert!(typo.contains("no field nmae"), "{typo}");
            ask(None, "mesh_doc_close", r#"{"name":"a1"}"#).expect("close");
            ask(None, "mesh_doc_close", r#"{"name":"n3"}"#).expect("close");
        }

        #[test]
        fn a_check_with_known_open_resolves_meshes_from_the_open_native_documents() {
            ask(None, "mesh_doc_open", r#"{"name":"kn_asset","asset":{}}"#).expect("open");
            ask(None, "mesh_doc_open", r#"{"name":"kn_blade","native":{"primitive":{"kind":"cuboid"}}}"#).expect("native");
            let edit = r#"{"name":"kn_asset","command":[{"command":"set_slot","name":"s","material":"m","maps":{"albedo":"t"}},{"command":"set_part","name":"blade","mesh":"kn_blade","slot":"s"},{"command":"set_part","name":"grip","mesh":"kn_grip","slot":"s"}]}"#;
            ask(None, "mesh_doc_command", edit).expect("edit");
            let check = |known: &str| {
                let reply = ask(None, "mesh_doc_command", &format!(r#"{{"name":"kn_asset","command":{{"command":"check","known":{known}}}}}"#)).expect("check");
                let reply = reply.get("reply").cloned().expect("reply");
                let words = |key: &str, field: &str| -> Vec<String> {
                    reply.get(key).and_then(Value::as_array).unwrap_or(&[]).iter().filter_map(|f| f.get(field).and_then(Value::as_str).or_else(|| f.as_str()).map(str::to_owned)).collect()
                };
                (words("findings", "code"), words("findings", "path"), words("not_checked", "x"))
            };
            let (codes, paths, unchecked) = check(r#""open""#);
            assert!(codes.iter().any(|c| c == "mesh_unknown"), "{codes:?}");
            let unknown: Vec<&String> = codes.iter().zip(&paths).filter(|(c, _)| *c == "mesh_unknown").map(|(_, p)| p).collect();
            assert!(unknown.len() == 1 && unknown[0].contains("grip"), "only the grip is unknown: {unknown:?}");
            assert!(unchecked.iter().any(|u| u.contains("material")) && unchecked.iter().any(|u| u.contains("texture")) && !unchecked.iter().any(|u| u.contains("mesh")), "{unchecked:?}");
            let (codes, _, unchecked) = check("null");
            assert!(!codes.iter().any(|c| c == "mesh_unknown") && unchecked.iter().any(|u| u.contains("mesh")), "{codes:?} {unchecked:?}");
            ask(None, "mesh_doc_close", r#"{"name":"kn_asset"}"#).expect("close");
            ask(None, "mesh_doc_close", r#"{"name":"kn_blade"}"#).expect("close");
        }

        #[test]
        fn a_check_with_known_project_resolves_materials_and_textures_from_the_asset_list() {
            let library = genos_assets::Library::scan(&genos_scene_lib::repo_root());
            let first = |kind| library.assets().iter().find(|a| a.kind == kind).map(|a| a.path.clone());
            let Some(texture) = first(genos_assets::Kind::Texture) else { panic!("the repo has no texture to resolve against") };
            // The repo may hold no material file; then the good slot's material is as unknown as the bad one's.
            let material = first(genos_assets::Kind::Material);
            let material_unknown = if material.is_some() { 1 } else { 2 };
            let material = material.unwrap_or_else(|| "assets/none.mat".to_owned());
            ask(None, "mesh_doc_open", r#"{"name":"kp_asset","asset":{}}"#).expect("open");
            let edit = format!(
                r#"{{"name":"kp_asset","command":[{{"command":"set_slot","name":"good","material":"{material}","maps":{{"albedo":"{texture}"}}}},{{"command":"set_slot","name":"bad","material":"assets/none.mat","maps":{{"albedo":"assets/none.png"}}}},{{"command":"set_part","name":"a","mesh":"x","slot":"good"}},{{"command":"set_part","name":"b","mesh":"x","slot":"bad"}}]}}"#
            );
            ask(None, "mesh_doc_command", &edit).expect("edit");
            let reply = ask(None, "mesh_doc_command", r#"{"name":"kp_asset","command":{"command":"check","known":"project"}}"#).expect("check");
            let reply = reply.get("reply").cloned().expect("reply");
            let findings = reply.get("findings").and_then(Value::as_array).unwrap_or(&[]);
            let named = |code: &str| -> Vec<String> { findings.iter().filter(|f| f.get("code").and_then(Value::as_str) == Some(code)).filter_map(|f| f.get("path").and_then(Value::as_str).map(str::to_owned)).collect() };
            assert_eq!(named("material_unknown").len(), material_unknown, "{:?}", named("material_unknown"));
            assert_eq!(named("texture_unknown").len(), 1, "only the invented texture: {:?}", named("texture_unknown"));
            assert!(named("material_unknown").iter().any(|p| p.contains("bad")) && named("texture_unknown")[0].contains("bad"));
            let unchecked: Vec<&str> = reply.get("not_checked").and_then(Value::as_array).unwrap_or(&[]).iter().filter_map(Value::as_str).collect();
            assert!(!unchecked.iter().any(|u| u.contains("material") || u.contains("texture")), "{unchecked:?}");
            ask(None, "mesh_doc_close", r#"{"name":"kp_asset"}"#).expect("close");
        }

        #[test]
        fn native_and_mesh_workbench_documents_share_a_list_and_never_a_name() {
            let opener: OpenMeshDocuments = || Box::new(Fake::default());
            ask(Some(opener), "mesh_doc_open", r#"{"name":"wb","workspace":"/tmp/wb"}"#).expect("workbench");
            ask(Some(opener), "mesh_doc_open", r#"{"name":"nat","native":{}}"#).expect("native");
            let listed = ask(Some(opener), "mesh_docs", "{}").expect("list");
            let names: Vec<&str> = listed.get("documents").and_then(Value::as_array).unwrap_or(&[]).iter().filter_map(|d| d.get("name").and_then(Value::as_str)).collect();
            assert!(names.contains(&"wb") && names.contains(&"nat"), "{names:?}");
            let clash = ask(Some(opener), "mesh_doc_open", r#"{"name":"nat","workspace":"/tmp/other"}"#).expect_err("clash");
            assert!(clash.contains("native"), "{clash}");
            let edit = ask(Some(opener), "mesh_doc_command", r#"{"name":"wb","command":{"command":"cube"}}"#).expect("wb edit");
            assert_eq!(edit.get("revision").and_then(Value::as_u64), Some(2));
            let native_rev = ask(Some(opener), "mesh_doc_command", r#"{"name":"nat","command":{"command":"describe"}}"#).expect("native read");
            assert_eq!(native_rev.get("revision").and_then(Value::as_u64), Some(1));
        }
    }
}
