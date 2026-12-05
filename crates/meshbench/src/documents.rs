//! Several open mesh documents at once.
//!
//! An agent edits more than one mesh in the same sitting. Each open document
//! owns one [`Bridge`] (one workspace directory), its own revision, and its
//! own journal. A command sent to one document never reaches another, and
//! an undo reverses only that document's last change. The journal records
//! who made each change and the revision before and after, so a question
//! about how a mesh got into its present state has an answer.
//!
//! The journal covers this process's session. Persistence stays with the
//! workspace files the bridge writes.

use std::collections::BTreeMap;
use std::path::Path;

use genos_json::Value;

use crate::Bridge;

/// One recorded change to a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Who made the change: an agent name or `"user"`.
    pub author: String,
    /// The command names, in order. `undo` for an undo.
    pub commands: Vec<String>,
    /// The revision the change started from.
    pub before: u64,
    /// The revision after the change.
    pub after: u64,
}

struct Document {
    bridge: Bridge,
    journal: Vec<Entry>,
}

/// The open mesh documents, by name.
#[derive(Default)]
pub struct Documents {
    open: BTreeMap<String, Document>,
}

impl Documents {
    /// No documents are open.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Open the workspace at `dir` as document `name` and return its revision.
    ///
    /// # Errors
    /// The name is empty, already open, or the directory is already open as
    /// another document, or the workspace does not load.
    pub fn open(&mut self, name: &str, dir: &Path) -> Result<u64, String> {
        if name.is_empty() {
            return Err("a document needs a name".into());
        }
        if self.open.contains_key(name) {
            return Err(format!("{name}: already open"));
        }
        let bridge = Bridge::open(dir)?;
        let canonical = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let wanted = canonical(bridge.dir());
        if let Some((other, _)) = self
            .open
            .iter()
            .find(|(_, doc)| canonical(doc.bridge.dir()) == wanted)
        {
            return Err(format!("{}: already open as {other}", dir.display()));
        }
        let revision = bridge.revision();
        self.open.insert(
            name.to_owned(),
            Document {
                bridge,
                journal: Vec::new(),
            },
        );
        Ok(revision)
    }

    /// Close document `name`. Its workspace files stay as the bridge wrote them.
    ///
    /// # Errors
    /// The document is not open.
    pub fn close(&mut self, name: &str) -> Result<(), String> {
        self.open
            .remove(name)
            .map(|_| ())
            .ok_or_else(|| not_open(name))
    }

    /// The names of the open documents, in order.
    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        self.open.keys().map(String::as_str).collect()
    }

    /// The revision of document `name`.
    ///
    /// # Errors
    /// The document is not open.
    pub fn revision(&self, name: &str) -> Result<u64, String> {
        self.open
            .get(name)
            .map(|doc| doc.bridge.revision())
            .ok_or_else(|| not_open(name))
    }

    /// The workspace directory of document `name`.
    #[must_use]
    pub fn directory(&self, name: &str) -> Option<std::path::PathBuf> {
        self.open.get(name).map(|doc| doc.bridge.dir().to_path_buf())
    }

    /// The journal of document `name`, oldest first.
    ///
    /// # Errors
    /// The document is not open.
    pub fn journal(&self, name: &str) -> Result<&[Entry], String> {
        self.open
            .get(name)
            .map(|doc| doc.journal.as_slice())
            .ok_or_else(|| not_open(name))
    }

    /// Run a command or a list of commands on document `name` as `author`.
    ///
    /// With `expect_revision`, the command runs only if the document is still
    /// at that revision, so an edit based on a stale read is refused. A change
    /// that raises the revision is journaled.
    ///
    /// # Errors
    /// The document is not open, the revision is stale, or the request is not
    /// a command (see [`Bridge::execute`]).
    pub fn execute(
        &mut self,
        name: &str,
        author: &str,
        request: &Value,
        expect_revision: Option<u64>,
    ) -> Result<Value, String> {
        let doc = self.open.get_mut(name).ok_or_else(|| not_open(name))?;
        let before = doc.bridge.revision();
        if let Some(expected) = expect_revision {
            if expected != before {
                return Err(format!(
                    "{name}: stale edit, expected revision {expected}, document is at {before}"
                ));
            }
        }
        let reply = doc.bridge.execute(request)?;
        record(doc, author, command_names(request), before);
        Ok(reply)
    }

    /// Undo document `name`'s last change. No other document moves.
    ///
    /// # Errors
    /// The document is not open.
    pub fn undo(&mut self, name: &str, author: &str) -> Result<Value, String> {
        let request = genos_json::object([("command", genos_json::string("undo"))]);
        self.execute(name, author, &request, None)
    }
}

fn record(doc: &mut Document, author: &str, commands: Vec<String>, before: u64) {
    let after = doc.bridge.revision();
    if after != before {
        doc.journal.push(Entry {
            author: author.to_owned(),
            commands,
            before,
            after,
        });
    }
}

fn command_names(request: &Value) -> Vec<String> {
    let name = |item: &Value| {
        item.get("command")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    match request.as_array() {
        Some(items) => items.iter().filter_map(name).collect(),
        None => name(request).into_iter().collect(),
    }
}

fn not_open(name: &str) -> String {
    format!("{name}: not open")
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]
mod tests {
    use super::Documents;
    use genos_json::Value;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("genos-documents-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn make_box(name: &str) -> Value {
        genos_json::parse(&format!(
            r#"{{"command":"object_create_box","name":"{name}","min":[0,0,0],"max":[1,1,1]}}"#
        ))
        .expect("json")
    }

    fn objects(docs: &mut Documents, name: &str) -> usize {
        let query =
            genos_json::parse(r#"{"command":"query_mesh","kind":"objects"}"#).expect("json");
        let reply = docs.execute(name, "reader", &query, None).expect("query");
        genos_json::encode(&reply).matches("\"name\"").count()
    }

    #[test]
    fn edits_and_undo_in_one_document_leave_the_other_alone() {
        let (a, b) = (scratch("a"), scratch("b"));
        let mut docs = Documents::new();
        assert_eq!(docs.open("a", &a).expect("open a"), 0);
        assert_eq!(docs.open("b", &b).expect("open b"), 0);
        docs.execute("a", "agent-1", &make_box("crate"), None)
            .expect("a edit");
        docs.execute("b", "agent-2", &make_box("barrel"), None)
            .expect("b edit");
        docs.execute("a", "agent-1", &make_box("lid"), None)
            .expect("a edit 2");
        assert_eq!(
            (
                docs.revision("a").expect("a"),
                docs.revision("b").expect("b")
            ),
            (2, 1)
        );
        let (a_objects, b_objects) = (objects(&mut docs, "a"), objects(&mut docs, "b"));
        docs.undo("a", "agent-1").expect("undo a");
        assert!(
            objects(&mut docs, "a") < a_objects,
            "a lost its last object"
        );
        assert_eq!(objects(&mut docs, "b"), b_objects, "b is untouched");
        assert_eq!(docs.revision("b").expect("b"), 1);
        assert_eq!(docs.names(), ["a", "b"]);
        let _ = (std::fs::remove_dir_all(&a), std::fs::remove_dir_all(&b));
    }

    #[test]
    fn the_journal_names_who_changed_what() {
        let dir = scratch("journal");
        let mut docs = Documents::new();
        docs.open("prop", &dir).expect("open");
        docs.execute("prop", "agent-1", &make_box("crate"), None)
            .expect("edit");
        let read = genos_json::parse(r#"{"command":"query_mesh","kind":"objects"}"#).expect("json");
        docs.execute("prop", "agent-2", &read, None).expect("read");
        docs.undo("prop", "user").expect("undo");
        let journal = docs.journal("prop").expect("journal");
        assert_eq!(
            journal.len(),
            2,
            "a read changes nothing, so it is not journaled"
        );
        assert_eq!(journal[0].author, "agent-1");
        assert_eq!(journal[0].commands, ["object_create_box"]);
        assert_eq!((journal[0].before, journal[0].after), (0, 1));
        assert_eq!(journal[1].author, "user");
        assert_eq!(journal[1].commands, ["undo"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stale_edit_is_refused_with_the_current_revision() {
        let dir = scratch("stale");
        let mut docs = Documents::new();
        docs.open("prop", &dir).expect("open");
        docs.execute("prop", "agent-1", &make_box("crate"), Some(0))
            .expect("fresh edit");
        let refused = docs
            .execute("prop", "agent-2", &make_box("lid"), Some(0))
            .expect_err("stale");
        assert!(refused.contains("document is at 1"), "{refused}");
        assert_eq!(docs.revision("prop").expect("revision"), 1, "nothing ran");
        assert_eq!(docs.journal("prop").expect("journal").len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_and_directories_open_once() {
        let dir = scratch("once");
        let mut docs = Documents::new();
        docs.open("prop", &dir).expect("open");
        assert!(docs.open("prop", &scratch("other")).is_err(), "name in use");
        assert!(docs.open("twin", &dir).is_err(), "directory in use");
        assert!(docs.open("", &scratch("blank")).is_err(), "blank name");
        assert!(docs.execute("missing", "a", &make_box("x"), None).is_err());
        docs.close("prop").expect("close");
        assert!(docs.close("prop").is_err());
        docs.open("twin", &dir).expect("reopen after close");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
