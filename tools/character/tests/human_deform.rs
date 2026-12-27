//! Sample a two-bone strip with the same kernel that reads game documents.
use genos_character::Result;
use serde_json::{json, Value};
use std::{fs, process::Command};
fn strip() -> Value {
    let vertices: Vec<_> = (0..3)
        .flat_map(|x| (0..2).map(move |y| [10 * x + y + 1, x, y, 0]))
        .collect();
    let weights = vertices
        .iter()
        .map(|v| json!([v[0], [[if v[1] == 2 { "slide" } else { "base" }, 1]]]))
        .collect::<Vec<_>>();
    let keys = [(0., 0.), (0.4, 1.), (1., 0.)]
        .map(|(t, amount)| json!({"time":t,"rotation":[0,0,0],"offset":[amount,0,0]}));
    json!({"format":"genos-mesh-document","version":1,"mesh":{"vertices":vertices,"weights":weights,"faces":[[12,[1,11,12,2]],[48,[11,21,22,12]]],
"bones":[{"name":"base","parent":null,"position":[0,0,0],"tail":[1,0,0]},{"name":"slide","parent":"base","position":[1,0,0],"tail":[2,0,0]}],
"uvs":[],"objects":[],"seams":[],"parts":[],"slots":[],"references":[],"selection":{"mode":"face","vertices":[],"edges":[],"faces":[]},
"clips":[{"name":"reach","duration":1,"tracks":[{"bone":"slide","keys":keys}]}]}})
}
fn run(mut doc: Value, args: &[&str], code: i32) -> Result<Value> {
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("strip.json");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_human-deform"));
    cmd.current_dir(temp.path()).arg(&file);
    if !args.contains(&"--all-clips") && !args.contains(&"--rest") {
        cmd.args(["--clip", "reach"]);
    }
    if args.contains(&"--clips") {
        fs::write(
            temp.path().join("poses.clips"),
            json!({"clips":doc["mesh"]["clips"].take()}).to_string(),
        )?;
        doc["mesh"]["clips"] = json!([]);
    }
    fs::write(&file, doc.to_string())?;
    let result = cmd.args(args).output()?;
    let err = String::from_utf8(result.stderr)?;
    assert_eq!(result.status.code(), Some(code), "{err}");
    assert_eq!(serde_json::from_slice::<Value>(&fs::read(&file)?)?, doc);
    if code == 2 {
        assert!(!temp.path().join("maps").exists());
        return Ok(json!(err));
    }
    let report: Value = serde_json::from_slice(&result.stdout)?;
    if args.contains(&"--heatmap") {
        for r in report["clips"].as_array().ok_or("missing clip list")? {
            let p = r["heatmap"]["path"].as_str().ok_or("missing map")?;
            assert!(p.starts_with("maps/") && !p.contains(".."));
            assert!(fs::read(temp.path().join(p))?.starts_with(b"\x89PNG"));
        }
    }
    Ok(report)
}
#[test]
fn sampling_keeps_keys_with_sparse_original_ids() -> Result<()> {
    let report = run(
        strip(),
        &["--clips", "poses.clips", "--limit", "stretch=1.8"],
        1,
    )?;
    assert_eq!(report["samples"], 3);
    assert_eq!(report["failures"], json!(["stretch"]));
    let row = &report["metrics"]["stretch"];
    assert_eq!(row["value"], 2.);
    assert_eq!(row["face"], 48);
    assert_eq!(row["vertices"], json!([11, 21, 22, 12]));
    assert_eq!(row["over_limit"], 1);
    assert_eq!(row["time"], 0.4);
    let grid = run(strip(), &["--fps", "2", "--limit", "stretch=1.9"], 1)?;
    assert_eq!(grid["samples"], 4);
    assert_eq!(grid["metrics"]["stretch"]["time"], 0.4);
    let rest = run(strip(), &["--bounds", "0", "0", "0", "1", "1", "0"], 0)?;
    assert_eq!(rest["vertices"], 4);
    assert_eq!(rest["metrics"]["stretch"]["value"], 1.);
    let mid = run(strip(), &["--time", "0", "--time", "0.2"], 0)?;
    assert_eq!(mid["samples"], 2);
    assert_eq!(mid["metrics"]["stretch"]["value"], 1.5);
    Ok(())
}
#[test]
fn regions_keep_independent_peaks_and_separate_existing_faults() -> Result<()> {
    let mut doc = strip();
    let m = &mut doc["mesh"];
    let keys = [(0., 0.), (0.4, 0.), (1., 3.)]
        .map(|(t, amount)| json!({"time":t,"rotation":[0,0,0],"offset":[amount,0,0]}));
    m["clips"][0]["tracks"]
        .as_array_mut()
        .ok_or("tracks")?
        .push(json!({"bone":"base","keys":keys}));
    m["bones"]
        .as_array_mut()
        .ok_or("bones")?
        .push(json!({"name":"anchor","parent":null,"position":[0,0,0],"tail":[0,1,0]}));
    for i in 0..2 {
        m["weights"][i][1] = json!([["anchor", 1]]);
        m["weights"][i + 2][1] = json!([["base", 0.9], ["anchor", 0.1]]);
    }
    m["parts"] =
        json!([{"name":"pad","parent":null,"vertices":[1,2,11,12],"relation":{"kind":"unique"}}]);
    let report = run(
        doc.clone(),
        &["--group-by", "bone", "--limit", "stretch=1.5"],
        1,
    )?;
    let groups = &report["groups"];
    assert_eq!(groups["anchor"]["metrics"]["stretch"]["time"], 1.);
    let second = &groups["slide"]["metrics"]["stretch"];
    assert_eq!(second["face"], 48);
    assert_eq!(second["time"], 0.4);
    assert_eq!(second["value"], 2.);
    assert_eq!(second["faces_over_limit"], 1);
    assert_eq!(second["new_faces"], 1);
    let bind = run(
        doc,
        &["--rest", "--group-by", "part", "--limit", "aspect=0.9"],
        1,
    )?;
    assert_eq!(bind["groups"]["pad"]["metrics"]["aspect"]["new_faces"], 0);
    assert_eq!(bind["groups"]["(unassigned)"]["faces"], 1);
    Ok(())
}
fn batch() -> Result<Value> {
    let mut doc = strip();
    doc["mesh"]["clips"]
        .as_array_mut()
        .ok_or("clips")?
        .push(json!({"name":"still","duration":0.5,"tracks":[]}));
    Ok(doc)
}
#[test]
fn batch_completes_all_clips_and_validates_times_before_writing() -> Result<()> {
    let report = run(
        batch()?,
        &[
            "--all-clips",
            "--clips",
            "poses.clips",
            "--limit",
            "stretch=1.8",
        ],
        1,
    )?;
    assert_eq!(report["failures"], json!(["reach"]));
    assert_eq!(report["clips"][1]["samples"], 2);
    let timed = run(batch()?, &["--all-clips", "--time", "0.4"], 0)?;
    assert_eq!(timed["clips"][0]["metrics"]["stretch"]["value"], 2.);
    assert_eq!(timed["clips"][1]["metrics"]["stretch"]["value"], 1.);
    let err = run(
        batch()?,
        &["--all-clips", "--time", "1", "--heatmap", "--out", "maps"],
        2,
    )?;
    assert!(err.as_str().is_some_and(|s| s.contains("still")));
    Ok(())
}
#[test]
fn invalid_selections_missing_metrics_and_rest() -> Result<()> {
    for (flag, value) in [
        ("--limit", "unknown=1"),
        ("--time", "2"),
        ("--fps", "0"),
        ("--bone", "missing"),
        ("--peak", "stretch"),
    ] {
        run(strip(), &[flag, value], 2)?;
    }
    run(strip(), &["--heatmap", "--peak", "bad"], 2)?;
    let mut doc = batch()?;
    doc["mesh"]["clips"][1]["name"] = json!("reach");
    run(doc.clone(), &["--all-clips", "--clips", "poses.clips"], 2)?;
    doc["mesh"]["clips"] = json!([]);
    run(doc.clone(), &["--all-clips"], 2)?;
    for option in ["--time", "--clips", "--fps", "--clip"] {
        run(doc.clone(), &["--rest", option, "1"], 2)?;
    }
    run(doc.clone(), &["--rest", "--all-clips"], 2)?;
    let rest = run(doc, &["--rest", "--limit", "stretch=1.01"], 0)?;
    assert!(rest["clip"].is_null());
    assert_eq!(rest["samples"], 1);
    assert!(rest["metrics"]["stretch"]["time"].is_null());
    let mut doc = strip();
    doc["mesh"]["faces"] = json!([[9, [1, 11, 2]]]);
    let report = run(doc, &["--limit", "twist_deg=15"], 1)?;
    assert_eq!(report["metrics"]["twist_deg"]["measured"], 0);
    assert_eq!(report["failures"], json!(["twist_deg"]));
    Ok(())
}
#[test]
fn sparse_sampling_keeps_corrective_drivers() -> Result<()> {
    let mut doc = strip();
    let m = &mut doc["mesh"];
    for key in m["clips"][0]["tracks"][0]["keys"]
        .as_array_mut()
        .ok_or("keys")?
    {
        key["offset"] = json!([0, 0, 0]);
        key["rotation"] = json!([0, 0, 45]);
    }
    for row in m["weights"].as_array_mut().ok_or("weights")? {
        row[1] = json!([["base", 1]]);
    }
    m["correctives"] = json!([{"name":"pull","bone":"slide","axis":[0,0,1],"trigger_deg":45,"falloff_deg":45,"deltas":[[1,-2,0,0],[21,1,0,0],[22,1,0,0]]}]);
    let report = run(
        doc,
        &["--time", "0", "--bounds", "1", "0", "0", "2", "1", "0"],
        0,
    )?;
    assert_eq!(report["vertices"], 4);
    assert_eq!(report["metrics"]["stretch"]["value"], 2.);
    Ok(())
}
#[test]
fn map_keeps_hidden_clip_peaks_and_separates_unsafe_names() -> Result<()> {
    if Command::new("magick").arg("-version").output().is_err() {
        return Ok(());
    }
    let mut doc = batch()?;
    let clips = &mut doc["mesh"]["clips"];
    clips[0]["name"] = json!("../reach");
    clips[1]["name"] = json!("..@reach");
    clips[0]["tracks"][0]["keys"]
        .as_array_mut()
        .ok_or("keys")?
        .insert(
            2,
            json!({"time":0.7,"rotation":[0,0,0],"offset":[-0.75,0,0]}),
        );
    let report = run(
        doc,
        &[
            "--all-clips",
            "--clips",
            "poses.clips",
            "--heatmap",
            "--out",
            "maps",
            "--view",
            "0",
            "0",
            "--limit",
            "stretch=1.8",
        ],
        1,
    )?;
    assert_eq!(report["failures"], json!(["../reach"]));
    let map = &report["clips"][0]["heatmap"];
    let still = &report["clips"][1]["heatmap"];
    assert_ne!(map["path"], still["path"]);
    assert_eq!(map["time"], 0.4);
    assert_eq!(still["time"], 0.);
    assert_eq!(map["counts"]["posed"]["stretch"]["face"], 48);
    assert_eq!(map["counts"]["posed"]["stretch"]["faces_above"], 1);
    assert_eq!(map["counts"]["posed"]["compression"]["faces_above"], 0);
    assert_eq!(map["counts"]["clip"]["compression"]["faces_above"], 1);
    assert_eq!(map["counts"]["clip"]["compression"]["face"], 48);
    assert_eq!(still["counts"]["clip"]["stretch"]["faces_above"], 0);
    Ok(())
}
