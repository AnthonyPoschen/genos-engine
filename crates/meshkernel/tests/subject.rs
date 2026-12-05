//! One subject per model: a region built on a reference that is not the
//! subject's primary reference is flagged, age and wear details are marked
//! for the late layer, and the record survives a save.

mod common;

use genos_json::{parse, Value};
use genos_meshkernel::document::Documents;
use genos_meshkernel::{primitives, Mesh};

fn go(docs: &mut Documents, text: &str) -> Result<Value, String> {
    docs.execute("g", "agent", &parse(text).unwrap_or(Value::Null), None)
}

fn open() -> Documents {
    let mut docs = Documents::new();
    docs.open("g", primitives::uv_sphere(0.5, 16, 8).unwrap_or_default())
        .ok();
    docs
}

const SUBJECT: &str = r#"{"command":"subject_set","age":"20-25","build":"slim","primary_ref":"refs/subject-a/front.png, refs/subject-a/side.png","source":"NARA","licence":"public domain"}"#;

fn region(reference: &str, extra: &str) -> String {
    format!(
        r#"{{"command":"region_set","name":"r","center":[0,0,0],"radius":0.1,"reference":"{reference}","details":["lip border","forehead wrinkles"]{extra}}}"#
    )
}

#[test]
fn without_a_subject_nothing_is_flagged() {
    let mut docs = open();
    let reply = go(&mut docs, &region("x/other.png", "")).unwrap_or(Value::Null);
    assert!(
        reply.get("reference_is_primary").is_none() && reply.get("warning").is_none(),
        "{reply:?}"
    );
}

#[test]
fn a_subject_needs_an_age_and_a_primary_reference() {
    let mut docs = open();
    assert!(go(&mut docs, r#"{"command":"subject_set","age":"22"}"#).is_err());
    assert!(go(
        &mut docs,
        r#"{"command":"subject_set","primary_ref":"a.png"}"#
    )
    .is_err());
    assert!(go(&mut docs, SUBJECT).is_ok());
}

#[test]
fn a_secondary_reference_is_flagged_until_acknowledged_as_structure_only() {
    let mut docs = open();
    assert!(go(&mut docs, SUBJECT).is_ok());
    let primary =
        go(&mut docs, &region("/abs/refs/subject-a/front.png", "")).unwrap_or(Value::Null);
    assert_eq!(
        primary.get("reference_is_primary").and_then(Value::as_bool),
        Some(true),
        "{primary:?}"
    );
    assert!(primary.get("warning").is_none());
    let other = go(&mut docs, &region("/abs/refs/older-man.jpg", "")).unwrap_or(Value::Null);
    assert_eq!(
        other.get("reference_is_primary").and_then(Value::as_bool),
        Some(false)
    );
    assert!(
        other
            .get("warning")
            .and_then(Value::as_str)
            .is_some_and(|w| w.contains("primary")),
        "{other:?}"
    );
    let ack = go(
        &mut docs,
        &region("/abs/refs/older-man.jpg", r#","structure_only":true"#),
    )
    .unwrap_or(Value::Null);
    assert!(ack.get("warning").is_none(), "{ack:?}");
}

#[test]
fn age_and_wear_details_are_marked_for_the_late_layer() {
    let mut docs = open();
    let reply = go(&mut docs, &region("x.png", "")).unwrap_or(Value::Null);
    let late: Vec<&str> = reply
        .get("late_layer")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).collect());
    assert_eq!(late, vec!["forehead wrinkles"], "{reply:?}");
}

#[test]
fn the_subject_survives_a_save() {
    let mut docs = open();
    assert!(go(&mut docs, SUBJECT).is_ok());
    let path = common::unique_temp_dir().join(format!("genos-subject-{}.json", std::process::id()));
    assert!(go(
        &mut docs,
        &format!(r#"{{"command":"save","path":"{}"}}"#, path.display())
    )
    .is_ok());
    let mesh =
        Mesh::load_text(&std::fs::read_to_string(&path).unwrap_or_default()).unwrap_or_default();
    let subject = mesh.subject.unwrap_or_default();
    assert_eq!(subject.age, "20-25");
    assert!(subject.primary_ref.contains("side.png"));
    assert_eq!(subject.licence, "public domain");
}
