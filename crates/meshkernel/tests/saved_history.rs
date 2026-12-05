//! A native document's history outlives the process: saving writes the
//! journal (arguments and replies) and the last undo and redo states beside
//! the file, and loading in a fresh store reads them back.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::{history_path, Documents, SAVED_UNDO};
use genos_meshkernel::primitives;

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("h", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn vertices(docs: &Documents) -> usize {
    docs.value("h").map_or(0, |m| m.model.vertices.len())
}

fn file(tag: &str) -> String {
    common::unique_temp_dir()
        .join(format!("{tag}.json"))
        .display()
        .to_string()
}

fn fresh_load(path: &str) -> (Documents, Value) {
    let mut docs = Documents::new();
    docs.open("h", genos_meshkernel::Mesh::default()).ok();
    let reply = go(
        &mut docs,
        &format!(r#"{{"command":"load","path":"{path}"}}"#),
    )
    .unwrap_or(Value::Null);
    (docs, reply)
}

const SUBDIVIDE: &str = r#"[{"command":"select_mode","mode":"face"},{"command":"select","by":"all"},{"command":"select_subdivide"}]"#;

#[test]
fn undo_and_the_journal_survive_a_restart() {
    let path = file("survive");
    let mut docs = Documents::new();
    docs.open("h", primitives::uv_sphere(1.0, 8, 6).unwrap_or_default())
        .ok();
    let cube = vertices(&docs);
    assert!(go(&mut docs, SUBDIVIDE).is_ok());
    let finer = vertices(&docs);
    assert!(finer > cube);
    let saved = go(
        &mut docs,
        &format!(r#"{{"command":"save","path":"{path}"}}"#),
    );
    let note = saved
        .as_ref()
        .ok()
        .and_then(|r| r.get("history"))
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        note.get("undo").and_then(Value::as_u64),
        Some(1),
        "{saved:?}"
    );
    drop(docs);

    let (mut docs, reply) = fresh_load(&path);
    assert_eq!(vertices(&docs), finer);
    assert_eq!(
        reply
            .get("history")
            .and_then(|h| h.get("undo"))
            .and_then(Value::as_u64),
        Some(1),
        "{reply:?}"
    );
    let journal = docs.journal("h").unwrap_or_default();
    let edit = journal
        .iter()
        .find(|e| e.commands.iter().any(|c| c == "select_subdivide"));
    let edit = edit.map_or_else(String::new, |e| e.requests.join(" "));
    assert!(
        edit.contains("select_subdivide") && edit.contains(r#""by":"all""#),
        "arguments are kept: {edit}"
    );
    assert_eq!(
        journal.last().map(|e| e.commands.clone()),
        Some(vec!["load".to_owned()]),
        "the load is the last entry"
    );
    assert!(docs.step("h", "agent", 1, false).is_ok());
    assert_eq!(
        vertices(&docs),
        cube,
        "undo after the restart takes back the edit before the save"
    );
    assert!(docs.step("h", "agent", 1, true).is_ok());
    assert_eq!(vertices(&docs), finer, "and redo brings it back");
}

#[test]
fn the_saved_undo_is_bounded() {
    let path = file("bounded");
    let mut docs = Documents::new();
    docs.open("h", primitives::uv_sphere(1.0, 8, 6).unwrap_or_default())
        .ok();
    for k in 0..u32::try_from(SAVED_UNDO).unwrap_or(8) + 3 {
        let step = format!(
            r#"[{{"command":"select_mode","mode":"vertex"}},{{"command":"select","by":"all"}},{{"command":"select_move","delta":[0.0,0.0,{}]}}]"#,
            0.01 * (f64::from(k) + 1.0)
        );
        assert!(go(&mut docs, &step).is_ok());
    }
    assert!(go(
        &mut docs,
        &format!(r#"{{"command":"save","path":"{path}"}}"#)
    )
    .is_ok());
    let (mut docs, reply) = fresh_load(&path);
    assert_eq!(
        reply
            .get("history")
            .and_then(|h| h.get("undo"))
            .and_then(Value::as_u64),
        u64::try_from(SAVED_UNDO).ok(),
        "{reply:?}"
    );
    assert!(docs.step("h", "agent", SAVED_UNDO + 5, false).is_ok());
    assert!(
        docs.step("h", "agent", 1, false).is_err(),
        "nothing older than the bound comes back"
    );
}

#[test]
fn a_damaged_or_missing_history_file_still_loads_the_document() {
    let path = file("damaged");
    let mut docs = Documents::new();
    docs.open("h", primitives::uv_sphere(1.0, 8, 6).unwrap_or_default())
        .ok();
    assert!(go(&mut docs, SUBDIVIDE).is_ok());
    assert!(go(
        &mut docs,
        &format!(r#"{{"command":"save","path":"{path}"}}"#)
    )
    .is_ok());
    std::fs::write(history_path(&path), "{not json").ok();
    let (mut docs, reply) = fresh_load(&path);
    let note = reply
        .get("history")
        .and_then(Value::as_str)
        .unwrap_or_default();
    assert!(note.contains("does not read"), "{reply:?}");
    assert!(vertices(&docs) > 50, "the document itself loads");
    assert!(
        docs.step("h", "agent", 1, false).is_err(),
        "no stale undo from a damaged file"
    );
    std::fs::remove_file(history_path(&path)).ok();
    let (_, reply) = fresh_load(&path);
    assert!(
        reply
            .get("history")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .contains("no saved history"),
        "{reply:?}"
    );
}
