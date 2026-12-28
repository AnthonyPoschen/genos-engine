use genos_character_animation::{write, Result, SKEL};
use serde_json::json;
use std::process::Command;

#[test]
fn explicit_sets_must_contribute_limited_keys() -> Result {
    let dir = tempfile::tempdir()?;
    let rig = json!({"key":"rig","bones":[{"name":"elbow","position":[0,0,0],"tail":[0,1,0],
        "limit":{"shape":"cone","flex":[-10,120],"side":[-120,120],"twist":[-180,180]}}]});
    write(dir.path().join(SKEL), &rig)?;
    let set = |key: &str, bone: &str| {
        json!({"skeleton":{"key":key},"clips":[
        {"name":"reach","duration":0,"tracks":[{"bone":bone,"keys":[{"time":0}]}]}]})
    };
    write(dir.path().join("valid.clips"), &set("rig", "elbow"))?;
    write(dir.path().join("foreign.clips"), &set("other", "elbow"))?;
    write(dir.path().join("missing.clips"), &set("rig", "unknown"))?;
    let probe = |files: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_genos-character-animation"))
            .current_dir(dir.path())
            .arg("limit-probe")
            .args(files)
            .output()
    };
    assert!(probe(&["valid.clips"])?.status.success());
    for file in ["foreign.clips", "missing.clips"] {
        assert!(!probe(&[file])?.status.success());
        assert!(!probe(&["valid.clips", file])?.status.success());
    }
    Ok(())
}
