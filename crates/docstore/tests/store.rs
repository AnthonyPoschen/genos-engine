//! The store's rules, on a toy document: a number that commands add to.

use genos_docstore::{Editable, Store, BATCH, HISTORY};
use genos_json::{parse, Value};

#[derive(Clone, Debug, PartialEq)]
struct Tally(i64);

impl Editable for Tally {
    const KIND: &'static str = "tally";
    type Delta = ();

    fn run(&mut self, command: &Value) -> Result<(String, Value), String> {
        let name = command.get("command").and_then(Value::as_str).ok_or("a command needs command")?;
        match name {
            "add" => {
                self.0 += command.get("by").and_then(Value::as_i64).ok_or("add needs by")?;
                Ok((name.into(), Value::Null))
            }
            "read" => Ok((name.into(), Value::Null)),
            other => Err(format!("{other} is not a command")),
        }
    }
}

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn add(by: i64) -> Value {
    json(&format!(r#"{{"command":"add","by":{by}}}"#))
}

fn opened() -> Store<Tally> {
    let mut store = Store::new();
    store.open("t", Tally(0)).ok();
    store
}

#[test]
fn an_edit_moves_the_revision_once_and_a_read_does_not_move_it() {
    let mut store = opened();
    store.execute("t", "agent", &json(r#"{"command":"read"}"#), None).ok();
    assert_eq!(store.revision("t"), Ok(1));
    store.execute("t", "agent", &add(5), None).ok();
    assert_eq!((store.revision("t"), store.value("t").map(|t| t.0)), (Ok(2), Ok(5)));
    let journal = store.journal("t").unwrap_or_default();
    assert_eq!((journal.len(), journal[0].before, journal[0].after), (1, 1, 2));
}

#[test]
fn a_list_is_one_edit_and_a_refusal_puts_everything_back() {
    let mut store = opened();
    let batch = Value::Array(vec![add(1), add(2), json(r#"{"command":"nope"}"#)]);
    let err = store.execute("t", "agent", &batch, None).err().unwrap_or_default();
    assert!(err.contains("command 3 (nope)") && err.contains("nothing changed"), "{err}");
    assert_eq!((store.revision("t"), store.value("t").map(|t| t.0)), (Ok(1), Ok(0)));
    store.execute("t", "agent", &Value::Array(vec![add(1), add(2)]), None).ok();
    assert_eq!((store.revision("t"), store.value("t").map(|t| t.0)), (Ok(2), Ok(3)));
}

#[test]
fn a_stale_expectation_is_refused_with_the_current_revision() {
    let mut store = opened();
    store.execute("t", "agent", &add(1), None).ok();
    let err = store.execute("t", "agent", &add(1), Some(1)).err().unwrap_or_default();
    assert!(err.contains("revision 2, not 1"), "{err}");
    assert!(store.execute("t", "agent", &add(1), Some(2)).is_ok());
}

#[test]
fn undo_is_exact_journaled_and_as_deep_as_the_history() {
    let mut store = opened();
    for _ in 0..HISTORY + 5 {
        store.execute("t", "agent", &add(1), None).ok();
    }
    let mut undone = 0;
    while store.undo("t", "agent").is_ok() {
        undone += 1;
    }
    assert_eq!(undone, HISTORY);
    assert_eq!(store.value("t").map(|t| t.0), Ok(5));
    assert_eq!(store.undo("t", "agent"), Err("nothing to undo".to_string()));
    let last = store.journal("t").unwrap_or_default().pop().map(|e| e.commands);
    assert_eq!(last, Some(vec!["undo".to_string()]));
}

#[test]
fn names_are_unique_and_a_missing_one_names_the_kind() {
    let mut store = opened();
    assert!(store.open("t", Tally(1)).is_err());
    assert!(store.open("", Tally(1)).is_err());
    assert_eq!(store.names(), vec!["t".to_string()]);
    assert_eq!(store.close("t"), Ok(()));
    assert_eq!(store.close("t"), Err("t is not an open tally".to_string()));
    assert!(store.execute("t", "agent", &add(1), None).err().unwrap_or_default().contains("not an open tally"));
}

#[test]
fn an_empty_list_and_an_over_long_one_are_refused() {
    let mut store = opened();
    assert!(store.execute("t", "agent", &Value::Array(Vec::new()), None).is_err());
    let long = Value::Array(vec![add(1); BATCH + 1]);
    assert!(store.execute("t", "agent", &long, None).is_err());
    assert_eq!(store.revision("t"), Ok(1));
}

#[test]
fn steps_go_back_and_redo_comes_forward_until_a_new_edit() {
    let mut store = opened();
    for _ in 0..4 {
        store.execute("t", "agent", &add(1), None).ok();
    }
    let back = store.step("t", "agent", 3, false).unwrap_or(Value::Null);
    assert_eq!(back.get("steps").and_then(Value::as_u64), Some(3));
    assert_eq!(back.get("redo_left").and_then(Value::as_u64), Some(3));
    assert_eq!(store.value("t").map(|t| t.0), Ok(1));
    assert!(store.step("t", "agent", 2, true).is_ok());
    assert_eq!(store.value("t").map(|t| t.0), Ok(3));
    store.execute("t", "agent", &add(10), None).ok();
    assert_eq!(store.step("t", "agent", 1, true), Err("nothing to redo".to_string()));
    assert!(store.step("t", "agent", 0, false).is_err());
}
