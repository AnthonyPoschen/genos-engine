use genos_character::Result;
use serde_json::{json, Value};
use std::{fs, process::Command};
#[test]
fn mirror_moves_matching_skin_only_and_reports_unpaired_points() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let body = dir.path().join("body.json");
    let kit = dir.path().join("kit.json");
    let input = json!({"mesh":{"vertices":[[1,1.,0.,0.],[2,-1.0002,0.,0.],[3,0.00001,0.,1.],[4,2.,0.,0.]]}});
    fs::write(&body, serde_json::to_vec(&input)?)?;
    fs::write(
        &kit,
        serde_json::to_vec(&json!({"mesh":{"vertices":[[8,1.,0.,0.],[9,1.01,0.,0.]]}}))?,
    )?;
    let out = Command::new(env!("CARGO_BIN_EXE_soldier-skel3-symmetrize"))
        .arg(&body)
        .arg("--dressed")
        .arg(&kit)
        .output()?;
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8(out.stdout)?.contains("FAIL vertex 4"));
    let changed: Value = serde_json::from_slice(&fs::read(body)?)?;
    let gear: Value = serde_json::from_slice(&fs::read(kit)?)?;
    assert_eq!(
        changed["mesh"]["vertices"],
        json!([
            [1, 1.0001, 0., 0.],
            [2, -1.0001, 0., 0.],
            [3, 0., 0., 1.],
            [4, 2., 0., 0.]
        ])
    );
    assert_eq!(
        gear["mesh"]["vertices"],
        json!([[8, 1.0001, 0., 0.], [9, 1.01, 0., 0.]])
    );
    Ok(())
}
#[test]
fn neck_pass_closes_gaps_but_keeps_rigid_kit() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let doc = dir.path().join("fixture.json");
    let initial = json!([["neck_1", 0.4], ["head", 0.6]]);
    let input = json!({"mesh":{"vertices":[[1,0.,1.55,0.04],[2,0.,1.55,0.04]],"faces":[],"parts":[{"name":"helmet_shell","vertices":[2]}],"weights":[[1,initial],[2,initial]]}});
    fs::write(&doc, serde_json::to_vec(&input)?)?;
    let out = Command::new(env!("CARGO_BIN_EXE_soldier-skel3-neck-weights"))
        .arg(&doc)
        .args(["--knots", "1.46,1.55,1.65,1.78"])
        .env("NECK_KNOTS", "bad")
        .output()?;
    assert!(out.status.success(), "{out:?}");
    let result: Value = serde_json::from_slice(&fs::read(doc)?)?;
    assert_eq!(
        result["mesh"]["weights"],
        json!([[1, [["neck_1", 1.0]]], [2, initial]])
    );
    Ok(())
}
