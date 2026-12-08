//! Brush strokes are light edits: the undo step keeps the vertices and mask
//! values a stroke changed, not a copy of the sculpt level. Undo and redo
//! stay exact, bit for bit, on a dense level.

use genos_json::{parse, Value};
use genos_meshkernel::document::{starting_mesh, Documents};
use genos_meshkernel::Mesh;

fn json(text: &str) -> Value {
    parse(text).unwrap_or(Value::Null)
}

fn run(docs: &mut Documents, command: &str) -> Result<Value, String> {
    docs.execute("s", "agent", &json(command), None)
}

/// A sphere with a three-level sculpt level: about 98k faces.
fn opened() -> Documents {
    let mut docs = Documents::new();
    let mesh = starting_mesh(&json(r#"{"primitive":{"kind":"uv_sphere","radius":1,"segments":48,"rings":32}}"#)).unwrap_or_default();
    docs.open("s", mesh).ok();
    run(&mut docs, r#"{"command":"multires_add","levels":3}"#).ok();
    docs
}

/// Every vertex id with its position's bits, and every mask value's bits.
type Bits = (Vec<(u64, [u64; 3])>, Vec<(u64, u64)>);

/// Every vertex id and position, and the mask, as bits.
fn bits(docs: &Documents) -> Bits {
    let mesh = docs.value("s").cloned().unwrap_or_else(|_| Mesh::new());
    (
        mesh.model.vertices.iter().map(|(id, p)| (*id, p.map(f64::to_bits))).collect(),
        mesh.mask.iter().map(|(id, v)| (*id, v.to_bits())).collect(),
    )
}

/// One stroke of each kind, some mirrored, one projected along a view.
fn strokes() -> Vec<String> {
    let kinds = [
        ("draw", "0.004"),
        ("inflate", "0.004"),
        ("smooth", "2.5"),
        ("clay", "0.004"),
        ("clay_strips", "0.004"),
        ("flatten", "0.01"),
        ("crease", "0.004"),
        ("pinch", "0.01"),
        ("grab", "1"),
        ("taubin", "0.5"),
        ("relax", "0.5"),
        ("mask", "0.7"),
    ];
    kinds
        .iter()
        .enumerate()
        .map(|(at, (kind, strength))| {
            let y = 0.9 - 0.15 * f64::from(u32::try_from(at).unwrap_or(0));
            let extra = match at % 3 {
                0 => r#","mirror":"x""#,
                1 => r#","project":{"yaw":30,"pitch":10}"#,
                _ => "",
            };
            format!(
                r#"{{"command":"brush_stroke","kind":"{kind}","path":[[0.3,{y},0.9],[0.45,{y},0.85],[0.6,{y},0.75]],"radius":0.12,"strength":{strength},"seed":{at},"jitter":0.2,"delta":[0,0.03,0.01]{extra}}}"#
            )
        })
        .collect()
}

#[test]
fn strokes_on_a_dense_level_undo_and_redo_bit_for_bit() {
    let mut docs = opened();
    let faces = docs.value("s").map_or(0, |m| m.model.faces.len());
    assert!(faces > 90_000, "{faces} faces");
    let start = bits(&docs);
    let mut after = Vec::new();
    for stroke in strokes() {
        let reply = run(&mut docs, &stroke);
        assert!(reply.as_ref().is_ok_and(|r| r.get("touched").and_then(Value::as_u64).unwrap_or(0) > 0), "{stroke}: {reply:?}");
        after.push(bits(&docs));
    }
    assert_ne!(after[after.len() - 1], start, "the strokes moved something");
    for at in (0..after.len()).rev() {
        assert_eq!(bits(&docs), after[at], "before undo {at}");
        docs.undo("s", "agent").ok();
    }
    assert_eq!(bits(&docs), start, "every stroke undone");
    let count = after.len();
    let redone = docs.step("s", "agent", count, true).unwrap_or(Value::Null);
    assert_eq!(redone.get("steps").and_then(Value::as_u64), u64::try_from(count).ok());
    assert_eq!(bits(&docs), after[count - 1], "every stroke redone");
}

/// After an undo, the brush index the store kept follows the vertices back:
/// the next stroke gives what a fresh document gives without the undone one.
#[test]
fn a_stroke_after_an_undo_matches_a_document_that_never_made_the_undone_one() {
    let all = strokes();
    let mut undone = opened();
    for stroke in &all[..3] {
        run(&mut undone, stroke).ok();
    }
    undone.undo("s", "agent").ok();
    run(&mut undone, &all[4]).ok();
    let mut fresh = opened();
    for stroke in [&all[0], &all[1], &all[4]] {
        run(&mut fresh, stroke).ok();
    }
    assert_eq!(bits(&undone), bits(&fresh));
    assert!(undone.value("s").ok() == fresh.value("s").ok(), "the whole documents match");
}

/// A refused stroke in a list puts back the strokes before it in that list.
#[test]
fn a_refused_list_of_strokes_changes_nothing() {
    let mut docs = opened();
    let start = (bits(&docs), docs.revision("s"));
    let all = strokes();
    let bad = r#"{"command":"brush_stroke","kind":"draw","path":[[0,1,0]],"radius":-1}"#;
    let list = format!("[{},{},{bad}]", all[0], all[3]);
    let err = run(&mut docs, &list).err().unwrap_or_default();
    assert!(err.contains("command 3") && err.contains("nothing changed"), "{err}");
    assert_eq!((bits(&docs), docs.revision("s")), start);
}

/// A save keeps the strokes' deltas in the history file; loading it back
/// undoes them exactly.
#[test]
fn saved_stroke_history_undoes_after_a_load() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("genos-sculpt-undo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok();
    let path = dir.join("s.gmesh");
    let mut docs = opened();
    let start = bits(&docs);
    for stroke in &strokes()[..3] {
        run(&mut docs, stroke).ok();
    }
    let save = format!(r#"{{"command":"save","path":"{}"}}"#, path.display());
    let reply = run(&mut docs, &save).unwrap_or(Value::Null);
    let history = reply.get("history").cloned().unwrap_or(Value::Null);
    assert_eq!(history.get("undo").and_then(Value::as_u64), Some(4), "{history:?}");
    let mut again = Documents::new();
    again.open("s", Mesh::new()).ok();
    let load = format!(r#"{{"command":"load","path":"{}"}}"#, path.display());
    again.execute("s", "agent", &json(&load), None).ok();
    assert_eq!(bits(&again), bits(&docs));
    again.step("s", "agent", 3, false).ok();
    assert_eq!(bits(&again), start);
    std::fs::remove_dir_all(&dir).ok();
}
