//! Light edits: the kind records what a command changes, and the undo step
//! keeps only that. A toy document: a row of numbers, where `set` is light
//! and `grow` is not, and a `note` that is light but no undo step of its own
//! (as a selection is).

use std::collections::BTreeMap;

use genos_docstore::{Editable, Store};
use genos_json::{parse, Value};

#[derive(Clone, Debug, PartialEq)]
struct Row {
    cells: Vec<i64>,
    /// Kept in a delta at [`NOTE`].
    note: i64,
    /// The first value of each cell `set` changed while recording.
    recording: Option<BTreeMap<usize, i64>>,
}

/// The delta key of the note.
const NOTE: usize = usize::MAX;

impl Row {
    fn slot(&mut self, at: usize) -> &mut i64 {
        if at == NOTE {
            &mut self.note
        } else {
            &mut self.cells[at]
        }
    }
}

impl Editable for Row {
    const KIND: &'static str = "row";
    type Delta = Vec<(usize, i64)>;

    fn run(&mut self, command: &Value) -> Result<(String, Value), String> {
        let name = command.get("command").and_then(Value::as_str).ok_or("a command needs command")?;
        match name {
            "set" => {
                let at = command.get("at").and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok()).ok_or("set needs at")?;
                let to = command.get("to").and_then(Value::as_i64).ok_or("set needs to")?;
                let cell = self.cells.get_mut(at).ok_or("no such cell")?;
                let was = std::mem::replace(cell, to);
                if let Some(rec) = self.recording.as_mut() {
                    rec.entry(at).or_insert(was);
                }
                Ok((name.into(), Value::Null))
            }
            "note" => {
                let to = command.get("to").and_then(Value::as_i64).ok_or("note needs to")?;
                let was = std::mem::replace(&mut self.note, to);
                if let Some(rec) = self.recording.as_mut() {
                    rec.entry(NOTE).or_insert(was);
                }
                Ok((name.into(), Value::Null))
            }
            "grow" => {
                self.cells.push(0);
                Ok((name.into(), Value::Null))
            }
            "read" => Ok((name.into(), Value::Null)),
            other => Err(format!("{other} is not a command")),
        }
    }

    fn light(&self, command: &Value) -> bool {
        matches!(command.get("command").and_then(Value::as_str), Some("set" | "note" | "read"))
    }

    fn begin_record(&mut self) {
        self.recording = Some(BTreeMap::new());
    }

    fn end_record(&mut self) -> Option<Self::Delta> {
        let rec = self.recording.take()?;
        let changed: Vec<(usize, i64)> = rec.into_iter().filter(|(at, was)| *self.slot(*at) != *was).collect();
        (!changed.is_empty()).then_some(changed)
    }

    fn swap(&mut self, delta: Self::Delta) -> Self::Delta {
        delta.into_iter().map(|(at, v)| (at, std::mem::replace(self.slot(at), v))).collect()
    }

    fn undoable_delta(delta: &Self::Delta) -> bool {
        delta.iter().any(|(at, _)| *at != NOTE)
    }

    fn fold(older: &mut Self::Delta, newer: Self::Delta) {
        for (at, was) in newer {
            if !older.iter().any(|(o, _)| *o == at) {
                older.push((at, was));
            }
        }
    }
}

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn set(at: usize, to: i64) -> Value {
    json(&format!(r#"{{"command":"set","at":{at},"to":{to}}}"#))
}

fn cells(store: &Store<Row>) -> Vec<i64> {
    store.value("r").map_or_else(|_| Vec::new(), |r| r.cells.clone())
}

fn opened() -> Store<Row> {
    let mut store = Store::new();
    store.open("r", Row { cells: vec![0; 4], note: 0, recording: None }).ok();
    store
}

#[test]
fn a_light_edit_undoes_and_redoes_exactly_and_a_read_records_nothing() {
    let mut store = opened();
    store.execute("r", "agent", &json(r#"{"command":"read"}"#), None).ok();
    assert_eq!(store.revision("r"), Ok(1), "a light read moves nothing");
    store.execute("r", "agent", &Value::Array(vec![set(1, 5), set(1, 7), set(2, 3)]), None).ok();
    store.execute("r", "agent", &set(0, 9), None).ok();
    assert_eq!((cells(&store), store.revision("r")), (vec![9, 7, 3, 0], Ok(3)));
    store.undo("r", "agent").ok();
    assert_eq!(cells(&store), vec![0, 7, 3, 0]);
    store.undo("r", "agent").ok();
    assert_eq!(cells(&store), vec![0, 0, 0, 0]);
    store.step("r", "agent", 2, true).ok();
    assert_eq!(cells(&store), vec![9, 7, 3, 0]);
    store.execute("r", "agent", &set(3, 3), None).ok();
    store.execute("r", "agent", &set(3, 3), None).ok();
    assert_eq!(store.revision("r"), Ok(7), "setting a cell to its own value is no edit");
}

#[test]
fn a_refused_light_list_puts_the_recorded_values_back() {
    let mut store = opened();
    let list = Value::Array(vec![set(0, 1), set(1, 2), set(9, 3)]);
    let err = store.execute("r", "agent", &list, None).err().unwrap_or_default();
    assert!(err.contains("command 3 (set)") && err.contains("nothing changed"), "{err}");
    assert_eq!((cells(&store), store.revision("r")), (vec![0; 4], Ok(1)));
}

#[test]
fn whole_steps_and_light_steps_undo_in_order() {
    let mut store = opened();
    store.execute("r", "agent", &set(0, 1), None).ok();
    store.execute("r", "agent", &Value::Array(vec![json(r#"{"command":"grow"}"#), set(4, 4)]), None).ok();
    store.execute("r", "agent", &set(4, 8), None).ok();
    assert_eq!(cells(&store), vec![1, 0, 0, 0, 8]);
    store.step("r", "agent", 2, false).ok();
    assert_eq!(cells(&store), vec![1, 0, 0, 0]);
    store.step("r", "agent", 2, true).ok();
    assert_eq!(cells(&store), vec![1, 0, 0, 0, 8]);
    store.step("r", "agent", 3, false).ok();
    assert_eq!(cells(&store), vec![0; 4]);
}

fn note(store: &Store<Row>) -> i64 {
    store.value("r").map_or(-1, |r| r.note)
}

/// A note is journaled but is no undo step: undo takes it back with the edit
/// before it, as a whole copy of the row would.
#[test]
fn a_change_that_is_no_undo_step_goes_back_with_the_edit_before_it() {
    let mut store = opened();
    store.execute("r", "agent", &json(r#"{"command":"note","to":4}"#), None).ok();
    assert_eq!((note(&store), store.revision("r")), (4, Ok(2)), "journaled, and nothing to fold into");
    store.execute("r", "agent", &set(1, 5), None).ok();
    store.execute("r", "agent", &json(r#"{"command":"note","to":6}"#), None).ok();
    store.execute("r", "agent", &json(r#"{"command":"note","to":7}"#), None).ok();
    store.execute("r", "agent", &set(2, 3), None).ok();
    assert_eq!((cells(&store), note(&store), store.revision("r")), (vec![0, 5, 3, 0], 7, Ok(6)));
    store.undo("r", "agent").ok();
    assert_eq!((cells(&store), note(&store)), (vec![0, 5, 0, 0], 7));
    store.undo("r", "agent").ok();
    assert_eq!((cells(&store), note(&store)), (vec![0; 4], 4), "the notes went back with the set before them");
    let undone = store.undo("r", "agent");
    assert!(undone.is_err(), "the first note was no step: {undone:?}");
    store.step("r", "agent", 2, true).ok();
    assert_eq!((cells(&store), note(&store)), (vec![0, 5, 3, 0], 7));
}
