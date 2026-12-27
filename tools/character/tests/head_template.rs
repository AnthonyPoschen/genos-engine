//! Exercise the authoring commands without changing the compiled head or any assets.
use genos_character::{document, Result};
use serde_json::{json, Value};
use std::{fs, path::Path, process::Command};
#[test]
fn cage_matches_template_and_ear_controls_are_live() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("cage.json");
    let input = dir.path().join("measurements.json");
    let mut controls: Value =
        serde_json::from_str(include_str!("../head_template/measurements.json"))?;
    let generate = |controls: &Value| -> Result<Value> {
        fs::write(&input, serde_json::to_vec(controls)?)?;
        let result = Command::new(env!("CARGO_BIN_EXE_character-fit"))
            .arg("design")
            .arg(&out)
            .arg("--measurements")
            .arg(&input)
            .output()?;
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        Ok(serde_json::from_slice(&fs::read(&out)?)?)
    };
    let cage = generate(&controls)?;
    let expected: Value = serde_json::from_str(include_str!(
        "../../../crates/meshkernel/src/templates/head_cage.json"
    ))?;
    assert_eq!(cage, expected);
    controls["ear_widen"] = json!(1.);
    let slim = generate(&controls)?;
    assert_ne!(cage["ear_rings"], slim["ear_rings"]);
    assert_eq!(cage["eye_r1"], slim["eye_r1"]);
    Ok(())
}
#[test]
fn head_passes_ear_relief_lid_and_fold_checks() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("head.json");
    document::batch(
        &path,
        &[
            json!({"command":"add_template","kind":"head","part":"head","at":[0,0,0]}),
            json!({"command":"save","path":path}),
        ],
        None,
    )?;
    for (tool, args, verdict) in [
        (
            env!("CARGO_BIN_EXE_ear-gate"),
            vec![],
            "24 of 24 checks pass",
        ),
        (env!("CARGO_BIN_EXE_fold-probe"), vec!["160"], "0 past 160"),
    ] {
        let output = Command::new(tool).arg(&path).args(args).output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout)?;
        assert!(text.contains(verdict), "{text}");
    }
    Ok(())
}
#[test]
#[ignore = "requires the LFS side reference and ImageMagick"]
fn trace_matches_registered_profile() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("profile.csv");
    let head = Path::new("../../assets/source/head");
    let result = Command::new(env!("CARGO_BIN_EXE_character-fit"))
        .arg("trace-profile")
        .arg(head.join("references/side_front_tilghman_1919_nara_292119.jpg"))
        .args(["950,560,1250,1215", "200"])
        .arg(&out)
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        fs::read_to_string(out)?,
        fs::read_to_string(head.join("profile_side.csv"))?
    );
    Ok(())
}
#[test]
#[ignore = "requires the LFS soldier cage"]
fn soldier_jaw_proportions_pass() -> Result<()> {
    let result = Command::new(env!("CARGO_BIN_EXE_jaw-gate"))
        .arg("../../assets/source/soldier/body_cage.gmesh")
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let text = String::from_utf8(result.stdout)?;
    assert!(text.contains("0 of 9 checks fail"), "{text}");
    Ok(())
}
