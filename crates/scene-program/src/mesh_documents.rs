//! Several open mesh documents over MCP: `mesh_docs`, `mesh_doc_open`,
//! `mesh_doc_close`, `mesh_doc_journal`, `mesh_doc_command` and
//! `mesh_doc_undo`.
//!
//! A document is a mesh-workbench workspace an agent holds open under a name,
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

    use super::{MeshDocuments, OpenMeshDocuments};

    static OPEN: Mutex<Option<Box<dyn MeshDocuments>>> = Mutex::new(None);

    const AUTHOR: &str = "agent";
    const OPEN_ARGS: [&str; 2] = ["name", "workspace"];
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
        let Some(opener) = opener else {
            return Some(Err(format!("{tool}: this program does not link mesh-workbench; use genos-mesh")));
        };
        let mut held = OPEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let documents = held.get_or_insert_with(opener);
        Some(dispatch(documents.as_mut(), tool, args))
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
                Ok(object([("name", json::string(name)), ("revision", number(revision)), ("entries", json::array(entries))]))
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
            let refused = run(None, "mesh_docs", &json::object([])).expect("ours").expect_err("no opener");
            assert!(refused.contains("genos-mesh"), "{refused}");
        }
    }
}
