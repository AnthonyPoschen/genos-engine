//! A document's history kept beside its saved file, so the journal (with
//! each command's arguments and reply) and the last undo and redo states
//! outlive the process. An audit record and what undo can take back; it is
//! never replayed to build a document.

use genos_json::{array, encode, int, object, parse, string, Value};

use crate::{Document, Editable, Entry, Step};

/// How many undo (and redo) states the history file keeps (whole copies of
/// the document, or a light edit's delta), so fewer than are held in memory.
pub const SAVED_UNDO: usize = 8;
/// A reply longer than this is cut in the record, marked with `…`.
pub(crate) const REPLY_CHARS: usize = 2000;
const FORMAT: &str = "genos-document-history";

/// The history file for a document saved at `path`.
#[must_use]
pub fn history_path(path: &str) -> String {
    format!("{path}.history.json")
}

pub(crate) fn clip(value: &Value) -> String {
    let text = encode(value);
    if text.chars().count() <= REPLY_CHARS {
        return text;
    }
    let mut cut: String = text.chars().take(REPLY_CHARS).collect();
    cut.push('…');
    cut
}

/// Put `note` on a reply as its `history` field.
pub(crate) fn attach(reply: &mut Value, note: Value) {
    if let Value::Object(pairs) = reply {
        pairs.push(("history".into(), note));
    }
}

fn count(n: usize) -> Value {
    int(i64::try_from(n).unwrap_or(i64::MAX))
}

fn texts(items: &[String]) -> Value {
    array(items.iter().map(|t| string(t.as_str())).collect())
}

/// The newest [`SAVED_UNDO`] steps: a whole state is its text, a delta is
/// `{"delta": text}`.
fn states<T: Editable>(list: &[Step<T>]) -> Option<Value> {
    let start = list.len().saturating_sub(SAVED_UNDO);
    list[start..]
        .iter()
        .map(|step| match step {
            Step::Whole(state) => state.to_text().map(string),
            Step::Delta(delta) => T::delta_to_text(delta).map(|t| object([("delta", string(t))])),
        })
        .collect::<Option<Vec<_>>>()
        .map(array)
}

fn step_of<T: Editable>(value: &Value) -> Result<Step<T>, String> {
    if let Some(text) = value.as_str() {
        return T::from_text(text).map(Step::Whole);
    }
    let text = value.get("delta").and_then(Value::as_str).ok_or("a saved step is a document's text or {delta}")?;
    T::delta_from_text(text).map(Step::Delta)
}

/// Write the history beside `path`. The reply note says what was kept, or
/// why nothing was.
pub(crate) fn write<T: Editable>(doc: &Document<T>, path: &str) -> Value {
    let (Some(undo), Some(redo)) = (states(&doc.history), states(&doc.future)) else {
        return string("this kind keeps no saved history");
    };
    let journal = doc
        .journal
        .iter()
        .map(|e| {
            object([
                ("author", string(e.author.as_str())),
                ("before", count(usize::try_from(e.before).unwrap_or(usize::MAX))),
                ("after", count(usize::try_from(e.after).unwrap_or(usize::MAX))),
                ("commands", texts(&e.commands)),
                ("requests", texts(&e.requests)),
                ("replies", texts(&e.replies)),
            ])
        })
        .collect();
    let file = object([
        ("format", string(FORMAT)),
        ("version", int(1)),
        ("revision", count(usize::try_from(doc.revision).unwrap_or(usize::MAX))),
        ("journal", array(journal)),
        ("undo", undo),
        ("redo", redo),
    ]);
    let target = history_path(path);
    match std::fs::write(&target, encode(&file)) {
        Ok(()) => object([
            ("path", string(target)),
            ("entries", count(doc.journal.len())),
            ("undo", count(doc.history.len().min(SAVED_UNDO))),
            ("redo", count(doc.future.len().min(SAVED_UNDO))),
        ]),
        Err(e) => string(format!("could not write {target}: {e}")),
    }
}

fn strings(value: Option<&Value>) -> Result<Vec<String>, String> {
    value
        .and_then(Value::as_array)
        .ok_or("a list is missing")?
        .iter()
        .map(|v| v.as_str().map(str::to_owned).ok_or_else(|| "a list holds a non-text item".to_owned()))
        .collect()
}

fn number(value: &Value, key: &str) -> Result<u64, String> {
    value.get(key).and_then(Value::as_u64).ok_or_else(|| format!("{key} is missing"))
}

struct Loaded<T: Editable> {
    revision: u64,
    journal: Vec<Entry>,
    undo: Vec<Step<T>>,
    redo: Vec<Step<T>>,
}

fn decode<T: Editable>(text: &str) -> Result<Loaded<T>, String> {
    let file = parse(text)?;
    if file.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(format!("not a {FORMAT} file"));
    }
    let journal = file
        .get("journal")
        .and_then(Value::as_array)
        .ok_or("journal is missing")?
        .iter()
        .map(|e| {
            Ok(Entry {
                author: e.get("author").and_then(Value::as_str).unwrap_or_default().to_owned(),
                commands: strings(e.get("commands"))?,
                before: number(e, "before")?,
                after: number(e, "after")?,
                requests: strings(e.get("requests"))?,
                replies: strings(e.get("replies"))?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let read = |key: &str| -> Result<Vec<Step<T>>, String> {
        file.get(key).and_then(Value::as_array).ok_or_else(|| format!("{key} is missing"))?.iter().map(step_of::<T>).collect()
    };
    Ok(Loaded { revision: number(&file, "revision")?, journal, undo: read("undo")?, redo: read("redo")? })
}

/// Read the history beside `path` into a document just loaded from it. The
/// load's own journal entry stays last. With no history file, or one that
/// does not read, the document keeps only the load, and the note says why.
pub(crate) fn read<T: Editable>(doc: &mut Document<T>, path: &str) -> Value {
    let target = history_path(path);
    let Ok(text) = std::fs::read_to_string(&target) else {
        return string("no saved history beside this file");
    };
    match decode::<T>(&text) {
        Ok(loaded) => {
            let load = doc.journal.pop();
            doc.journal = loaded.journal;
            let base = loaded.revision.max(doc.revision);
            if let Some(mut entry) = load {
                entry.before = base;
                entry.after = base + 1;
                doc.journal.push(entry);
            }
            doc.revision = base + 1;
            doc.history = loaded.undo;
            doc.future = loaded.redo;
            object([
                ("path", string(target)),
                ("entries", count(doc.journal.len())),
                ("undo", count(doc.history.len())),
                ("redo", count(doc.future.len())),
            ])
        }
        Err(e) => {
            doc.history.clear();
            doc.future.clear();
            string(format!("{target} does not read ({e}); history starts at this load"))
        }
    }
}
