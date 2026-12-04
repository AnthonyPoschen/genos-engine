//! Open documents of one kind: each with a revision, an author journal and
//! undo, edited by command objects.
//!
//! A command is a JSON object such as `{"command": "extrude_faces", ...}`.
//! A list of up to [`BATCH`] runs as one edit: the first refusal puts the
//! document back as it was, and the revision moves once, by one. A list of
//! reads changes nothing and records nothing. Undo gives back the document as
//! it was before the last edit (a copy, so it is exact), up to [`HISTORY`]
//! edits deep, and redo steps forward again until the next new edit. What a command means is the kind's: it implements [`Editable`].
//!
//! The native mesh documents and the bundled mesh asset documents share this,
//! so revision, journal and undo behave the same for both.

use std::collections::BTreeMap;

use genos_json::{array, bool as json_bool, object, Value};

/// How many edits can be undone.
pub const HISTORY: usize = 64;
/// The most commands in one list.
pub const BATCH: usize = 1024;

/// A kind of document: what it is called in errors, and how it runs a command.
pub trait Editable: Clone + PartialEq {
    /// Names the kind in a refusal: "x is not an open <KIND>".
    const KIND: &'static str;

    /// Run one command. Returns its name for the journal and its reply.
    ///
    /// # Errors
    /// The command is malformed or refused; the caller restores the document.
    fn run(&mut self, command: &Value) -> Result<(String, Value), String>;

    /// Whether going from `before` to `self` is worth an undo step. A kind
    /// whose state carries something cheap and transient (a selection) says
    /// no for changes to only that: the change is journaled but rides with
    /// the next real edit, so undo always takes back real work.
    fn undoable_change(&self, before: &Self) -> bool {
        self != before
    }
}

/// One recorded edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub author: String,
    pub commands: Vec<String>,
    pub before: u64,
    pub after: u64,
}

struct Document<T> {
    value: T,
    revision: u64,
    journal: Vec<Entry>,
    history: Vec<T>,
    /// Undone states, newest last; a new edit clears them.
    future: Vec<T>,
}

/// The documents of one kind held open, by name.
pub struct Store<T: Editable> {
    open: BTreeMap<String, Document<T>>,
}

impl<T: Editable> Default for Store<T> {
    fn default() -> Self {
        Self { open: BTreeMap::new() }
    }
}

impl<T: Editable> Store<T> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Open `value` as `name`, at revision 1.
    ///
    /// # Errors
    /// The name is empty or already open.
    pub fn open(&mut self, name: &str, value: T) -> Result<u64, String> {
        if name.is_empty() {
            return Err("a document needs a name".into());
        }
        if self.open.contains_key(name) {
            return Err(format!("{name} is already open"));
        }
        self.open.insert(name.to_owned(), Document { value, revision: 1, journal: Vec::new(), history: Vec::new(), future: Vec::new() });
        Ok(1)
    }

    /// # Errors
    /// The document is not open.
    pub fn close(&mut self, name: &str) -> Result<(), String> {
        self.open.remove(name).map(|_| ()).ok_or_else(|| not_open::<T>(name))
    }

    #[must_use]
    pub fn holds(&self, name: &str) -> bool {
        self.open.contains_key(name)
    }

    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.open.keys().cloned().collect()
    }

    /// # Errors
    /// The document is not open.
    pub fn revision(&self, name: &str) -> Result<u64, String> {
        self.get(name).map(|d| d.revision)
    }

    /// # Errors
    /// The document is not open.
    pub fn journal(&self, name: &str) -> Result<Vec<Entry>, String> {
        self.get(name).map(|d| d.journal.clone())
    }

    /// The document itself, for a reader that wants more than a command reply.
    ///
    /// # Errors
    /// The document is not open.
    pub fn value(&self, name: &str) -> Result<&T, String> {
        self.get(name).map(|d| &d.value)
    }

    /// Run a command or a list as one edit.
    ///
    /// # Errors
    /// The document is not open, `expect` is not its revision, a command is
    /// refused (the document is then as it was), or the list is empty or over [`BATCH`].
    pub fn execute(&mut self, name: &str, author: &str, request: &Value, expect: Option<u64>) -> Result<Value, String> {
        let doc = self.open.get_mut(name).ok_or_else(|| not_open::<T>(name))?;
        if let Some(want) = expect {
            if want != doc.revision {
                return Err(format!("{name} is at revision {}, not {want}; read it again", doc.revision));
            }
        }
        let (list, many) = match request.as_array() {
            Some(items) => (items, true),
            None => (std::slice::from_ref(request), false),
        };
        if list.is_empty() || list.len() > BATCH {
            return Err(format!("send 1 to {BATCH} commands"));
        }
        let before = doc.value.clone();
        let mut replies = Vec::new();
        let mut names = Vec::new();
        for (at, command) in list.iter().enumerate() {
            match doc.value.run(command) {
                Ok((label, reply)) => {
                    names.push(label);
                    replies.push(reply);
                }
                Err(err) => {
                    doc.value = before;
                    let label = command.get("command").and_then(Value::as_str).unwrap_or("?");
                    return Err(format!("command {} ({label}): {err}; nothing changed", at + 1));
                }
            }
        }
        if doc.value != before {
            if doc.value.undoable_change(&before) {
                doc.history.push(before);
                doc.future.clear();
                if doc.history.len() > HISTORY {
                    doc.history.remove(0);
                }
            }
            doc.journal.push(Entry { author: author.to_owned(), commands: names, before: doc.revision, after: doc.revision + 1 });
            doc.revision += 1;
        }
        Ok(if many { object([("replies", array(replies))]) } else { replies.into_iter().next().unwrap_or(Value::Null) })
    }

    /// Give back the document as it was before the last edit.
    ///
    /// # Errors
    /// The document is not open or has no edit to undo.
    pub fn undo(&mut self, name: &str, author: &str) -> Result<Value, String> {
        self.step(name, author, 1, false)
    }

    /// Step `steps` edits back (or forward with `redo`), as one journal entry.
    /// The reply says how many steps were taken and how many are left each way.
    ///
    /// # Errors
    /// The document is not open, `steps` is 0, or there is nothing to step to.
    pub fn step(&mut self, name: &str, author: &str, steps: usize, redo: bool) -> Result<Value, String> {
        let doc = self.open.get_mut(name).ok_or_else(|| not_open::<T>(name))?;
        if steps == 0 {
            return Err("steps is at least 1".into());
        }
        let mut taken = 0_usize;
        while taken < steps {
            let (from, to) = if redo { (&mut doc.future, &mut doc.history) } else { (&mut doc.history, &mut doc.future) };
            let Some(state) = from.pop() else { break };
            to.push(std::mem::replace(&mut doc.value, state));
            taken += 1;
        }
        if taken == 0 {
            return Err(if redo { "nothing to redo" } else { "nothing to undo" }.into());
        }
        let label = if redo { "redo" } else { "undo" };
        doc.journal.push(Entry { author: author.to_owned(), commands: vec![label.into()], before: doc.revision, after: doc.revision + 1 });
        doc.revision += 1;
        let count = |n: usize| genos_json::int(i64::try_from(n).unwrap_or(i64::MAX));
        Ok(object([
            (if redo { "redone" } else { "undone" }, json_bool(true)),
            ("steps", count(taken)),
            ("undo_left", count(doc.history.len())),
            ("redo_left", count(doc.future.len())),
        ]))
    }

    fn get(&self, name: &str) -> Result<&Document<T>, String> {
        self.open.get(name).ok_or_else(|| not_open::<T>(name))
    }
}

fn not_open<T: Editable>(name: &str) -> String {
    format!("{name} is not an open {}", T::KIND)
}
