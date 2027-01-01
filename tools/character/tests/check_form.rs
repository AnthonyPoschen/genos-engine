use genos_character::{document::execute, Result};
use serde_json::{json, Value};
use std::{path::Path, process::Command};
fn gate(doc: &Path, args: &[&str], expected: i32) -> Result<String> {
    let out = Command::new(env!("CARGO_BIN_EXE_check-form"))
        .arg(doc)
        .args(["--surface", "body"])
        .args(args)
        .output()?;
    assert_eq!(out.status.code(), Some(expected), "{out:?}");
    Ok(String::from_utf8(out.stdout)?)
}
fn sphere(name: &str, radius: f64, x: f64) -> Value {
    json!({"command":"add_primitive","part":name,"at":[x,0,0],"primitive":{"kind":"uv_sphere","radius":radius,"segments":32,"rings":16}})
}
fn model(dir: &Path, mut extra: Vec<Value>) -> Result<std::path::PathBuf> {
    let path = dir.join("figure.gmesh");
    extra.insert(0, sphere("body", 0.2, 0.));
    extra.push(json!({"command":"save","path":path}));
    execute(&path, &json!(extra), None)?;
    Ok(path)
}
#[test]
fn detached_child() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = model(
        tmp.path(),
        vec![
            json!({"command":"select_duplicate"}),
            json!({"command":"select_separate","name":"shell","parent":"body"}),
            json!({"command":"select_shrink_fatten","distance":0.01}),
        ],
    )?;
    assert!(gate(&path, &[], 1)?.contains("islands 2"));
    gate(&path, &["--separate", "shell"], 0)?;
    Ok(())
}
#[test]
fn gap_threshold() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = model(tmp.path(), vec![sphere("outer", 0.205, 0.)])?;
    for (mm, code) in [("6", 0), ("2", 1)] {
        gate(
            &path,
            &["--contact", "outer:body", "--max-gap-mm", mm],
            code,
        )?;
    }
    Ok(())
}
#[test]
fn empty_contact_is_not_evidence() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = model(tmp.path(), vec![sphere("outer", 0.2, 2.)])?;
    assert!(
        gate(&path, &["--contact", "outer:body", "--max-gap-mm", "2"], 1)?.contains("judged 0")
    );
    Ok(())
}
#[test]
fn missing_credits() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = model(tmp.path(), vec![])?;
    gate(&path, &[], 0)?;
    gate(&path, &["--references"], 1)?;
    Ok(())
}
