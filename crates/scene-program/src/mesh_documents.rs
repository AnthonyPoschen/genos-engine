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
}

/// Makes the program's [`MeshDocuments`], once, on the first document tool.
pub type OpenMeshDocuments = fn() -> Box<dyn MeshDocuments>;

/// The tools themselves, in the programs that have a mesh viewer.
#[cfg(feature = "mesh")]
pub use tools::run;

#[cfg(feature = "mesh")]
mod tools {
    use std::path::Path;
    use std::sync::Mutex;

    use genos_mcp::json::{self, Value};

    use genos_meshkernel::document::{starting_mesh, Documents};

    use super::{JournalEntry, MeshDocuments, OpenMeshDocuments};

    static OPEN: Mutex<Option<Box<dyn MeshDocuments>>> = Mutex::new(None);
    static NATIVE: Mutex<Option<Documents>> = Mutex::new(None);

    const AUTHOR: &str = "agent";
    const OPEN_ARGS: [&str; 3] = ["name", "workspace", "native"];
    const NAME_ARGS: [&str; 1] = ["name"];
    const COMMAND_ARGS: [&str; 4] = ["name", "command", "author", "expect_revision"];
    const UNDO_ARGS: [&str; 2] = ["name", "author"];

    /// The tools this module answers.
    pub const TOOLS: [&str; 6] = ["mesh_docs", "mesh_doc_open", "mesh_doc_close", "mesh_doc_journal", "mesh_doc_command", "mesh_doc_undo"];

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

    /// Run a document tool, or `None` when `tool` is not one.
    pub fn run(opener: Option<OpenMeshDocuments>, tool: &str, args: &Value) -> Option<Result<Value, String>> {
        if !TOOLS.contains(&tool) {
            return None;
        }
        let mut native = NATIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let native = native.get_or_insert_with(Documents::new);
        let name = args.get("name").and_then(Value::as_str);
        let is_native = match tool {
            "mesh_doc_open" => args.get("native").is_some(),
            "mesh_docs" => false,
            _ => name.is_some_and(|name| native.holds(name)),
        };
        if is_native {
            return Some(dispatch_native(native, tool, args));
        }
        let Some(opener) = opener else {
            if tool == "mesh_docs" {
                return Some(dispatch_native(native, tool, args));
            }
            return Some(Err(format!("{tool}: this program does not link mesh-workbench; use genos-mesh")));
        };
        let mut held = OPEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let documents = held.get_or_insert_with(opener);
        if tool == "mesh_doc_open" && name.is_some_and(|name| native.holds(name)) {
            return Some(Err(format!("{} is open as a native document", name.unwrap_or_default())));
        }
        let mut reply = dispatch(documents.as_mut(), tool, args);
        if let (Ok(Value::Object(fields)), "mesh_docs") = (&mut reply, tool) {
            if let (Some((_, Value::Array(listed))), Ok(Value::Object(more))) = (fields.first_mut(), dispatch_native(native, tool, args)) {
                if let Some((_, Value::Array(extra))) = more.into_iter().next() {
                    listed.extend(extra);
                }
            }
        }
        Some(reply)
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
                ])
            })
            .collect();
        object([("name", json::string(name)), ("revision", number(revision)), ("entries", json::array(entries))])
    }

    /// The tools on the native documents.
    fn dispatch_native(native: &mut Documents, tool: &str, args: &Value) -> Result<Value, String> {
        match tool {
            "mesh_docs" => {
                only(tool, args, &[])?;
                let listed = native
                    .names()
                    .into_iter()
                    .map(|name| native.revision(&name).map(|revision| object([("name", json::string(name)), ("revision", number(revision)), ("kind", json::string("native"))])))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(object([("documents", json::array(listed))]))
            }
            "mesh_doc_open" => {
                only(tool, args, &OPEN_ARGS)?;
                if args.get("workspace").is_some() {
                    return Err("mesh_doc_open takes workspace or native, not both".into());
                }
                let name = required(tool, args, "name")?;
                let mesh = starting_mesh(args.get("native").unwrap_or(&Value::Null))?;
                let revision = native.open(&name, mesh)?;
                Ok(object([("name", json::string(name)), ("revision", number(revision)), ("kind", json::string("native"))]))
            }
            "mesh_doc_close" => {
                only(tool, args, &NAME_ARGS)?;
                let name = required(tool, args, "name")?;
                native.close(&name)?;
                Ok(object([("closed", json::string(name))]))
            }
            "mesh_doc_journal" => {
                only(tool, args, &NAME_ARGS)?;
                let name = required(tool, args, "name")?;
                let entries = native
                    .journal(&name)?
                    .into_iter()
                    .map(|e| JournalEntry { author: e.author, commands: e.commands, before: e.before, after: e.after })
                    .collect();
                Ok(journal_value(name.clone(), native.revision(&name)?, entries))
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
                let reply = native.execute(&name, &author, command, expect)?;
                Ok(object([("document", json::string(name.clone())), ("revision", number(native.revision(&name)?)), ("reply", reply)]))
            }
            _ => {
                only(tool, args, &UNDO_ARGS)?;
                let name = required(tool, args, "name")?;
                let author = text(args, "author")?.unwrap_or_else(|| AUTHOR.to_owned());
                let reply = native.undo(&name, &author)?;
                Ok(object([("document", json::string(name.clone())), ("revision", number(native.revision(&name)?)), ("reply", reply)]))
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
                let reply = documents.undo(&name, &author)?;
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
                Ok(doc.2.iter().map(|e| JournalEntry { author: e.author.clone(), commands: e.commands.clone(), before: e.before, after: e.after }).collect())
            }
            fn execute(&mut self, name: &str, author: &str, request: &Value, expect: Option<u64>) -> Result<Value, String> {
                let doc = self.open.iter_mut().find(|d| d.0 == name).ok_or("not open")?;
                if expect.is_some_and(|want| want != doc.1) {
                    return Err("stale".into());
                }
                let command = request.get("command").and_then(Value::as_str).unwrap_or("").to_owned();
                doc.2.push(JournalEntry { author: author.into(), commands: vec![command], before: doc.1, after: doc.1 + 1 });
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
            let edit = ask(None, "mesh_doc_command", r#"{"name":"n1","author":"claude","command":{"command":"extrude_faces","faces":[6],"distance":1}}"#).expect("edit");
            assert_eq!(edit.get("revision").and_then(Value::as_u64), Some(2));
            let described = ask(None, "mesh_doc_command", r#"{"name":"n1","command":{"command":"describe"}}"#).expect("describe");
            let reply = described.get("reply").expect("reply");
            assert_eq!(reply.get("faces").and_then(Value::as_u64), Some(10));
            let journal = ask(None, "mesh_doc_journal", r#"{"name":"n1"}"#).expect("journal");
            assert_eq!(journal.get("entries").and_then(Value::as_array).map(<[Value]>::len), Some(1));
            let undone = ask(None, "mesh_doc_undo", r#"{"name":"n1"}"#).expect("undo");
            assert_eq!(undone.get("revision").and_then(Value::as_u64), Some(3));
            let listed = ask(None, "mesh_docs", "{}").expect("list");
            assert!(listed.get("documents").and_then(Value::as_array).is_some_and(|d| d.iter().any(|e| e.get("name").and_then(Value::as_str) == Some("n1"))));
            let both = ask(None, "mesh_doc_open", r#"{"name":"n2","workspace":"/tmp/x","native":{}}"#).expect_err("both");
            assert!(both.contains("not both"), "{both}");
            let typo = ask(None, "mesh_doc_command", r#"{"name":"n1","command":{"command":"extrude_faces","face":[6]}}"#).expect_err("typo");
            assert!(typo.contains("no field face"), "{typo}");
            ask(None, "mesh_doc_close", r#"{"name":"n1"}"#).expect("close");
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
