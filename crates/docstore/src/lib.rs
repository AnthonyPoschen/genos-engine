//! Open documents of one kind: each with a revision, an author journal and
//! undo, edited by command objects.
//!
//! A command is a JSON object such as `{"command": "select_extrude", ...}`.
//! A list of up to [`BATCH`] runs as one edit: the first refusal puts the
//! document back as it was, and the revision moves once, by one. A list of
//! reads changes nothing and records nothing. Undo gives back the document as
//! it was before the last edit (a copy, so it is exact), up to [`HISTORY`]
//! edits deep, and redo steps forward again until the next new edit. What a command means is the kind's: it implements [`Editable`].
//!
//! The native mesh documents and the bundled mesh asset documents share this,
//! so revision, journal and undo behave the same for both.
//!
//! A kind that can write itself as text (see [`Editable::to_text`]) keeps its
//! history across restarts: saving the document also writes a history file
//! beside it (the journal with each command's arguments and reply, and the
//! last [`SAVED_UNDO`] undo and redo states), and loading the document reads
//! it back. It is a record of how the document got here and what undo can
//! take back, not a recipe: nothing replays it.

mod saved;

pub use saved::{history_path, SAVED_UNDO};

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

    /// Run one command with read-only access to other open documents in the
    /// same store. Defaults to [`Editable::run`].
    ///
    /// # Errors
    /// Same as [`Editable::run`].
    fn run_with_lookup<'a>(
        &mut self,
        command: &Value,
        _lookup: &(dyn Fn(&str) -> Option<&'a Self> + 'a),
    ) -> Result<(String, Value), String> {
        self.run(command)
    }

    /// Whether going from `before` to `self` is worth an undo step. A kind
    /// whose state carries something cheap and transient (a selection) says
    /// no for changes to only that: the change is journaled but rides with
    /// the next real edit, so undo always takes back real work.
    fn undoable_change(&self, before: &Self) -> bool {
        self != before
    }

    /// The document as text, for the saved undo states; `None` (the default)
    /// keeps no history across restarts.
    fn to_text(&self) -> Option<String> {
        None
    }

    /// Read a saved undo state back.
    ///
    /// # Errors
    /// The kind keeps no history, or the text does not read.
    fn from_text(_text: &str) -> Result<Self, String> {
        Err(format!("a {} keeps no saved history", Self::KIND))
    }

    /// Where `command` saves the document to or loads it from, and whether it
    /// loads: its history file lies beside that path.
    #[must_use]
    fn saves_to(_command: &Value) -> Option<(String, bool)> {
        None
    }
}

/// One recorded edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub author: String,
    pub commands: Vec<String>,
    pub before: u64,
    pub after: u64,
    /// Each command as sent, with its arguments (JSON text).
    pub requests: Vec<String>,
    /// Each command's reply (JSON text, cut to [`saved::REPLY_CHARS`]).
    pub replies: Vec<String>,
}

pub(crate) struct Document<T> {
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
        let rev = self.open.get(name).ok_or_else(|| not_open::<T>(name))?.revision;
        if let Some(want) = expect {
            if want != rev {
                return Err(format!("{name} is at revision {rev}, not {want}; read it again"));
            }
        }
        let (list, many) = match request.as_array() {
            Some(items) => (items, true),
            None => (std::slice::from_ref(request), false),
        };
        if list.is_empty() || list.len() > BATCH {
            return Err(format!("send 1 to {BATCH} commands"));
        }
        for (path, load) in list.iter().filter_map(T::saves_to) {
            one_file_per_document(name, &path, load)?;
        }
        let mut doc = self.open.remove(name).ok_or_else(|| not_open::<T>(name))?;
        let before = doc.value.clone();
        let mut replies = Vec::new();
        let mut names = Vec::new();
        let mut failed: Option<String> = None;
        {
            let peers = &self.open;
            let lookup = |other: &str| -> Option<&T> {
                if other == name {
                    Some(&before)
                } else {
                    peers.get(other).map(|d| &d.value)
                }
            };
            for (at, command) in list.iter().enumerate() {
                let (command, quiet) = unquiet(command);
                match doc.value.run_with_lookup(&command, &lookup) {
                    Ok((label, reply)) => {
                        names.push(label);
                        replies.push(if quiet { object([]) } else { reply });
                    }
                    Err(err) => {
                        doc.value = before.clone();
                        let label = command.get("command").and_then(Value::as_str).unwrap_or("?");
                        failed = Some(format!("command {} ({label}): {err}; nothing changed", at + 1));
                        break;
                    }
                }
            }
        }
        if let Some(err) = failed {
            self.open.insert(name.to_owned(), doc);
            return Err(err);
        }
        let record = |values: &[Value]| values.iter().map(saved::clip).collect::<Vec<_>>();
        let (requests, reply_texts) = (record(list), record(&replies));
        if doc.value != before {
            if doc.value.undoable_change(&before) {
                doc.history.push(before);
                doc.future.clear();
                if doc.history.len() > HISTORY {
                    doc.history.remove(0);
                }
            }
            doc.journal.push(Entry { author: author.to_owned(), commands: names, before: doc.revision, after: doc.revision + 1, requests, replies: reply_texts });
            doc.revision += 1;
        }
        if let Some((path, load)) = list.iter().rev().find_map(T::saves_to) {
            let note = if load { saved::read(&mut doc, &path) } else { saved::write(&doc, &path) };
            if let Some(last) = replies.last_mut() {
                saved::attach(last, note);
            }
        }
        self.open.insert(name.to_owned(), doc);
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
        let count = |n: usize| genos_json::int(i64::try_from(n).unwrap_or(i64::MAX));
        let request = genos_json::encode(&object([("command", genos_json::string(label)), ("steps", count(taken))]));
        doc.journal.push(Entry { author: author.to_owned(), commands: vec![label.into()], before: doc.revision, after: doc.revision + 1, requests: vec![request], replies: Vec::new() });
        doc.revision += 1;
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

/// A command with `quiet: true` runs as usual and replies `{}`: in a long
/// list the agent keeps only the replies it reads. The flag is taken off
/// before the document sees the command.
fn unquiet(command: &Value) -> (std::borrow::Cow<'_, Value>, bool) {
    let Value::Object(pairs) = command else {
        return (std::borrow::Cow::Borrowed(command), false);
    };
    if !pairs.iter().any(|(k, _)| k == "quiet") {
        return (std::borrow::Cow::Borrowed(command), false);
    }
    let quiet = pairs.iter().any(|(k, v)| k == "quiet" && *v == Value::Bool(true));
    let rest = pairs.iter().filter(|(k, _)| k != "quiet").cloned().collect();
    (std::borrow::Cow::Owned(Value::Object(rest)), quiet)
}

/// A document saves to one file, named after it: `soldier` to
/// `soldier.json`. Saving it under another name made a second copy of the
/// asset (`soldier.pre-cull.json`) that a person cannot tell from the real
/// one; a version is a checkpoint inside the file instead.
fn one_file_per_document(name: &str, path: &str, load: bool) -> Result<(), String> {
    let stem = std::path::Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    if load || stem == name {
        return Ok(());
    }
    Err(format!(
        "{name} saves to a file named {name}.json, not {path}: one file per asset. Keep versions with checkpoint and checkpoint_revert; to start a separate asset, open a document under that name"
    ))
}
