#![allow(
    clippy::panic,
    reason = "a fixture that cannot be built has nothing to assert"
)]
//! A part seam is one ring that two sides share: edits through either side
//! move it, it saves with the document, and check reports it once broken.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::part_seams::ROOT;
use genos_meshkernel::{primitives, Mesh};

fn go(docs: &mut Documents, text: &str) -> Value {
    match docs.execute("s", "agent", &parse(text).unwrap_or(Value::Null), None) {
        Ok(v) => v.get("reply").cloned().unwrap_or(v),
        Err(e) => panic!("{text}: {e}"),
    }
}

fn mesh_of(docs: &mut Documents) -> Mesh {
    let path = common::unique_temp_dir().join(format!(
        "genos-seam-{}-{:?}.json",
        std::process::id(),
        std::thread::current().id()
    ));
    go(
        docs,
        &format!(r#"{{"command":"save","path":"{}"}}"#, path.display()),
    );
    Mesh::load_text(&std::fs::read_to_string(&path).unwrap_or_default()).unwrap_or_default()
}

/// A sphere with a `cap` part above one latitude row, and that row.
fn capped() -> (Mesh, Vec<u64>) {
    let mut mesh = primitives::uv_sphere(0.5, 16, 12).unwrap_or_default();
    let mut ys: Vec<f64> = mesh.model.vertices.values().map(|p| p[1]).collect();
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let level = ys[ys.len() - 4];
    let cap: Vec<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| p[1] > level - 1e-9)
        .map(|(v, _)| *v)
        .collect();
    let mut ring: Vec<u64> = mesh
        .model
        .vertices
        .iter()
        .filter(|(_, p)| (p[1] - level).abs() < 1e-9)
        .map(|(v, _)| *v)
        .collect();
    if let Err(e) = mesh.add_part("cap", None, &cap, &[]) {
        panic!("{e}");
    }
    ring.reverse();
    (mesh, ring)
}

fn ids_json(ids: &[u64]) -> String {
    format!(
        "[{}]",
        ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",")
    )
}

#[test]
fn an_edit_through_either_side_moves_the_one_ring_and_the_seam_stays_whole() {
    let (mesh, ring) = capped();
    let mut docs = Documents::new();
    docs.open("s", mesh).ok();
    let added = go(
        &mut docs,
        &format!(
            r#"{{"command":"seam_add","name":"neck","a":"cap","ring":{}}}"#,
            ids_json(&ring)
        ),
    );
    assert_eq!(
        added.get("ring").and_then(Value::as_f64),
        Some(16.0),
        "{added:?}"
    );
    let check = go(&mut docs, r#"{"command":"check"}"#);
    assert!(
        check.get("part_seams").is_some(),
        "check lists the seams: {check:?}"
    );
    let before = mesh_of(&mut docs);
    go(
        &mut docs,
        r#"{"command":"select","by":"part","name":"cap"}"#,
    );
    go(&mut docs, r#"{"command":"select_move","delta":[0,0.1,0]}"#);
    let after_cap = mesh_of(&mut docs);
    go(&mut docs, r#"{"command":"seam_select","name":"neck"}"#);
    go(&mut docs, r#"{"command":"select_move","delta":[0.05,0,0]}"#);
    let after_root = mesh_of(&mut docs);
    for v in &ring {
        let (p0, p1, p2) = (
            before.model.vertices[v],
            after_cap.model.vertices[v],
            after_root.model.vertices[v],
        );
        assert!(
            (p1[1] - p0[1] - 0.1).abs() < 1e-9,
            "the cap edit moved ring vertex {v}"
        );
        assert!(
            (p2[0] - p1[0] - 0.05).abs() < 1e-9,
            "the root-side edit moved ring vertex {v}"
        );
    }
    let report = go(&mut docs, r#"{"command":"seam_check"}"#);
    assert_eq!(
        report.get("ok").and_then(Value::as_bool),
        Some(true),
        "{report:?}"
    );
    assert_eq!(
        after_root.part_seams["neck"].sides,
        ["cap".to_string(), ROOT.to_string()]
    );
}

#[test]
fn a_seam_saves_with_the_document_and_follows_a_rename() {
    let (mut mesh, ring) = capped();
    if let Err(e) = mesh.add_part_seam("neck", "cap", ROOT, &ring) {
        panic!("{e}");
    }
    let back = Mesh::load_text(&mesh.save_text()).unwrap_or_default();
    assert_eq!(back.part_seams, mesh.part_seams);
    let mut renamed = back;
    if let Err(e) = renamed.rename_part("cap", "head") {
        panic!("{e}");
    }
    assert_eq!(renamed.part_seams["neck"].sides[0], "head");
    assert!(
        renamed.seam_faults().is_empty(),
        "{:?}",
        renamed.seam_faults()
    );
}

#[test]
fn check_reports_a_mismatched_an_open_and_a_broken_seam() {
    let (mut base, ring) = capped();
    if let Err(e) = base.add_part_seam("neck", "cap", ROOT, &ring) {
        panic!("{e}");
    }
    assert_eq!(base.seam_faults(), Vec::new());
    let kinds = |m: &Mesh| m.seam_faults().iter().map(|f| f.kind).collect::<Vec<_>>();

    let mut lost = base.clone();
    if let Some(p) = lost.parts.get_mut("cap") {
        p.vertices.remove(&ring[0]);
    }
    assert!(
        kinds(&lost).contains(&"mismatched"),
        "a side dropped a ring vertex: {:?}",
        lost.seam_faults()
    );

    let mut open = base.clone();
    let below: Vec<u64> = open
        .model
        .faces
        .iter()
        .filter(|(_, c)| {
            c.contains(&ring[0]) && c.iter().any(|v| !open.parts["cap"].vertices.contains(v))
        })
        .map(|(f, _)| *f)
        .collect();
    if let Err(e) = open.delete_faces(&below) {
        panic!("{e}");
    }
    assert!(kinds(&open).contains(&"open"), "{:?}", open.seam_faults());
    assert_eq!(
        kinds(&open).iter().filter(|k| **k == "open").count(),
        1,
        "one summary line per open seam: {:?}",
        open.seam_faults()
    );
    let mut cut = base.clone();
    let ring_faces: Vec<u64> = cut
        .model
        .faces
        .iter()
        .filter(|(_, c)| {
            c.iter().any(|v| ring.contains(v))
                && c.iter().any(|v| !cut.parts["cap"].vertices.contains(v))
        })
        .map(|(f, _)| *f)
        .collect();
    if let Err(e) = cut.delete_faces(&ring_faces) {
        panic!("{e}");
    }
    let summary: Vec<String> = cut
        .seam_faults()
        .into_iter()
        .filter(|f| f.kind == "open")
        .map(|f| f.detail)
        .collect();
    assert_eq!(
        summary,
        vec![
            "16 of 16 ring edges have a face on one side only (the other side is not built yet)"
                .to_string()
        ]
    );
    let mut waiting = Documents::new();
    waiting.open("s", open).ok();
    let check = go(&mut waiting, r#"{"command":"check"}"#);
    let seams_ok = go(&mut waiting, r#"{"command":"seam_check"}"#);
    assert_eq!(
        seams_ok.get("ok").and_then(Value::as_bool),
        Some(true),
        "an open seam waits for its other side: {check:?}"
    );

    let mut broken = base.clone();
    let around: Vec<u64> = broken
        .model
        .faces
        .iter()
        .filter(|(_, c)| c.contains(&ring[3]))
        .map(|(f, _)| *f)
        .collect();
    if let Err(e) = broken.delete_faces(&around) {
        panic!("{e}");
    }
    assert!(
        kinds(&broken).contains(&"broken"),
        "a ring vertex is gone: {:?}",
        broken.seam_faults()
    );

    let mut orphan = base.clone();
    if let Err(e) = orphan.remove_part("cap") {
        panic!("{e}");
    }
    assert!(orphan
        .seam_faults()
        .iter()
        .any(|f| f.kind == "broken" && f.detail.contains("cap")));

    let mut docs = Documents::new();
    docs.open("s", lost).ok();
    let check = go(&mut docs, r#"{"command":"check"}"#);
    assert_eq!(
        check.get("ok").and_then(Value::as_bool),
        Some(false),
        "check fails on a bad seam: {check:?}"
    );
}

#[test]
fn a_ring_that_is_not_one_closed_loop_is_refused() {
    let (mut mesh, ring) = capped();
    let err = mesh
        .add_part_seam("neck", "cap", ROOT, &ring[..10])
        .err()
        .unwrap_or_default();
    assert!(err.contains("not one closed edge loop"), "{err}");
    let err = mesh
        .add_part_seam("neck", "cap", "cap", &ring)
        .err()
        .unwrap_or_default();
    assert!(err.contains("two different sides"), "{err}");
    assert!(mesh.part_seams.is_empty());
}
